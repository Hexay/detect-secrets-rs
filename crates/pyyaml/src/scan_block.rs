//! `Scanner` methods for block scalars.

use crate::scanner::{Scanner, Tok};
use crate::{Failure, Result};

impl<'a> Scanner<'a> {
    pub fn scan_block_scalar(&mut self) -> Result<Tok<'a>> {
        let folded = self.reader.byte(0) == b'>';
        self.reader.skip(1);
        let (chomping, increment) = self.block_indicators()?;
        self.ignored_line()?;
        let min_indent = (self.indent + 1).max(1) as usize;
        let (indent, mut breaks) = match increment {
            Some(n) => {
                let indent = min_indent + n - 1;
                (indent, self.block_breaks(indent))
            }
            None => {
                let (breaks, max_indent) = self.block_indentation();
                (min_indent.max(max_indent), breaks)
            }
        };
        let mut text = String::new();
        let mut line_break = "";
        let more_indented = |b: u8| matches!(b, b' ' | b'\t');
        while self.reader.column == indent && self.reader.byte(0) != 0 {
            text += &breaks;
            let leading_text = !more_indented(self.reader.byte(0));
            text += self.reader.take(self.reader.line_rest_len());
            line_break = self.reader.line_break();
            breaks = self.block_breaks(indent);
            if self.reader.column != indent || self.reader.byte(0) == 0 {
                break;
            }
            if folded && line_break == "\n" && leading_text && !more_indented(self.reader.byte(0)) {
                if breaks.is_empty() {
                    text.push(' ');
                }
            } else {
                text += line_break;
            }
        }
        if chomping != Some(false) {
            text += line_break;
        }
        if chomping == Some(true) {
            text += &breaks;
        }
        Ok(Tok::Scalar { text: text.into(), plain: false })
    }

    fn block_indicators(&mut self) -> Result<(Option<bool>, Option<usize>)> {
        let (mut chomping, mut increment) = (None, None);
        for _ in 0..2 {
            match self.reader.byte(0) {
                c @ (b'+' | b'-') if chomping.is_none() => chomping = Some(c == b'+'),
                b'0' if increment.is_none() => return Err(Failure::Parsing),
                c @ b'1'..=b'9' if increment.is_none() => increment = Some(usize::from(c - b'0')),
                _ => break,
            }
            self.reader.skip(1);
        }
        if self.reader.ends_word(0) { Ok((chomping, increment)) } else { Err(Failure::Parsing) }
    }

    fn block_indentation(&mut self) -> (String, usize) {
        let mut breaks = String::new();
        let mut max_indent = 0;
        loop {
            if self.reader.byte(0) == b' ' {
                self.reader.skip(1);
                max_indent = max_indent.max(self.reader.column);
                continue;
            }
            match self.reader.line_break() {
                "" => return (breaks, max_indent),
                text => breaks += text,
            }
        }
    }

    fn block_breaks(&mut self, indent: usize) -> String {
        let mut breaks = String::new();
        loop {
            while self.reader.column < indent && self.reader.byte(0) == b' ' {
                self.reader.skip(1);
            }
            match self.reader.line_break() {
                "" => return breaks,
                text => breaks += text,
            }
        }
    }
}
