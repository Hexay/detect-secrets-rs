//! `Scanner` methods that turn the next characters into queued tokens (`fetch_more_tokens`).

use crate::scanner::{Scanner, Tok, Token};
use crate::{Failure, Result};

impl<'a> Scanner<'a> {
    pub fn fetch_more(&mut self) -> Result<()> {
        self.skip_to_next_token();
        self.drop_stale_keys()?;
        self.unwind_indent(self.column());
        let r = &self.reader;
        let block = self.flow_level == 0;
        match r.byte(0) {
            0 => self.fetch_stream_end(),
            b'%' if r.column == 0 => {
                self.end_document_context()?;
                let line = self.reader.line;
                let tok = self.scan_directive()?;
                self.tokens.push_back(Token { tok, line });
                Ok(())
            }
            b'-' if r.column == 0 && r.at_document_marker(b"---") => self.fetch_document_marker(Tok::DocStart),
            b'.' if r.column == 0 && r.at_document_marker(b"...") => self.fetch_document_marker(Tok::DocEnd),
            b'[' => self.fetch_collection_start(Tok::FlowSeqStart),
            b'{' => self.fetch_collection_start(Tok::FlowMapStart),
            b']' => self.fetch_collection_end(Tok::FlowSeqEnd),
            b'}' => self.fetch_collection_end(Tok::FlowMapEnd),
            b',' => {
                self.allow_simple_key = true;
                self.remove_key()?;
                self.push_indicator(Tok::FlowEntry)
            }
            b'-' if r.is_blank(1) => self.fetch_entry(Tok::BlockSeqStart, Tok::BlockEntry, true),
            b'?' if !block || r.is_blank(1) => self.fetch_entry(Tok::BlockMapStart, Tok::Key, block),
            b':' if !block || r.is_blank(1) => self.fetch_value(),
            b'*' | b'&' => self.fetch_atom(Self::scan_anchor),
            b'!' => self.fetch_atom(Self::scan_tag),
            b'|' | b'>' if block => {
                self.allow_simple_key = true;
                self.remove_key()?;
                self.push_scanned(Self::scan_block_scalar)
            }
            b'\'' | b'"' => self.fetch_atom(Self::scan_flow_scalar),
            _ if self.starts_plain() => self.fetch_atom(Self::scan_plain),
            _ => Err(Failure::Parsing),
        }
    }

    fn starts_plain(&self) -> bool {
        let r = &self.reader;
        let c = r.byte(0);
        if !r.is_blank(0) && !b"-?:,[]{}#&*!|>'\"%@`".contains(&c) {
            return true;
        }
        !r.is_blank(1) && (c == b'-' || (self.flow_level == 0 && matches!(c, b'?' | b':')))
    }

    fn end_document_context(&mut self) -> Result<()> {
        self.unwind_indent(-1);
        self.remove_key()?;
        self.allow_simple_key = false;
        Ok(())
    }

    fn fetch_stream_end(&mut self) -> Result<()> {
        self.end_document_context()?;
        self.keys.clear();
        self.push(Tok::StreamEnd);
        self.done = true;
        Ok(())
    }

    fn fetch_document_marker(&mut self, tok: Tok<'a>) -> Result<()> {
        self.end_document_context()?;
        self.push(tok);
        self.reader.skip(3);
        Ok(())
    }

    fn push_indicator(&mut self, tok: Tok<'a>) -> Result<()> {
        self.push(tok);
        self.reader.skip(1);
        Ok(())
    }

    fn fetch_collection_start(&mut self, tok: Tok<'a>) -> Result<()> {
        self.save_key()?;
        self.flow_level += 1;
        self.allow_simple_key = true;
        self.push_indicator(tok)
    }

    fn fetch_collection_end(&mut self, tok: Tok<'a>) -> Result<()> {
        self.remove_key()?;
        self.flow_level -= 1;
        self.allow_simple_key = false;
        self.push_indicator(tok)
    }

    /// `fetch_block_entry` and `fetch_key`.
    fn fetch_entry(&mut self, start: Tok<'a>, tok: Tok<'a>, allow_key_after: bool) -> Result<()> {
        if self.flow_level == 0 {
            if !self.allow_simple_key {
                return Err(Failure::Parsing);
            }
            if self.add_indent(self.column()) {
                self.push(start);
            }
        }
        self.allow_simple_key = allow_key_after;
        self.remove_key()?;
        self.push_indicator(tok)
    }

    fn fetch_value(&mut self) -> Result<()> {
        let Some(key) = self.take_key() else {
            return self.fetch_entry(Tok::BlockMapStart, Tok::Value, self.flow_level == 0);
        };
        let at = key.token - self.taken;
        self.tokens.insert(at, Token { tok: Tok::Key, line: key.line });
        if self.flow_level == 0 && self.add_indent(key.column) {
            self.tokens.insert(at, Token { tok: Tok::BlockMapStart, line: key.line });
        }
        self.allow_simple_key = false;
        self.push_indicator(Tok::Value)
    }

    /// Alias, anchor, tag, flow scalar or plain scalar: may itself be a simple key.
    fn fetch_atom(&mut self, scan: fn(&mut Self) -> Result<Tok<'a>>) -> Result<()> {
        self.save_key()?;
        self.allow_simple_key = false;
        self.push_scanned(scan)
    }

    fn push_scanned(&mut self, scan: fn(&mut Self) -> Result<Tok<'a>>) -> Result<()> {
        let line = self.reader.line;
        let tok = scan(self)?;
        self.tokens.push_back(Token { tok, line });
        Ok(())
    }
}
