//! `str` methods whose character classes differ from Rust's.

use std::borrow::Cow;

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

/// Text-mode `open(...).read()`: strict UTF-8 with universal newlines. `None` is `UnicodeDecodeError`.
pub fn decode_text(bytes: Vec<u8>) -> Option<String> {
    let text = String::from_utf8(bytes).ok()?;
    Some(match translate_newlines(&text) {
        Cow::Borrowed(_) => text,
        Cow::Owned(translated) => translated,
    })
}

fn translate_newlines(s: &str) -> Cow<'_, str> {
    if !s.as_bytes().contains(&b'\r') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('\r') {
        out.push_str(&rest[..i]);
        out.push('\n');
        rest = &rest[i + 1..];
        rest = rest.strip_prefix('\n').unwrap_or(rest);
    }
    out.push_str(rest);
    Cow::Owned(out)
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
    }

    #[test]
    fn repr_picks_quotes() {
        assert_eq!(repr("a'b"), "\"a'b\"");
        assert_eq!(repr("a'\"b"), "'a\\'\"b'");
    }
}
