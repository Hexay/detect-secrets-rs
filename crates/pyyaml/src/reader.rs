//! `yaml.reader.Reader` over a complete string. Python's trailing `'\0'` is what `byte` returns past the end.

use crate::{Failure, Result};

pub struct Reader<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pub pos: usize,
    /// Characters consumed; only distances matter.
    pub index: usize,
    pub line: usize,
    /// Characters since the line start, byte order marks excluded.
    pub column: usize,
}

/// Length in bytes of the line break at the start of `b`, or 0. `\r\n` counts as two breaks here.
pub fn break_len(b: &[u8]) -> usize {
    match b {
        [b'\n' | b'\r', ..] => 1,
        [0xc2, 0x85, ..] => 2,
        [0xe2, 0x80, 0xa8 | 0xa9, ..] => 3,
        _ => 0,
    }
}

fn is_printable(text: &str) -> bool {
    if text.is_ascii() {
        return text.bytes().all(|b| matches!(b, b'\t' | b'\n' | b'\r' | b' '..=b'~'));
    }
    text.chars().all(|c| {
        matches!(c, '\t' | '\n' | '\r' | ' '..='~' | '\u{85}' | '\u{a0}'..='\u{fffd}' | '\u{10000}'..)
    })
}

impl<'a> Reader<'a> {
    pub fn new(src: &'a str) -> Result<Self> {
        if !is_printable(src) {
            return Err(Failure::Parsing);
        }
        Ok(Self { src, bytes: src.as_bytes(), pos: 0, index: 0, line: 0, column: 0 })
    }

    pub fn byte(&self, offset: usize) -> u8 {
        self.bytes.get(self.pos + offset).copied().unwrap_or(0)
    }

    pub fn rest(&self) -> &'a [u8] {
        &self.bytes[self.pos..]
    }

    pub fn slice(&self, from: usize, to: usize) -> &'a str {
        &self.src[from..to]
    }

    pub fn break_at(&self, offset: usize) -> usize {
        self.bytes.get(self.pos + offset..).map_or(0, break_len)
    }

    /// `peek(offset) in '\0\r\n\x85\u2028\u2029'`
    pub fn ends_line(&self, offset: usize) -> bool {
        self.byte(offset) == 0 || self.break_at(offset) > 0
    }

    /// `peek(offset) in '\0 \r\n\x85\u2028\u2029'`
    pub fn ends_word(&self, offset: usize) -> bool {
        self.byte(offset) == b' ' || self.ends_line(offset)
    }

    /// `peek(offset) in '\0 \t\r\n\x85\u2028\u2029'`
    pub fn is_blank(&self, offset: usize) -> bool {
        self.byte(offset) == b'\t' || self.ends_word(offset)
    }

    /// `forward` over `len` bytes that contain no line break.
    pub fn skip(&mut self, len: usize) {
        let run = &self.bytes[self.pos..self.pos + len];
        self.pos += len;
        if run.is_ascii() {
            self.index += len;
            self.column += len;
            return;
        }
        let chars = run.iter().filter(|&&b| b & 0xc0 != 0x80).count();
        let marks = run.windows(3).filter(|w| w == b"\xef\xbb\xbf").count();
        self.index += chars;
        self.column += chars - marks;
    }

    pub fn skip_spaces(&mut self) {
        while self.byte(0) == b' ' {
            self.skip(1);
        }
    }

    /// Bytes up to the next line break or the end.
    pub fn line_rest_len(&self) -> usize {
        let rest = self.rest();
        let mut len = 0;
        while len < rest.len() && break_len(&rest[len..]) == 0 {
            len += 1;
        }
        len
    }

    pub fn skip_comment(&mut self) {
        if self.byte(0) == b'#' {
            self.skip(self.line_rest_len());
        }
    }

    /// `scan_line_break`: the normalised break, or `""` when there is none.
    pub fn line_break(&mut self) -> &'static str {
        let len = self.break_at(0);
        if len == 0 {
            return "";
        }
        let crlf = self.byte(0) == b'\r' && self.byte(1) == b'\n';
        let text = match (len, self.byte(2)) {
            (3, 0xa8) => "\u{2028}",
            (3, _) => "\u{2029}",
            _ => "\n",
        };
        self.pos += if crlf { 2 } else { len };
        self.index += if crlf { 2 } else { 1 };
        self.line += 1;
        self.column = 0;
        text
    }

    /// `---` or `...` followed by a blank.
    pub fn at_document_marker(&self, marker: &[u8]) -> bool {
        self.rest().starts_with(marker) && self.is_blank(3)
    }

    pub fn at_any_document_marker(&self) -> bool {
        self.at_document_marker(b"---") || self.at_document_marker(b"...")
    }

    /// Length of the `[0-9A-Za-z_-]*` run at `offset`.
    pub fn word_len(&self, offset: usize) -> usize {
        self.bytes[self.pos + offset..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            .count()
    }

    pub fn take(&mut self, len: usize) -> &'a str {
        let from = self.pos;
        self.skip(len);
        self.slice(from, self.pos)
    }
}
