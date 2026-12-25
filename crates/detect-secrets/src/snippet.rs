//! `util.code_snippet`: a scanned line together with its neighbours.

const LINES_OF_CONTEXT: usize = 5;

#[derive(Debug, Clone, Copy)]
pub struct Snippet<'a, S> {
    pub lines: &'a [S],
    /// Zero-based index of the first line of `lines` in the file.
    pub start_line: usize,
    pub target_index: usize,
}

impl<'a, S: AsRef<str>> Snippet<'a, S> {
    /// `get_code_snippet`; `line_number` is one-based.
    pub fn around(lines: &'a [S], line_number: usize) -> Self {
        let target = line_number - 1;
        let end = (target + LINES_OF_CONTEXT + 1).min(lines.len());
        let start = target.saturating_sub(LINES_OF_CONTEXT);
        Snippet { lines: &lines[start.min(end)..end], start_line: start, target_index: target - start }
    }

    pub fn previous_line(&self) -> &'a str {
        if self.target_index == 0 {
            return "";
        }
        self.lines.get(self.target_index - 1).map_or("", |l| l.as_ref())
    }

    pub fn iter(&self) -> impl Iterator<Item = &'a str> + use<'a, S> {
        self.lines.iter().map(|l| l.as_ref())
    }
}
