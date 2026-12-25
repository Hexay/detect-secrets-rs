//! `yaml.scanner.Scanner`: token queue, simple keys and indentation. The queue is filled exactly as lazily as in
//! PyYAML, because detect-secrets reads line numbers from the scanner's current position.

use crate::reader::Reader;
use crate::{Failure, Result};
use std::borrow::Cow;
use std::collections::VecDeque;

#[derive(Debug, PartialEq)]
pub enum Tok<'a> {
    StreamStart,
    StreamEnd,
    YamlDirective { major_is_one: bool },
    TagDirective { handle: &'a str, prefix: Cow<'a, str> },
    OtherDirective,
    DocStart,
    DocEnd,
    BlockSeqStart,
    BlockMapStart,
    BlockEnd,
    FlowSeqStart,
    FlowMapStart,
    FlowSeqEnd,
    FlowMapEnd,
    Key,
    Value,
    BlockEntry,
    FlowEntry,
    Alias(&'a str),
    Anchor(&'a str),
    Tag { handle: Option<&'a str>, suffix: Cow<'a, str> },
    Scalar { text: Cow<'a, str>, plain: bool },
}

pub struct Token<'a> {
    pub tok: Tok<'a>,
    /// Line of the start mark.
    pub line: usize,
}

pub struct SimpleKey {
    level: i64,
    pub token: usize,
    required: bool,
    index: usize,
    pub line: usize,
    pub column: i64,
}

pub struct Scanner<'a> {
    pub reader: Reader<'a>,
    pub tokens: VecDeque<Token<'a>>,
    pub done: bool,
    /// Goes negative after an unmatched `]`, which PyYAML treats as flow context.
    pub flow_level: i64,
    pub taken: usize,
    pub indent: i64,
    indents: Vec<i64>,
    pub allow_simple_key: bool,
    /// At most one per level; levels, token numbers and positions all increase together.
    pub keys: VecDeque<SimpleKey>,
}

impl<'a> Scanner<'a> {
    pub fn new(src: &'a str) -> Result<Self> {
        Ok(Self {
            reader: Reader::new(src)?,
            tokens: VecDeque::from([Token { tok: Tok::StreamStart, line: 0 }]),
            done: false,
            flow_level: 0,
            taken: 0,
            indent: -1,
            indents: Vec::new(),
            allow_simple_key: true,
            keys: VecDeque::new(),
        })
    }

    /// `peek_token`; the queue is only ever empty after `StreamEnd` was taken.
    pub fn peek(&mut self) -> Result<&Token<'a>> {
        while self.need_more()? {
            self.fetch_more()?;
        }
        Ok(self.tokens.front().expect("peeked past the end of the stream"))
    }

    pub fn next(&mut self) -> Result<Token<'a>> {
        self.peek()?;
        self.taken += 1;
        Ok(self.tokens.pop_front().expect("peek filled the queue"))
    }

    fn need_more(&mut self) -> Result<bool> {
        if self.done {
            return Ok(false);
        }
        if self.tokens.is_empty() {
            return Ok(true);
        }
        self.drop_stale_keys()?;
        Ok(self.keys.front().is_some_and(|k| k.token == self.taken))
    }

    pub fn push(&mut self, tok: Tok<'a>) {
        self.tokens.push_back(Token { tok, line: self.reader.line });
    }

    pub fn column(&self) -> i64 {
        self.reader.column as i64
    }

    pub fn skip_to_next_token(&mut self) {
        if self.reader.pos == 0 && self.reader.rest().starts_with(b"\xef\xbb\xbf") {
            self.reader.skip(3);
        }
        loop {
            self.reader.skip_spaces();
            self.reader.skip_comment();
            if self.reader.line_break().is_empty() {
                return;
            }
            if self.flow_level == 0 {
                self.allow_simple_key = true;
            }
        }
    }

    pub fn drop_stale_keys(&mut self) -> Result<()> {
        while let Some(key) = self.keys.front() {
            if key.line == self.reader.line && self.reader.index - key.index <= 1024 {
                break;
            }
            if key.required {
                return Err(Failure::Parsing);
            }
            self.keys.pop_front();
        }
        Ok(())
    }

    pub fn save_key(&mut self) -> Result<()> {
        if !self.allow_simple_key {
            return Ok(());
        }
        self.remove_key()?;
        self.keys.push_back(SimpleKey {
            level: self.flow_level,
            token: self.taken + self.tokens.len(),
            required: self.flow_level == 0 && self.indent == self.column(),
            index: self.reader.index,
            line: self.reader.line,
            column: self.column(),
        });
        Ok(())
    }

    pub fn take_key(&mut self) -> Option<SimpleKey> {
        self.keys.pop_back_if(|k| k.level == self.flow_level)
    }

    pub fn remove_key(&mut self) -> Result<()> {
        match self.take_key() {
            Some(key) if key.required => Err(Failure::Parsing),
            _ => Ok(()),
        }
    }

    pub fn unwind_indent(&mut self, column: i64) {
        if self.flow_level != 0 {
            return;
        }
        while self.indent > column {
            self.indent = self.indents.pop().expect("every indent has a parent");
            self.push(Tok::BlockEnd);
        }
    }

    pub fn add_indent(&mut self, column: i64) -> bool {
        let deeper = self.indent < column;
        if deeper {
            self.indents.push(self.indent);
            self.indent = column;
        }
        deeper
    }
}
