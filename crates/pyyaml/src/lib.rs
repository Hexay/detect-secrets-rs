//! Port of PyYAML 6 `SafeLoader` (pure Python path) as driven by detect-secrets' `YAMLFileParser`.

/// How `YAMLTransformer.parse_file` ended when it did not return lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// `yaml.YAMLError`: the caller falls back to the raw file.
    Parsing,
    /// Any other exception escapes detect-secrets and ends the process with a traceback.
    Crash(String),
}

/// `YAMLTransformer.parse_file` on already decoded, newline-translated text.
pub fn transform(_content: &str) -> Result<Vec<String>, Failure> {
    todo!()
}
