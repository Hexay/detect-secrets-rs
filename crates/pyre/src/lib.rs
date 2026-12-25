//! Backtracking regex engine with the matching semantics of CPython 3.14 `re` on `str`.

mod ast;
mod charset;
mod escape;
mod first;
mod group;
mod ir;
mod matcher;
mod parser;
mod prefix;
mod program;
mod search;
mod state;
mod tables;
mod token;
mod unicode;
mod utf8;

pub use search::Regex;

pub const IGNORECASE: u32 = 2;
pub const MULTILINE: u32 = 8;
pub const DOTALL: u32 = 16;
pub const VERBOSE: u32 = 64;
pub const ASCII: u32 = 256;

/// `re.error`: `Display` prints what `str(exc)` would.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// Byte offsets per group; index 0 is the whole match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captures(pub Vec<Option<(usize, usize)>>);

impl Captures {
    pub fn span(&self, group: usize) -> Option<(usize, usize)> {
        self.0[group]
    }

    /// The group text, or `""` when it did not participate (what `findall` reports).
    pub fn text<'h>(&self, hay: &'h str, group: usize) -> &'h str {
        self.0[group].map_or("", |(s, e)| &hay[s..e])
    }
}
