//! `str` methods whose character classes differ from Rust's.

use std::fs::File;
use std::io::{self, Read};

use memchr::{memchr, memchr_iter};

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
    // Counting first is quick, and growing the list would cost more time and memory.
    let mut out = Vec::with_capacity(memchr_iter(b'\n', s.as_bytes()).count() + 1);
    let mut start = 0;
    for newline in memchr_iter(b'\n', s.as_bytes()) {
        out.push(&s[start..=newline]);
        start = newline + 1;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Enough to recognise a binary file without reading all of it.
const PROBE: usize = 64 << 10;

/// Text-mode `open(...).read()`. `None` is `UnicodeDecodeError`.
pub fn read_text(path: &str) -> io::Result<Option<String>> {
    let mut file = File::open(path)?;
    let size = file.metadata().map_or(0, |m| m.len() as usize);
    // With a byte to spare, one more read is enough to see the end of a small file.
    let mut bytes = vec![0; size.min(PROBE) + 1];
    let mut filled = 0;
    while filled < bytes.len() {
        match file.read(&mut bytes[filled..]) {
            Ok(0) => {
                bytes.truncate(filled);
                return Ok(decode_text(bytes));
            }
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    // A character cut off at the end of the probe has no `error_len`.
    if std::str::from_utf8(&bytes).is_err_and(|e| e.error_len().is_some()) {
        return Ok(None);
    }
    bytes.reserve_exact(size.saturating_sub(bytes.len()));
    file.read_to_end(&mut bytes)?;
    Ok(decode_text(bytes))
}

/// Strict UTF-8 with universal newlines. `None` is `UnicodeDecodeError`.
pub fn decode_text(mut bytes: Vec<u8>) -> Option<String> {
    if memchr(b'\r', &bytes).is_some() {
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
    fn readlines_keeps_newlines() {
        assert_eq!(readlines("a\n\nb"), ["a\n", "\n", "b"]);
        assert_eq!(readlines("a\n"), ["a\n"]);
        assert!(readlines("").is_empty());
    }

    #[test]
    fn files_of_every_size_are_read_whole() {
        let path = std::env::temp_dir().join(format!("pycompat-read-{}", std::process::id()));
        for size in [0, 1, PROBE - 1, PROBE, PROBE + 1, PROBE + 2, 3 * PROBE] {
            // Two-byte characters after an odd start, so that one of them straddles the end of the probe.
            let text: String = "xé".chars().chain(std::iter::repeat('é')).take(size).collect();
            std::fs::write(&path, &text).unwrap();
            assert!(read_text(path.to_str().unwrap()).unwrap().unwrap() == text, "{size}");
        }
        std::fs::write(&path, [vec![b'a'; 2 * PROBE], vec![0xff]].concat()).unwrap();
        assert_eq!(read_text(path.to_str().unwrap()).unwrap(), None);
        std::fs::remove_file(&path).unwrap();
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
