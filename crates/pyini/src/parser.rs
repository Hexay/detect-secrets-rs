//! `RawConfigParser._read` plus `BasicInterpolation`, borrowing everything from the source text.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use pycompat::text::{lstrip, strip};

const MAX_INTERPOLATION_DEPTH: usize = 10;
const DEFAULT: usize = 0;

/// Any `configparser.Error`.
pub struct Error;

struct Entry<'a> {
    key: &'a str,
    /// Range in `Parser::parts`; trailing empty parts are what Python's final `rstrip()` removes.
    parts: Range<usize>,
}

pub struct Parser<'a> {
    /// `[DEFAULT]` is always index 0.
    sections: Vec<Vec<Entry<'a>>>,
    parts: Vec<&'a str>,
    entries: HashMap<(usize, &'a str), usize>,
    /// Section and index of the option that continuation lines extend.
    current: (usize, usize),
    has_percent: bool,
}

#[derive(Default)]
struct State {
    section: Option<usize>,
    in_option: bool,
    indent: usize,
}

/// `SECTCRE.match(line).group('header')`.
fn section_header(clean: &str) -> Option<&str> {
    let rest = clean.strip_prefix('[')?;
    let end = rest.rfind(']').filter(|&end| end > 0)?;
    Some(&rest[..end])
}

/// `OPTCRE.match(line)`; `None` also covers the empty option name, which is an error in Python too.
fn split_option(clean: &str) -> Option<(&str, &str)> {
    let delim = clean.bytes().position(|b| b == b'=' || b == b':')?;
    let key = strip(&clean[..delim]);
    (!key.is_empty()).then(|| (key, strip(&clean[delim + 1..])))
}

fn indent_of(line: &str) -> usize {
    let white = &line[..line.len() - lstrip(line).len()];
    white.chars().count()
}

impl<'a> Parser<'a> {
    /// Fails on the first bad line: Python collects some errors first, but always raises in the end.
    pub fn read(content: &'a str, add_header: bool) -> Result<Self, Error> {
        let mut parser = Parser {
            sections: Vec::new(),
            parts: Vec::new(),
            entries: HashMap::new(),
            current: (DEFAULT, 0),
            has_percent: false,
        };
        let mut names = HashMap::new();
        let mut state = State::default();
        if add_header {
            state.section = Some(parser.open_section("global", &mut names)?);
        }
        for line in content.split('\n') {
            let clean = strip(line);
            if clean.is_empty() {
                if state.in_option {
                    parser.extend_value("");
                }
                continue;
            }
            if clean.starts_with(['#', ';']) {
                continue;
            }
            let indent = indent_of(line);
            if state.in_option && indent > state.indent {
                parser.extend_value(clean);
                continue;
            }
            state.indent = indent;
            if let Some(header) = section_header(clean) {
                state.section = Some(parser.open_section(header, &mut names)?);
                state.in_option = false;
                continue;
            }
            let section = state.section.ok_or(Error)?;
            let (key, value) = split_option(clean).ok_or(Error)?;
            parser.add_option(section, key, value)?;
            state.in_option = true;
        }
        // `if not self.parser.sections(): raise configparser.Error`
        if parser.sections.len() < 2 {
            return Err(Error);
        }
        parser.has_percent = parser.parts.iter().any(|p| p.contains('%'));
        Ok(parser)
    }

    fn open_section(&mut self, name: &'a str, names: &mut HashMap<&'a str, usize>) -> Result<usize, Error> {
        if self.sections.is_empty() {
            self.sections.push(Vec::new());
        }
        if name == "DEFAULT" {
            return Ok(DEFAULT);
        }
        let id = self.sections.len();
        if names.insert(name, id).is_some() {
            return Err(Error);
        }
        self.sections.push(Vec::new());
        Ok(id)
    }

    fn add_option(&mut self, section: usize, key: &'a str, value: &'a str) -> Result<(), Error> {
        let start = self.parts.len();
        self.parts.push(value);
        let entries = &mut self.sections[section];
        if self.entries.insert((section, key), entries.len()).is_some() {
            return Err(Error);
        }
        self.current = (section, entries.len());
        entries.push(Entry { key, parts: start..start + usize::from(!value.is_empty()) });
        Ok(())
    }

    fn extend_value(&mut self, part: &'a str) {
        self.parts.push(part);
        if !part.is_empty() {
            let (section, index) = self.current;
            self.sections[section][index].parts.end = self.parts.len();
        }
    }

    /// Whether some value needs interpolation, and so can still raise.
    pub fn has_percent(&self) -> bool {
        self.has_percent
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    /// `parser.items(section)`: `[DEFAULT]` keys first, overridden in place.
    pub fn items(&self, section: usize) -> impl Iterator<Item = Result<(&'a str, Cow<'a, str>), Error>> {
        let defaults = self.sections[DEFAULT].iter().map(move |default| {
            if section == DEFAULT { default } else { self.find(section, default.key).unwrap_or(default) }
        });
        let own = if section == DEFAULT { &[][..] } else { &self.sections[section] };
        let own = own.iter().filter(|e| !self.entries.contains_key(&(DEFAULT, e.key)));
        defaults.chain(own).map(move |entry| {
            let raw = self.raw(entry);
            if !self.has_percent || !raw.contains('%') {
                return Ok((entry.key, raw));
            }
            let mut out = String::new();
            self.interpolate(&mut out, &raw, section, 1)?;
            Ok((entry.key, Cow::Owned(out)))
        })
    }

    fn find(&self, section: usize, key: &str) -> Option<&Entry<'a>> {
        self.entries.get(&(section, key)).map(|&i| &self.sections[section][i])
    }

    fn raw(&self, entry: &Entry<'a>) -> Cow<'a, str> {
        match &self.parts[entry.parts.clone()] {
            [] => Cow::Borrowed(""),
            [only] => Cow::Borrowed(only),
            many => Cow::Owned(many.join("\n")),
        }
    }

    /// `BasicInterpolation._interpolate_some`.
    fn interpolate(&self, out: &mut String, mut rest: &str, section: usize, depth: usize) -> Result<(), Error> {
        if depth > MAX_INTERPOLATION_DEPTH {
            return Err(Error);
        }
        while let Some(percent) = rest.find('%') {
            out.push_str(&rest[..percent]);
            rest = &rest[percent + 1..];
            if let Some(after) = rest.strip_prefix('%') {
                out.push('%');
                rest = after;
                continue;
            }
            let (name, after) = rest.strip_prefix('(').and_then(|r| r.split_once(')')).ok_or(Error)?;
            rest = after.strip_prefix('s').filter(|_| !name.is_empty()).ok_or(Error)?;
            let entry = self.find(section, name).or_else(|| self.find(DEFAULT, name)).ok_or(Error)?;
            let value = self.raw(entry);
            if value.contains('%') {
                self.interpolate(out, &value, section, depth + 1)?;
            } else {
                out.push_str(&value);
            }
        }
        out.push_str(rest);
        Ok(())
    }
}
