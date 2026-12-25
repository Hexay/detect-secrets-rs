//! `IniFileParser._get_value_and_line_offset`: maps parsed values back to source lines.

use pycompat::text::{splitlines, strip};

/// Python re-slices `self.lines` and adjusts `self.line_offset`; a cursor over the source is equivalent.
pub struct LineTracker<'a> {
    rest: Option<&'a str>,
    /// Zero-based number of the first line in `rest`.
    line: usize,
}

impl<'a> LineTracker<'a> {
    pub fn new(content: &'a str) -> Self {
        Self { rest: Some(content), line: 0 }
    }

    /// Once every line was consumed no later key can match again.
    pub fn is_exhausted(&self) -> bool {
        self.rest.is_none()
    }

    /// Calls `emit(value, line_number)` for each located value and each nextline pragma passed on the way.
    pub fn locate(&mut self, key: &str, value: &str, mut emit: impl FnMut(&str, usize)) {
        // `_construct_values_list`: the first line is kept even if empty, later blank ones are dropped.
        let lines = if value.contains(|c: char| c.is_control() || c > '\u{84}') {
            splitlines(value)
        } else {
            Vec::from_iter((!value.is_empty()).then_some(value))
        };
        let Some((&first, later)) = lines.split_first() else {
            return;
        };
        let mut later = later.iter().filter(|l| !l.is_empty());
        let mut found_key = false;

        while let Some(rest) = self.rest {
            let (raw, tail) = rest.split_once('\n').map_or((rest, None), |(l, t)| (l, Some(t)));
            let line = strip(raw);
            if is_nextline_pragma(line) {
                emit(line, self.line + 1);
            } else if line.is_empty() || line.starts_with(['#', ';']) {
            } else if !found_key {
                if matches_first_line(line, key, first) {
                    emit(first, self.line + 1);
                    found_key = true;
                }
            } else if let Some(value) = later.next() {
                emit(value, self.line + 1);
            } else {
                // This line starts the next key's search.
                return;
            }
            self.rest = tail;
            self.line += 1;
        }
    }
}

/// `re.match(r'^\s*{key}[ :=]+{value}', line)` on a stripped line.
fn matches_first_line(line: &str, key: &str, value: &str) -> bool {
    let is_separator = |c: char| matches!(c, ' ' | ':' | '=');
    let Some(rest) = line.strip_prefix(key) else {
        return false;
    };
    let after = rest.trim_start_matches(is_separator);
    let run = rest.len() - after.len();
    if run == 0 {
        return false;
    }
    if !value.starts_with(is_separator) {
        return after.starts_with(value);
    }
    // The separator run may give characters back to a value that starts with one.
    let shared = value.len() - value.trim_start_matches(is_separator).len();
    if shared < value.len() {
        return shared < run && rest[run - shared..].starts_with(value);
    }
    (1..=run.saturating_sub(shared)).any(|n| rest[n..].starts_with(value))
}

/// `^[ \t]*[#;] *pragma: ?allowlist[ -]nextline[ -]secret.*?[ \t]*$` on text without newlines.
pub fn is_nextline_pragma(line: &str) -> bool {
    let separated = |rest: &str, word: &str| -> Option<usize> {
        let tail = rest.strip_prefix([' ', '-'])?.strip_prefix(word)?;
        Some(rest.len() - tail.len())
    };
    let Some(rest) = line.trim_start_matches([' ', '\t']).strip_prefix(['#', ';']) else {
        return false;
    };
    let Some(rest) = rest.trim_start_matches(' ').strip_prefix("pragma:") else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(' ').unwrap_or(rest).strip_prefix("allowlist") else {
        return false;
    };
    separated(rest, "nextline").is_some_and(|n| separated(&rest[n..], "secret").is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_line_backtracks_into_the_separator() {
        assert!(matches_first_line("a == b", "a", "= b"));
        assert!(matches_first_line("a = :x", "a", ":x"));
        assert!(!matches_first_line("a:x", "a", ":x"));
        assert!(matches_first_line("a ====", "a", "==="));
        assert!(!matches_first_line("ab = x", "a", "x"));
        assert!(matches_first_line("a =", "a", ""));
    }

    #[test]
    fn pragma_shapes() {
        assert!(is_nextline_pragma("  #  pragma: allowlist nextline secret foo"));
        assert!(is_nextline_pragma(";pragma:allowlist-nextline-secret"));
        assert!(!is_nextline_pragma("# pragma: allowlist secret"));
        assert!(!is_nextline_pragma("x # pragma: allowlist nextline secret"));
    }
}
