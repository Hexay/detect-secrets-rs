//! Port of CPython 3.14 `configparser.ConfigParser` as driven by detect-secrets' config transformers.

mod parser;
mod tracker;

use parser::Parser;
use tracker::{LineTracker, is_nextline_pragma};

/// How `_parse_file` ended when it did not return lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// `configparser.Error`: the caller falls back to the raw file.
    Parsing,
    /// Any other exception escapes detect-secrets and ends the process with a traceback.
    /// No input is known to cause one here.
    Crash(String),
}

impl From<parser::Error> for Failure {
    fn from(_: parser::Error) -> Self {
        Failure::Parsing
    }
}

/// `_parse_file(file, add_header)` on already decoded, newline-translated text.
pub fn transform(content: &str, add_header: bool) -> Result<Vec<String>, Failure> {
    let parser = Parser::read(content, add_header)?;
    let mut tracker = LineTracker::new(content);
    let mut lines = Vec::new();
    for section in 0..parser.section_count() {
        // Later sections can then only matter by raising an interpolation error.
        if tracker.is_exhausted() && !parser.has_percent() {
            break;
        }
        for item in parser.items(section) {
            let (key, values) = item?;
            tracker.locate(key, &values, |value, number| {
                if !value.is_empty() {
                    push_value(&mut lines, key, value, number);
                }
            });
        }
    }
    Ok(lines)
}

fn push_value(lines: &mut Vec<String>, key: &str, value: &str, number: usize) {
    if lines.len() < number - 1 {
        lines.resize(number - 1, String::new());
    }
    if is_nextline_pragma(value) {
        lines.push(value.to_owned());
        return;
    }
    let quoted = ['\'', '"'].iter().any(|&q| value.starts_with(q) && value.ends_with(q));
    let value = if quoted { value.get(1..value.len() - 1).unwrap_or("") } else { value };
    lines.push(format!("{key} = \"{}\"", value.replace('"', "\\\"")));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(content: &str) -> Vec<String> {
        transform(content, false).unwrap()
    }

    #[test]
    fn multiline_values_keep_their_lines() {
        let got = ok("[s]\nk =\n    v1\n    # note\n\n    v2\nz: \"q\"\n");
        assert_eq!(got, ["", "", "k = \"v1\"", "", "", "k = \"v2\"", "z = \"q\""]);
    }

    #[test]
    fn default_section_comes_first_and_exhausts_the_lines() {
        assert_eq!(ok("[a]\nx = 1\n[DEFAULT]\ny = 2\n"), ["", "", "", "y = \"2\""]);
    }

    #[test]
    fn interpolation() {
        assert_eq!(ok("[a]\nx = 1\ny = %(x)s\n"), ["", "x = \"1\""]);
        for bad in ["%", "%(z)s", "%(y)s", "%()s", "%(x"] {
            let content = format!("[a]\nx = 1\ny = {bad}\n");
            assert_eq!(transform(&content, false), Err(Failure::Parsing), "{bad}");
        }
    }

    #[test]
    fn errors() {
        for bad in ["", "x = 1\n", "[DEFAULT]\nx = 1\n", "[a]\n[a]\n", "[a]\nx=1\nx=2\n", "[a]\n=1\n", "[]\n"] {
            assert_eq!(transform(bad, false), Err(Failure::Parsing), "{bad}");
        }
        assert_eq!(transform("[global]\n", true), Err(Failure::Parsing));
        assert_eq!(transform("", true), Ok(vec![]));
    }

    #[test]
    fn quotes_and_pragmas() {
        let got = ok("[a]\n# pragma: allowlist nextline secret\nk = \"\nj = 'a\"b'\n");
        assert_eq!(got, ["", "# pragma: allowlist nextline secret", "k = \"\"", "j = \"a\\\"b\""]);
    }
}
