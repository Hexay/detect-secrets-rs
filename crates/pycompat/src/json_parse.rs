//! `json.loads`, accepting exactly what CPython's decoder accepts.

use crate::json::{Object, Value};

/// CPython raises `RecursionError` for deep nesting; this bound keeps the recursive parser off the stack guard.
const MAX_DEPTH: usize = 2000;
/// `sys.get_int_max_str_digits()`: longer integers raise `ValueError`.
const MAX_INT_DIGITS: usize = 4300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError;

type Result<T> = std::result::Result<T, ParseError>;

/// A lone `\ud800`-style surrogate becomes U+FFFD, because Rust strings cannot hold one.
pub fn loads(text: &str) -> Result<Value> {
    let mut p = Parser { text, bytes: text.as_bytes(), pos: 0 };
    p.skip_ws();
    let value = p.value(0)?;
    p.skip_ws();
    if p.pos == p.bytes.len() { Ok(value) } else { Err(ParseError) }
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, token: &str) -> bool {
        let hit = self.bytes[self.pos..].starts_with(token.as_bytes());
        if hit {
            self.pos += token.len();
        }
        hit
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return Err(ParseError);
        }
        match self.peek().ok_or(ParseError)? {
            b'"' => self.string().map(Value::Str),
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'-' | b'0'..=b'9' => self.number(),
            _ => self.literal(),
        }
    }

    fn literal(&mut self) -> Result<Value> {
        for (token, value) in [
            ("null", Value::Null),
            ("true", Value::Bool(true)),
            ("false", Value::Bool(false)),
            ("NaN", Value::Float(f64::NAN)),
            ("Infinity", Value::Float(f64::INFINITY)),
        ] {
            if self.eat(token) {
                return Ok(value);
            }
        }
        Err(ParseError)
    }

    fn object(&mut self, depth: usize) -> Result<Value> {
        self.pos += 1;
        let mut out = Object::new();
        self.skip_ws();
        if self.eat("}") {
            return Ok(Value::Object(out));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err(ParseError);
            }
            let key = self.string()?;
            self.skip_ws();
            if !self.eat(":") {
                return Err(ParseError);
            }
            self.skip_ws();
            let value = self.value(depth + 1)?;
            out.insert(key, value);
            self.skip_ws();
            if self.eat("}") {
                return Ok(Value::Object(out));
            }
            if !self.eat(",") {
                return Err(ParseError);
            }
            self.skip_ws();
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value> {
        self.pos += 1;
        let mut out = Vec::new();
        self.skip_ws();
        if self.eat("]") {
            return Ok(Value::Array(out));
        }
        loop {
            out.push(self.value(depth + 1)?);
            self.skip_ws();
            if self.eat("]") {
                return Ok(Value::Array(out));
            }
            if !self.eat(",") {
                return Err(ParseError);
            }
            self.skip_ws();
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.pos;
        if self.eat("-Infinity") {
            return Ok(Value::Float(f64::NEG_INFINITY));
        }
        self.eat("-");
        let int_digits = if self.eat("0") { 1 } else { self.digits() };
        if int_digits == 0 {
            return Err(ParseError);
        }
        let mut end = self.pos;
        let mut is_float = false;
        if self.eat(".") && self.digits() > 0 {
            end = self.pos;
            is_float = true;
        }
        self.pos = end;
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if self.digits() > 0 {
                end = self.pos;
                is_float = true;
            }
        }
        self.pos = end;
        let token = &self.text[start..end];
        if is_float {
            return token.parse().map(Value::Float).map_err(|_| ParseError);
        }
        if int_digits > MAX_INT_DIGITS {
            return Err(ParseError);
        }
        Ok(token.parse().map_or_else(|_| Value::BigInt(token.to_owned()), Value::Int))
    }

    fn string(&mut self) -> Result<String> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let start = self.pos;
            while !matches!(self.peek().ok_or(ParseError)?, b'"' | b'\\' | 0..=0x1f) {
                self.pos += 1;
            }
            out.push_str(&self.text[start..self.pos]);
            self.pos += 1;
            match self.bytes[self.pos - 1] {
                b'"' => return Ok(out),
                b'\\' => out.push(self.escape()?),
                _ => return Err(ParseError),
            }
        }
    }

    fn escape(&mut self) -> Result<char> {
        let c = self.peek().ok_or(ParseError)?;
        self.pos += 1;
        Ok(match c {
            b'"' | b'\\' | b'/' => c as char,
            b'b' => '\x08',
            b'f' => '\x0c',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => return self.unicode_escape(),
            _ => return Err(ParseError),
        })
    }

    fn unicode_escape(&mut self) -> Result<char> {
        let high = self.hex4()?;
        if (0xd800..0xdc00).contains(&high) && self.bytes[self.pos..].starts_with(b"\\u") {
            let resume = self.pos;
            self.pos += 2;
            let low = self.hex4()?;
            if (0xdc00..0xe000).contains(&low) {
                let code = 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00);
                return char::from_u32(code).ok_or(ParseError);
            }
            self.pos = resume;
        }
        Ok(char::from_u32(high).unwrap_or('\u{fffd}'))
    }

    fn hex4(&mut self) -> Result<u32> {
        let digits = self.bytes.get(self.pos..self.pos + 4).ok_or(ParseError)?;
        self.pos += 4;
        digits.iter().try_fold(0, |acc, &b| Some(acc * 16 + (b as char).to_digit(16)?)).ok_or(ParseError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_and_rejects_like_python() {
        for ok in ["1", " [1.5e3 , -0]\n", "NaN", "-Infinity", "\"\\ud83d\\ude00\"", "\"\\ud800x\"", "1E5"] {
            assert!(loads(ok).is_ok(), "{ok}");
        }
        for bad in ["", "01", "1.", "[1,]", "{\"a\":1,}", "'a'", "\"\t\"", "\"\\x\"", "1 2", "+1", "\u{feff}1", "{,}"] {
            assert!(loads(bad).is_err(), "{bad}");
        }
    }
}
