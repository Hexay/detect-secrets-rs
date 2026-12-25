//! `str` methods whose character classes differ from Rust's.

use std::fs::File;
use std::io::{self, Read};

/// `str.isspace` for one character. Unlike `char::is_whitespace` this includes U+001C..U+001F.
pub fn is_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | '\x1c'..=' ') || (!c.is_ascii() && c.is_whitespace())
}

pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

pub fn lstrip(s: &str) -> &str {
    s.trim_start_matches(is_space)
}

pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// `str.splitlines()`; also splits on VT, FF, FS, GS, RS, NEL, LS and PS.
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !matches!(c, '\n'..='\r' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            continue;
        }
        out.push(&s[start..i]);
        start = i + c.len_utf8();
        if c == '\r' && matches!(chars.peek(), Some((_, '\n'))) {
            chars.next();
            start += 1;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// `file.readlines()` on newline-translated text: lines keep their trailing `\n`.
pub fn readlines(s: &str) -> Vec<&str> {
    s.split_inclusive('\n').collect()
}

/// Enough to recognise a binary file without reading all of it.
const PROBE: u64 = 64 << 10;

/// Text-mode `open(...).read()`. `None` is `UnicodeDecodeError`.
pub fn read_text(path: &str) -> io::Result<Option<String>> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    (&mut file).take(PROBE).read_to_end(&mut bytes)?;
    // A character cut off at the end of the probe has no `error_len`.
    if std::str::from_utf8(&bytes).is_err_and(|e| e.error_len().is_some()) {
        return Ok(None);
    }
    let size = file.metadata().map_or(0, |m| m.len() as usize);
    bytes.reserve_exact(size.saturating_sub(bytes.len()));
    file.read_to_end(&mut bytes)?;
    Ok(decode_text(bytes))
}

/// Strict UTF-8 with universal newlines. `None` is `UnicodeDecodeError`.
pub fn decode_text(mut bytes: Vec<u8>) -> Option<String> {
    if bytes.contains(&b'\r') {
        let mut kept = 0;
        let mut after_return = false;
        for i in 0..bytes.len() {
            let byte = bytes[i];
            if byte != b'\n' || !after_return {
                bytes[kept] = if byte == b'\r' { b'\n' } else { byte };
                kept += 1;
            }
            after_return = byte == b'\r';
        }
        bytes.truncate(kept);
    }
    String::from_utf8(bytes).ok()
}

/// `repr(str)`. Non-printable detection covers what appears in CLI messages, not all of Unicode.
pub fn repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f || (0x80..0xa1).contains(&(c as u32)) => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_follows_python() {
        assert_eq!(strip("\x1c\x1f a\u{85}\u{a0}\u{3000}"), "a");
        assert_eq!(rstrip("a\u{200b}"), "a\u{200b}");
    }

    #[test]
    fn splitlines_follows_python() {
        assert_eq!(splitlines("a\r\nb\rc\x0bd\x1ce\u{2028}f\n"), ["a", "b", "c", "d", "e", "f"]);
        assert_eq!(splitlines("\n\n"), ["", ""]);
        assert!(splitlines("").is_empty());
    }

    #[test]
    fn newlines_are_translated() {
        assert_eq!(decode_text(b"a\r\nb\r\rc\n".to_vec()).unwrap(), "a\nb\n\nc\n");
        assert_eq!(decode_text(b"\xff".to_vec()), None);
        for seed in 0..4096u32 {
            let text: String = (0..6).map(|i| ['a', '\r', '\n', 'é'][(seed >> (2 * i)) as usize & 3]).collect();
            let expected = text.replace("\r\n", "\n").replace('\r', "\n");
            assert_eq!(decode_text(text.into_bytes()).unwrap(), expected);
        }
    }

    #[test]
    fn repr_picks_quotes() {
        assert_eq!(repr("a'b"), "\"a'b\"");
        assert_eq!(repr("a'\"b"), "'a\\'\"b'");
    }
}
