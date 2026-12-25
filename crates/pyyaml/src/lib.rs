//! Port of PyYAML 6 `SafeLoader` (pure Python path) as driven by detect-secrets' `YAMLFileParser`.

mod compose;
mod construct;
mod fetch;
mod flatten;
mod lines;
mod number;
mod parse_collections;
mod parser;
mod reader;
mod scan_block;
mod scan_props;
mod scan_scalars;
mod scanner;
mod search;
mod tag;
#[cfg(test)]
mod tests;
mod timestamp;
mod value;

/// How `YAMLTransformer.parse_file` ended when it did not return lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// `yaml.YAMLError`: the caller falls back to the raw file.
    Parsing,
    /// Any other exception escapes detect-secrets and ends the process with a traceback.
    /// The text is the last traceback line, `Class: message`.
    Crash(String),
}

type Result<T> = std::result::Result<T, Failure>;

fn crash<T>(class: &str, message: impl std::fmt::Display) -> Result<T> {
    Err(Failure::Crash(format!("{class}: {message}")))
}

fn recursion_error<T>() -> Result<T> {
    crash("RecursionError", "maximum recursion depth exceeded")
}

/// `YAMLTransformer.parse_file` on already decoded, newline-translated text.
pub fn transform(content: &str) -> Result<Vec<String>> {
    let composition = compose::compose(content)?;
    let Some(root) = composition.root else { return Ok(Vec::new()) };
    let document = construct::construct(composition, root)?;
    let source: Vec<&str> = pycompat::text::splitlines(content);
    let entries = search::entries(&document, root, source.len())?;
    lines::render(&document, entries, &source)
}
