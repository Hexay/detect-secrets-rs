//! `Scanner` methods for directives, anchors, aliases and tags.

use crate::number::check_digit_count;
use crate::scanner::{Scanner, Tok};
use crate::{Failure, Result};
use std::borrow::Cow;

fn ensure(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(Failure::Parsing) }
}

impl<'a> Scanner<'a> {
    pub fn scan_directive(&mut self) -> Result<Tok<'a>> {
        self.reader.skip(1);
        let len = self.reader.word_len(0);
        ensure(len > 0)?;
        let name = self.reader.take(len);
        ensure(self.reader.ends_word(0))?;
        let tok = match name {
            "YAML" => {
                self.reader.skip_spaces();
                let major = self.directive_number()?;
                ensure(self.reader.byte(0) == b'.')?;
                self.reader.skip(1);
                self.directive_number()?;
                ensure(self.reader.ends_word(0))?;
                Tok::YamlDirective { major_is_one: major.trim_start_matches('0') == "1" }
            }
            "TAG" => {
                self.reader.skip_spaces();
                let handle = self.tag_handle()?;
                ensure(self.reader.byte(0) == b' ')?;
                self.reader.skip_spaces();
                let prefix = self.tag_uri()?;
                ensure(self.reader.ends_word(0))?;
                Tok::TagDirective { handle, prefix }
            }
            _ => {
                self.reader.skip(self.reader.line_rest_len());
                Tok::OtherDirective
            }
        };
        self.ignored_line()?;
        Ok(tok)
    }

    fn directive_number(&mut self) -> Result<&'a str> {
        let len = self.reader.rest().iter().take_while(|b| b.is_ascii_digit()).count();
        ensure(len > 0)?;
        check_digit_count(len)?;
        Ok(self.reader.take(len))
    }

    /// Spaces, an optional comment, then a line break or the end.
    pub fn ignored_line(&mut self) -> Result<()> {
        self.reader.skip_spaces();
        self.reader.skip_comment();
        ensure(self.reader.ends_line(0))?;
        self.reader.line_break();
        Ok(())
    }

    pub fn scan_anchor(&mut self) -> Result<Tok<'a>> {
        let is_alias = self.reader.byte(0) == b'*';
        self.reader.skip(1);
        let len = self.reader.word_len(0);
        ensure(len > 0)?;
        let name = self.reader.take(len);
        ensure(self.reader.is_blank(0) || b"?:,]}%@`".contains(&self.reader.byte(0)))?;
        Ok(if is_alias { Tok::Alias(name) } else { Tok::Anchor(name) })
    }

    pub fn scan_tag(&mut self) -> Result<Tok<'a>> {
        let tok = if self.reader.byte(1) == b'<' {
            self.reader.skip(2);
            let suffix = self.tag_uri()?;
            ensure(self.reader.byte(0) == b'>')?;
            self.reader.skip(1);
            Tok::Tag { handle: None, suffix }
        } else if self.reader.is_blank(1) {
            self.reader.skip(1);
            Tok::Tag { handle: None, suffix: "!".into() }
        } else {
            let mut len = 1;
            while !self.reader.ends_word(len) && self.reader.byte(len) != b'!' {
                len += 1;
            }
            let handle = if self.reader.byte(len) == b'!' {
                self.tag_handle()?
            } else {
                self.reader.skip(1);
                "!"
            };
            Tok::Tag { handle: Some(handle), suffix: self.tag_uri()? }
        };
        ensure(self.reader.ends_word(0))?;
        Ok(tok)
    }

    fn tag_handle(&mut self) -> Result<&'a str> {
        ensure(self.reader.byte(0) == b'!')?;
        let mut len = 1;
        if self.reader.byte(1) != b' ' {
            len += self.reader.word_len(1);
            ensure(self.reader.byte(len) == b'!')?;
            len += 1;
        }
        Ok(self.reader.take(len))
    }

    fn tag_uri(&mut self) -> Result<Cow<'a, str>> {
        let mut out = Cow::Borrowed("");
        loop {
            let is_uri = |b: &&u8| b.is_ascii_alphanumeric() || b"-;/?:@&=+$,_.!~*'()[]".contains(b);
            let len = self.reader.rest().iter().take_while(is_uri).count();
            out += self.reader.take(len);
            if self.reader.byte(0) != b'%' {
                break;
            }
            out += Cow::Owned(self.uri_escapes()?);
        }
        ensure(!out.is_empty())?;
        Ok(out)
    }

    fn uri_escapes(&mut self) -> Result<String> {
        let mut codes = Vec::new();
        while self.reader.byte(0) == b'%' {
            self.reader.skip(1);
            let digit = |b: u8| (b as char).to_digit(16).ok_or(Failure::Parsing);
            codes.push((digit(self.reader.byte(0))? * 16 + digit(self.reader.byte(1))?) as u8);
            self.reader.skip(2);
        }
        String::from_utf8(codes).map_err(|_| Failure::Parsing)
    }
}
