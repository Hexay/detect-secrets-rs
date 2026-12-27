//! `plugins.keyword`: values assigned to secret-sounding names.

use std::sync::LazyLock;

use aho_corasick::AhoCorasick;
use memchr::{memchr, memchr2, memchr3};
use pycompat::json::Value;
use pycompat::text::is_space;
use pyre::{IGNORECASE, Regex};

use super::prefilter::acts_as_ascii;
use super::requirements::SECRET_NAMES;
use crate::crash::{Result, Stop, crash};
use crate::filetype::FileType;
use crate::lazy_regex::LazyRegex;

const DENYLIST: &str = "api_?key|auth_?key|service_?key|account_?key|db_?key|database_?key|priv_?key|private_?key|\
                        client_?key|db_?pass|database_?pass|key_?pass|password|passwd|pwd|secret|contraseña|contrasena";
const CLOSING: &str = r#"[]\'"]{0,2}"#;
const QUOTES: &[u8] = b"'\"`";
const QUOTE: &str = r#"[\'"`]"#;
const SECRET: &str = r#"(?=[^\v\'\"]*)(?=\w+)[^\v\'\"]*[^\v,\'\"`]"#;

struct Rule {
    regex: LazyRegex,
    /// The group that holds the secret.
    group: usize,
    /// Every match contains at least one byte of each set.
    needs: &'static [&'static [u8]],
    name: Name,
}

/// Where a name from the denylist is in every match.
enum Name {
    First,
    /// After a quote and an operator.
    Compared,
}

/// Where names from the denylist begin in a line, in order.
struct NameStarts<'l> {
    line: &'l str,
    /// `None` if characters that fold onto ASCII could spell a name differently.
    starts: Option<Vec<usize>>,
}

impl<'l> NameStarts<'l> {
    fn find(line: &'l str) -> Self {
        static NAMES: LazyLock<AhoCorasick> = LazyLock::new(|| {
            AhoCorasick::builder().ascii_case_insensitive(true).build(SECRET_NAMES).expect("a small set of names")
        });
        if !line.is_ascii() && line.chars().any(acts_as_ascii) {
            return NameStarts { line, starts: None };
        }
        let mut starts: Vec<usize> = NAMES.find_overlapping_iter(line).map(|m| m.start()).collect();
        starts.sort_unstable();
        starts.dedup();
        NameStarts { line, starts: Some(starts) }
    }
}

fn contains_any(line: &[u8], set: &[u8]) -> bool {
    match *set {
        [a] => memchr(a, line),
        [a, b] => memchr2(a, b, line),
        [a, b, c] => memchr3(a, b, c, line),
        _ => unreachable!("sets have one to three bytes"),
    }
    .is_some()
}

/// Whether some name may follow `QUOTE\s*[!=]{2,3}\s*\w*`. These parts share no characters, so each can only end where
/// the next one begins.
fn has_compared_name(line: &[u8], starts: &[usize]) -> bool {
    let back = |mut p: usize, floor: usize, belongs: fn(u8) -> bool| {
        while p > floor && belongs(line[p - 1]) {
            p -= 1;
        }
        p
    };
    let space = |b: u8| is_space(char::from(b)) && b.is_ascii();
    let mut previous = 0;
    starts.iter().any(|&start| {
        let word = back(start, previous, |b| b.is_ascii_alphanumeric() || b == b'_');
        // Joined to the previous name, which was ruled out, or to the start of the line.
        if word == std::mem::replace(&mut previous, start) {
            return false;
        }
        let right = back(word, 0, space);
        let left = back(right, 0, |b| matches!(b, b'!' | b'='));
        let quote = back(left, 0, space);
        let is_unclear = |p: usize| p > 0 && !line[p - 1].is_ascii();
        is_unclear(word)
            || is_unclear(right)
            || matches!(right - left, 2..=3) && (is_unclear(quote) || quote > 0 && QUOTES.contains(&line[quote - 1]))
    })
}

impl Rule {
    fn new(pattern: String, flags: u32, group: usize, needs: &'static [&'static [u8]]) -> Self {
        let name = if pattern.starts_with(&format!("({DENYLIST})")) { Name::First } else { Name::Compared };
        Rule { regex: LazyRegex::new(pattern, flags), group, needs, name }
    }

    fn find<'l>(&self, names: &NameStarts<'l>) -> Option<&'l str> {
        let line = names.line;
        if names.starts.as_ref().is_some_and(Vec::is_empty)
            || !self.needs.iter().all(|set| contains_any(line.as_bytes(), set))
        {
            return None;
        }
        match (&names.starts, &self.name) {
            // No lookbehind or anchor in these patterns, so matching a suffix is the same as matching in place.
            (Some(starts), Name::First) => starts.iter().find_map(|&start| {
                let rest = &line[start..];
                Some(self.regex.match_start(rest)?.text(rest, self.group))
            }),
            (Some(starts), Name::Compared) if !has_compared_name(line.as_bytes(), starts) => None,
            _ => self.search(line),
        }
    }

    fn search<'l>(&self, line: &'l str) -> Option<&'l str> {
        Some(self.regex.search(line)?.text(line, self.group))
    }
}

pub struct Keyword {
    exclude: Option<Regex>,
    config: Vec<Rule>,
    golang: Vec<Rule>,
    common_c: Vec<Rule>,
    c_plus_plus: Vec<Rule>,
    quotes_required: Vec<Rule>,
}

impl Keyword {
    pub fn new(exclude: Option<&Value>) -> Result<Self> {
        let exclude = match exclude {
            None | Some(Value::Null) => None,
            Some(Value::Str(s)) if s.is_empty() => None,
            Some(Value::Str(s)) => {
                Some(Regex::new(s, IGNORECASE).map_err(|e| Stop::Crash(format!("re.PatternError: {e}")))?)
            }
            Some(_) => return crash("TypeError: first argument must be string or compiled pattern"),
        };

        let name = format!(r"({DENYLIST})\w*");
        let ignore_case = |pattern: String, group, needs| Rule::new(pattern, IGNORECASE, group, needs);
        let colon_equal =
            || ignore_case(format!(r"{name}({CLOSING})?\s*:=\s*({QUOTE}?)({SECRET})(\3)"), 4, &[b":", b"="]);
        let colon = || ignore_case(format!(r"{name}({CLOSING})?:\s*({QUOTE}?)({SECRET})(\3)"), 4, &[b":"]);
        let colon_quoted =
            || ignore_case(format!(r"{name}({CLOSING})?:(\s*)({QUOTE})({SECRET})(\4)"), 5, &[b":", QUOTES]);
        let c_assign = || {
            ignore_case(format!(r#"{name}((\[[0-9]*\]))?\s*[!=]{{1,2}}\s*(@)?(")({SECRET})(\5)"#), 6, &[b"!=", b"\""])
        };
        let c_call = || Rule::new(format!(r#"{name}(.assign)?\((")({SECRET})(\3)"#), 0, 4, &[b"(", b"\""]);
        let equal =
            || ignore_case(format!(r"{name}({CLOSING})?\s*(={{1,3}}|!==?)\s*({QUOTE}?)({SECRET})(\4)"), 5, &[b"="]);
        let equal_quoted = || {
            ignore_case(format!(r"{name}({CLOSING})?\s*(={{1,3}}|!==?)\s*({QUOTE})({SECRET})(\4)"), 5, &[b"=", QUOTES])
        };
        let reversed =
            || Rule::new(format!(r"({QUOTE})({SECRET})(\1)\s*[!=]{{2,3}}\s*\w*{name}"), 0, 2, &[b"!=", QUOTES]);
        let semicolon = || ignore_case(format!(r"{name}[^\s]{{0,50}}?\s*({QUOTE})({SECRET})(\2);"), 3, &[b";", QUOTES]);
        let arrow = || ignore_case(format!(r"{name}({CLOSING})?\s*=>?\s*({QUOTE})({SECRET})(\3)"), 4, &[b"=", QUOTES]);

        Ok(Keyword {
            exclude,
            config: vec![colon(), reversed(), equal(), semicolon()],
            golang: vec![colon_equal(), reversed(), equal(), semicolon()],
            common_c: vec![c_assign()],
            c_plus_plus: vec![c_call(), equal_quoted()],
            quotes_required: vec![colon_quoted(), reversed(), equal_quoted(), semicolon(), arrow()],
        })
    }

    pub fn exclude_pattern(&self) -> &str {
        self.exclude.as_ref().map_or("", Regex::pattern)
    }

    fn rules(&self, filetype: FileType) -> &[Rule] {
        match filetype {
            FileType::Yaml | FileType::Config => &self.config,
            FileType::Go => &self.golang,
            FileType::CommonC => &self.common_c,
            FileType::CPlusPlus => &self.c_plus_plus,
            _ => &self.quotes_required,
        }
    }

    pub fn analyze<'l>(&self, filetype: FileType, line: &'l str, out: &mut Vec<&'l str>) {
        if self.exclude.as_ref().is_some_and(|e| e.is_match(line)) {
            return;
        }
        let names = NameStarts::find(line);
        out.extend(self.rules(filetype).iter().filter_map(|rule| rule.find(&names)));
    }

    /// `analyze` without shortcuts, to check them against.
    #[cfg(test)]
    pub fn analyze_plainly<'l>(&self, filetype: FileType, line: &'l str) -> Vec<&'l str> {
        self.rules(filetype).iter().filter_map(|rule| rule.search(line)).collect()
    }
}

#[cfg(test)]
mod tests {
    use pycompat::json::{Value, loads};

    use super::*;

    /// `testdata/keyword_patterns.json` lists `[pattern, flags, group]` as detect-secrets 1.5.0 compiles them.
    #[test]
    fn patterns_match_upstream() {
        let keyword = Keyword::new(None).unwrap();
        let sets =
            [&keyword.config, &keyword.golang, &keyword.common_c, &keyword.c_plus_plus, &keyword.quotes_required];
        let ours = sets.into_iter().flatten().map(|rule| (rule.regex.pattern().to_owned(), rule.group as i64));

        let Ok(Value::Array(expected)) = loads(include_str!("../../testdata/keyword_patterns.json")) else {
            panic!("invalid test data")
        };
        let theirs = expected.iter().map(|entry| match entry {
            Value::Array(fields) => match &fields[..] {
                [Value::Str(pattern), Value::Int(_), Value::Int(group)] => (pattern.clone(), *group),
                _ => panic!("invalid entry"),
            },
            _ => panic!("invalid entry"),
        });
        assert_eq!(ours.collect::<Vec<_>>(), theirs.collect::<Vec<_>>());
    }
}
