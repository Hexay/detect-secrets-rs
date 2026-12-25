//! Backslash escapes: `_class_escape` and `_escape`.

use crate::Error;
use crate::ast::{At, Cat, Item, Node};
use crate::parser::Parser;
use crate::token::{Tok, quote};

const OCT: &str = "01234567";
const DIGITS: &str = "0123456789";
const HEX: &str = "0123456789abcdefABCDEF";

fn category(c: char) -> Option<Cat> {
    Some(match c {
        'd' => Cat::Digit,
        'D' => Cat::NotDigit,
        's' => Cat::Space,
        'S' => Cat::NotSpace,
        'w' => Cat::Word,
        'W' => Cat::NotWord,
        _ => return None,
    })
}

fn simple(c: char) -> Option<u32> {
    Some(match c {
        'a' => 7,
        'b' => 8,
        'f' => 12,
        'n' => 10,
        'r' => 13,
        't' => 9,
        'v' => 11,
        '\\' => 92,
        _ => return None,
    })
}

impl Parser {
    pub fn class_escape(&mut self, tok: Tok) -> Result<Item, Error> {
        if let Some(code) = simple(tok.c) {
            return Ok(Item::Lit(code));
        }
        if let Some(cat) = category(tok.c) {
            return Ok(Item::Cat(cat));
        }
        if let Some(code) = self.coded_escape(tok)? {
            return Ok(Item::Lit(code));
        }
        if tok.c.is_digit(8) {
            let text = tok.text() + &self.src.get_while(2, OCT)?;
            return self.octal(&text).map(Item::Lit);
        }
        self.identity_escape(tok).map(Item::Lit)
    }

    pub fn escape(&mut self, tok: Tok) -> Result<Node, Error> {
        if let Some(cat) = category(tok.c) {
            return Ok(Node::In(vec![Item::Cat(cat)]));
        }
        match tok.c {
            'A' => return Ok(Node::At(At::Beginning)),
            'b' => return Ok(Node::At(At::Boundary)),
            'B' => return Ok(Node::At(At::NonBoundary)),
            'z' | 'Z' => return Ok(Node::At(At::EndString)),
            _ => {}
        }
        if let Some(code) = simple(tok.c) {
            return Ok(Node::Lit(code));
        }
        if let Some(code) = self.coded_escape(tok)? {
            return Ok(Node::Lit(code));
        }
        if tok.c == '0' {
            let text = tok.text() + &self.src.get_while(2, OCT)?;
            return self.octal(&text).map(Node::Lit);
        }
        if tok.c.is_ascii_digit() {
            return self.octal_or_backref(tok);
        }
        self.identity_escape(tok).map(Node::Lit)
    }

    fn octal_or_backref(&mut self, tok: Tok) -> Result<Node, Error> {
        let mut text = tok.text();
        if self.src.next_in(DIGITS) {
            text += &self.src.get_while(1, DIGITS)?;
            if text[1..].chars().all(|c| c.is_digit(8)) && self.src.next_in(OCT) {
                text += &self.src.get_while(1, OCT)?;
                return self.octal(&text).map(Node::Lit);
            }
        }
        let group: usize = text[1..].parse().expect("one or two digits");
        if group >= self.group_widths.len() {
            return Err(self.src.error(&format!("invalid group reference {group}"), text.len() - 1));
        }
        if !self.is_closed(group) {
            return Err(self.src.error("cannot refer to an open group", text.len()));
        }
        self.check_lookbehind_group(group)?;
        Ok(Node::GroupRef(group))
    }

    fn octal(&self, text: &str) -> Result<u32, Error> {
        let code = u32::from_str_radix(&text[1..], 8).expect("octal digits");
        if code > 0o377 {
            let message = format!("octal escape value {text} outside of range 0-0o377");
            return Err(self.src.error(&message, text.len()));
        }
        Ok(code)
    }

    /// `\x`, `\u`, `\U` and `\N`.
    fn coded_escape(&mut self, tok: Tok) -> Result<Option<u32>, Error> {
        let digits = match tok.c {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            'N' => {
                if !self.src.eat('{')? {
                    return Err(self.src.error("missing {", 0));
                }
                // Character names are not supported; CPython would look the name up.
                let name = self.src.get_until('}', "character name")?;
                let message = format!("undefined character name {}", quote(&name));
                return Err(self.src.error(&message, name.chars().count() + 4));
            }
            _ => return Ok(None),
        };
        let text = tok.text() + &self.src.get_while(digits, HEX)?;
        if text.len() != digits + 2 {
            return Err(self.src.error(&format!("incomplete escape {text}"), text.len()));
        }
        let code = u32::from_str_radix(&text[2..], 16).expect("hex digits");
        if code > 0x10ffff {
            return Err(self.src.error(&format!("bad escape {text}"), text.len()));
        }
        Ok(Some(code))
    }

    fn identity_escape(&self, tok: Tok) -> Result<u32, Error> {
        if tok.c.is_ascii_alphanumeric() {
            return Err(self.src.error(&format!("bad escape {}", tok.text()), 2));
        }
        Ok(tok.c as u32)
    }
}
