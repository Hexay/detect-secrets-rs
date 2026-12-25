//! `re._parser.Tokenizer`.

use crate::{Error, unicode};

/// One pattern character, or a backslash and the character after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tok {
    pub escaped: bool,
    pub c: char,
}

impl Tok {
    pub fn len(self) -> usize {
        1 + usize::from(self.escaped)
    }

    pub fn text(self) -> String {
        if self.escaped { format!("\\{}", self.c) } else { self.c.to_string() }
    }

    pub fn is(self, c: char) -> bool {
        !self.escaped && self.c == c
    }

    pub fn is_in(self, set: &str) -> bool {
        !self.escaped && set.contains(self.c)
    }
}

pub struct Tokenizer {
    chars: Vec<char>,
    index: usize,
    pub next: Option<Tok>,
}

impl Tokenizer {
    pub fn new(pattern: &str) -> Result<Self, Error> {
        let mut t = Tokenizer { chars: pattern.chars().collect(), index: 0, next: None };
        t.advance()?;
        Ok(t)
    }

    fn advance(&mut self) -> Result<(), Error> {
        let Some(&c) = self.chars.get(self.index) else {
            self.next = None;
            return Ok(());
        };
        self.next = Some(if c == '\\' {
            let Some(&c) = self.chars.get(self.index + 1) else {
                return Err(self.error_at("bad escape (end of pattern)", self.chars.len() - 1));
            };
            Tok { escaped: true, c }
        } else {
            Tok { escaped: false, c }
        });
        self.index += self.next.map_or(0, Tok::len);
        Ok(())
    }

    pub fn next_is(&self, c: char) -> bool {
        self.next.is_some_and(|t| t.is(c))
    }

    pub fn next_in(&self, set: &str) -> bool {
        self.next.is_some_and(|t| t.is_in(set))
    }

    pub fn eat(&mut self, c: char) -> Result<bool, Error> {
        let hit = self.next_is(c);
        if hit {
            self.advance()?;
        }
        Ok(hit)
    }

    pub fn get(&mut self) -> Result<Option<Tok>, Error> {
        let this = self.next;
        self.advance()?;
        Ok(this)
    }

    pub fn get_while(&mut self, n: usize, set: &str) -> Result<String, Error> {
        let mut out = String::new();
        for _ in 0..n {
            match self.next {
                Some(t) if t.is_in(set) => out.push(t.c),
                _ => break,
            }
            self.advance()?;
        }
        Ok(out)
    }

    pub fn get_until(&mut self, terminator: char, name: &str) -> Result<String, Error> {
        let mut out = String::new();
        loop {
            let Some(t) = self.get()? else {
                return Err(if out.is_empty() {
                    self.error(&format!("missing {name}"), 0)
                } else {
                    self.error(&format!("missing {terminator}, unterminated name"), out.chars().count())
                });
            };
            if t.is(terminator) {
                return if out.is_empty() { Err(self.error(&format!("missing {name}"), 1)) } else { Ok(out) };
            }
            out.push_str(&t.text());
        }
    }

    pub fn tell(&self) -> usize {
        self.index - self.next.map_or(0, Tok::len)
    }

    pub fn seek(&mut self, index: usize) -> Result<(), Error> {
        self.index = index;
        self.advance()
    }

    pub fn error(&self, message: &str, offset: usize) -> Error {
        self.error_at(message, self.tell() - offset)
    }

    pub fn error_at(&self, message: &str, pos: usize) -> Error {
        let mut message = format!("{message} at position {pos}");
        if self.chars.contains(&'\n') {
            let before = &self.chars[..pos];
            let line = before.iter().filter(|&&c| c == '\n').count() + 1;
            let column = pos - before.iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1) + 1;
            message.push_str(&format!(" (line {line}, column {column})"));
        }
        Error { message }
    }

    pub fn check_group_name(&self, name: &str) -> Result<(), Error> {
        // str.isidentifier, with \w standing in for XID_Start/XID_Continue.
        let ok = name.chars().all(|c| unicode::is_word(c as u32))
            && !name.chars().next().is_none_or(|c| unicode::is_digit(c as u32));
        if ok {
            return Ok(());
        }
        Err(self.error(&format!("bad character in group name {}", quote(name)), name.chars().count() + 1))
    }
}

/// `repr(name)` for the names that show up in error messages.
pub fn quote(name: &str) -> String {
    let q = if name.contains('\'') && !name.contains('"') { '"' } else { '\'' };
    let mut out = String::from(q);
    for c in name.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            // Unassigned and format characters are not recognised as unprintable.
            c if c != ' ' && (c.is_control() || c.is_whitespace()) => out.push_str(&match c as u32 {
                code @ 0..0x100 => format!("\\x{code:02x}"),
                code => format!("\\u{code:04x}"),
            }),
            c => out.push(c),
        }
    }
    out.push(q);
    out
}
