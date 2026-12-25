//! Port of CPython 3.14 `configparser.ConfigParser` as driven by detect-secrets' config transformers.

/// How `_parse_file` ended when it did not return lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// `configparser.Error`: the caller falls back to the raw file.
    Parsing,
    /// Any other exception escapes detect-secrets and ends the process with a traceback.
    Crash(String),
}

/// `_parse_file(file, add_header)` on already decoded, newline-translated text.
pub fn transform(_content: &str, _add_header: bool) -> Result<Vec<String>, Failure> {
    todo!()
}
