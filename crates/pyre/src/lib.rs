//! Backtracking regex engine with the matching semantics of CPython 3.14 `re` on `str`.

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

pub struct Regex {}

impl Regex {
    pub fn new(_pattern: &str, _flags: u32) -> Result<Self, Error> {
        todo!()
    }

    /// Source text, as `Pattern.pattern`.
    pub fn pattern(&self) -> &str {
        todo!()
    }

    /// Number of capture groups, excluding group 0.
    pub fn groups(&self) -> usize {
        todo!()
    }

    pub fn search(&self, _hay: &str) -> Option<Captures> {
        todo!()
    }

    pub fn is_match(&self, _hay: &str) -> bool {
        todo!()
    }

    /// `Pattern.search(hay, 0, endpos)`, with `endpos` as a byte offset: `$`, `\b` and lookarounds see the end there.
    pub fn is_match_to(&self, _hay: &str, _endpos: usize) -> bool {
        todo!()
    }

    /// `Pattern.match`: anchored at the start only.
    pub fn match_start(&self, _hay: &str) -> Option<Captures> {
        todo!()
    }

    /// Successive matches as `finditer` yields them, including its empty-match rules.
    pub fn find_iter(&self, _hay: &str) -> Vec<Captures> {
        todo!()
    }
}
