//! `Scanner` methods for quoted and plain scalars.

use crate::reader::break_len;
use crate::scanner::{Scanner, Tok};
use crate::{Failure, Result, crash};
use std::borrow::Cow;

/// Scalar text that stays borrowed while its chunks are contiguous in the source.
struct Text<'a> {
    src: &'a str,
    from: usize,
    to: usize,
    owned: Option<String>,
}

impl<'a> Text<'a> {
    fn new(src: &'a str, at: usize) -> Self {
        Self { src, from: at, to: at, owned: None }
    }

    fn owned(&mut self) -> &mut String {
        self.owned.get_or_insert_with(|| self.src[self.from..self.to].to_owned())
    }

    fn push_source(&mut self, from: usize, to: usize) {
        if self.owned.is_none() && (from == self.to || self.from == self.to) {
            if self.from == self.to {
                self.from = from;
            }
            self.to = to;
        } else {
            let chunk = &self.src[from..to];
            self.owned().push_str(chunk);
        }
    }

    fn finish(self) -> Cow<'a, str> {
        self.owned.map_or(Cow::Borrowed(&self.src[self.from..self.to]), Cow::Owned)
    }
}

/// What a folded line break contributes: `line_break` itself unless it is `\n`, else a space or the extra breaks.
fn fold(line_break: &str, breaks: &str) -> String {
    match (line_break, breaks) {
        ("\n", "") => " ".into(),
        ("\n", _) => breaks.into(),
        _ => format!("{line_break}{breaks}"),
    }
}

impl<'a> Scanner<'a> {
    fn text(&self) -> Text<'a> {
        Text::new(self.reader.slice(0, self.reader.pos + self.reader.rest().len()), self.reader.pos)
    }

    pub fn scan_flow_scalar(&mut self) -> Result<Tok<'a>> {
        let quote = self.reader.byte(0);
        self.reader.skip(1);
        let mut text = self.text();
        self.flow_text(quote, &mut text)?;
        while self.reader.byte(0) != quote {
            self.flow_spaces(&mut text)?;
            self.flow_text(quote, &mut text)?;
        }
        self.reader.skip(1);
        Ok(Tok::Scalar { text: text.finish(), plain: false })
    }

    fn flow_text(&mut self, quote: u8, text: &mut Text<'a>) -> Result<()> {
        loop {
            let rest = self.reader.rest();
            let mut len = 0;
            while len < rest.len() {
                let b = rest[len];
                let special = matches!(b, b'\\' | b' ' | b'\t') || b == quote;
                if special || (matches!(b, b'\n' | b'\r' | 0xc2 | 0xe2) && break_len(&rest[len..]) > 0) {
                    break;
                }
                len += 1;
            }
            let from = self.reader.pos;
            self.reader.skip(len);
            text.push_source(from, self.reader.pos);
            match self.reader.byte(0) {
                b'\'' if quote == b'\'' && self.reader.byte(1) == b'\'' => {
                    text.owned().push('\'');
                    self.reader.skip(2);
                }
                b'\\' if quote == b'\'' => {
                    text.push_source(self.reader.pos, self.reader.pos + 1);
                    self.reader.skip(1);
                }
                b'\\' => self.flow_escape(text)?,
                _ => return Ok(()),
            }
        }
    }

    fn flow_escape(&mut self, text: &mut Text<'a>) -> Result<()> {
        self.reader.skip(1);
        let c = match self.reader.byte(0) {
            b'0' => '\0',
            b'a' => '\x07',
            b'b' => '\x08',
            b't' | b'\t' => '\t',
            b'n' => '\n',
            b'v' => '\x0b',
            b'f' => '\x0c',
            b'r' => '\r',
            b'e' => '\x1b',
            c @ (b' ' | b'"' | b'\\' | b'/') => c as char,
            b'N' => '\u{85}',
            b'_' => '\u{a0}',
            b'L' => '\u{2028}',
            b'P' => '\u{2029}',
            b'x' => self.hex_escape(2)?,
            b'u' => self.hex_escape(4)?,
            b'U' => self.hex_escape(8)?,
            _ if self.reader.break_at(0) > 0 => {
                self.reader.line_break();
                let breaks = self.flow_breaks()?;
                text.owned().push_str(&breaks);
                return Ok(());
            }
            _ => return Err(Failure::Parsing),
        };
        text.owned().push(c);
        self.reader.skip(1);
        Ok(())
    }

    /// Leaves the last digit for the caller to skip. A lone surrogate becomes U+FFFD: Rust cannot hold one.
    fn hex_escape(&mut self, digits: usize) -> Result<char> {
        self.reader.skip(1);
        let mut code = 0u32;
        for k in 0..digits {
            let digit = (self.reader.byte(k) as char).to_digit(16).ok_or(Failure::Parsing)?;
            code = code << 4 | digit;
        }
        self.reader.skip(digits - 1);
        match code {
            0xd800..=0xdfff => Ok('\u{fffd}'),
            _ => char::from_u32(code).map_or_else(|| crash("ValueError", "chr() arg not in range(0x110000)"), Ok),
        }
    }

    fn flow_spaces(&mut self, text: &mut Text<'a>) -> Result<()> {
        let from = self.reader.pos;
        while matches!(self.reader.byte(0), b' ' | b'\t') {
            self.reader.skip(1);
        }
        if self.reader.byte(0) == 0 {
            return Err(Failure::Parsing);
        }
        match self.reader.line_break() {
            "" => text.push_source(from, self.reader.pos),
            line_break => {
                let breaks = self.flow_breaks()?;
                text.owned().push_str(&fold(line_break, &breaks));
            }
        }
        Ok(())
    }

    fn flow_breaks(&mut self) -> Result<String> {
        let mut breaks = String::new();
        loop {
            if self.reader.at_any_document_marker() {
                return Err(Failure::Parsing);
            }
            while matches!(self.reader.byte(0), b' ' | b'\t') {
                self.reader.skip(1);
            }
            match self.reader.line_break() {
                "" => return Ok(breaks),
                text => breaks += text,
            }
        }
    }

    pub fn scan_plain(&mut self) -> Result<Tok<'a>> {
        let indent = self.indent + 1;
        let in_flow = self.flow_level != 0;
        let mut text = self.text();
        let mut len = self.plain_run_len(in_flow);
        while len > 0 {
            self.allow_simple_key = false;
            let from = self.reader.pos;
            self.reader.skip(len);
            text.push_source(from, self.reader.pos);
            let spaces_from = self.reader.pos;
            self.reader.skip_spaces();
            let spaces_to = self.reader.pos;
            let line_break = self.reader.line_break();
            let folded = match line_break {
                "" if spaces_from == spaces_to => break,
                "" => None,
                _ => match self.plain_breaks() {
                    Some(breaks) => Some(fold(line_break, &breaks)),
                    None => break,
                },
            };
            len = self.plain_run_len(in_flow);
            if len == 0 || (!in_flow && (self.reader.column as i64) < indent) {
                break;
            }
            match folded {
                Some(folded) => text.owned().push_str(&folded),
                None => text.push_source(spaces_from, spaces_to),
            }
        }
        Ok(Tok::Scalar { text: text.finish(), plain: true })
    }

    /// Length of the next word of a plain scalar; 0 ends the scalar.
    fn plain_run_len(&self, in_flow: bool) -> usize {
        let rest = self.reader.rest();
        if rest.first() == Some(&b'#') {
            return 0;
        }
        let mut len = 0;
        while len < rest.len() {
            let stop = match rest[len] {
                b' ' | b'\t' | b'\n' | b'\r' => true,
                0xc2 | 0xe2 => break_len(&rest[len..]) > 0,
                b':' => {
                    self.reader.is_blank(len + 1) || (in_flow && b",[]{}".contains(&self.reader.byte(len + 1)))
                }
                b',' | b'?' | b'[' | b']' | b'{' | b'}' => in_flow,
                _ => false,
            };
            if stop {
                break;
            }
            len += 1;
        }
        len
    }

    /// Blank lines after a plain scalar's line break; `None` when a document marker ends the scalar.
    fn plain_breaks(&mut self) -> Option<String> {
        self.allow_simple_key = true;
        let mut breaks = String::new();
        loop {
            if self.reader.column == 0 && self.reader.at_any_document_marker() {
                return None;
            }
            self.reader.skip_spaces();
            match self.reader.line_break() {
                "" => return Some(breaks),
                text => breaks += text,
            }
        }
    }
}
