//! `filters.allowlist`: inline `pragma: allowlist secret` comments.

use pycompat::path::extension;

use crate::lazy_regex::LazyRegex;

/// Comment openers and closers as regexes. YAML files only honour the first pair.
const COMMENTS: [(&str, &str); 6] =
    [("#", ""), ("//", ""), (r"/\*", r" *\*/"), ("'", ""), ("--", ""), (r"<!--[# \t]*?", " *?-->")];

pub struct Allowlist {
    same_line: Vec<LazyRegex>,
    next_line: Vec<LazyRegex>,
}

impl Allowlist {
    pub fn new() -> Self {
        let compile = |anchor: &str, list: &str, next: &str| -> Vec<LazyRegex> {
            COMMENTS
                .iter()
                .map(|(start, end)| {
                    let pattern =
                        format!(r"{anchor}[ \t]*{start} *pragma: ?{list}{next}[ -]secret.*?{end}[ \t]*$");
                    LazyRegex::new(pattern, 0)
                })
                .collect()
        };
        Allowlist {
            same_line: compile("", "(allow|white)list", ""),
            next_line: compile("^", "allowlist", "[ -]nextline"),
        }
    }

    /// `is_line_allowlisted`.
    pub fn allows(&self, filename: &str, line: &str, previous_line: &str) -> bool {
        let count = if extension(filename) == ".yaml" { 1 } else { COMMENTS.len() };
        let any = |regexes: &[LazyRegex], text: &str| {
            text.contains("pragma:") && regexes[..count].iter().any(|r| r.is_match(text))
        };
        any(&self.same_line, line) || any(&self.next_line, previous_line)
    }
}
