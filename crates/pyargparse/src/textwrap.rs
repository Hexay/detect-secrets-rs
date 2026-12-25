//! `textwrap.wrap` / `textwrap.fill` with default options.

use crate::num::decimal_digit;

fn is_ws(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ')
}

fn is_word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn is_letter(c: char) -> bool {
    is_word(c) && decimal_digit(c).is_none()
}

fn is_word_punct(c: char) -> bool {
    is_word(c) || matches!(c, '!' | '"' | '\'' | '&' | '.' | ',' | '?')
}

/// Column widths are signed because argparse can compute negative ones on tiny terminals.
pub fn fill(text: &str, width: i64, initial_indent: &str, subsequent_indent: &str) -> String {
    wrap(text, width, initial_indent, subsequent_indent).join("\n")
}

pub fn wrap(text: &str, width: i64, initial_indent: &str, subsequent_indent: &str) -> Vec<String> {
    let text: Vec<char> = expand_tabs(text).into_iter().map(|c| if is_ws(c) { ' ' } else { c }).collect();
    let mut chunks = split(&text);
    chunks.reverse();
    let mut lines: Vec<String> = Vec::new();
    while !chunks.is_empty() {
        let indent = if lines.is_empty() { initial_indent } else { subsequent_indent };
        let width = width - indent.chars().count() as i64;
        let mut line: Vec<Vec<char>> = Vec::new();
        let mut len = 0;
        if !lines.is_empty() && chunks.last().is_some_and(|c| is_blank(c)) {
            chunks.pop();
        }
        while let Some(chunk) = chunks.pop_if(|c| len + c.len() as i64 <= width) {
            len += chunk.len() as i64;
            line.push(chunk);
        }
        if chunks.last().is_some_and(|c| c.len() as i64 > width) {
            break_long_word(&mut chunks, &mut line, if width < 1 { 1 } else { width - len });
        }
        line.pop_if(|c| is_blank(c));
        if !line.is_empty() {
            lines.push(indent.chars().chain(line.into_iter().flatten()).collect());
        }
    }
    lines
}

fn is_blank(chunk: &[char]) -> bool {
    chunk.iter().all(|&c| pycompat::text::is_space(c))
}

fn expand_tabs(text: &str) -> Vec<char> {
    let mut out = Vec::new();
    let mut column = 0;
    for c in text.chars() {
        match c {
            '\t' => {
                let pad = 8 - column % 8;
                out.extend(std::iter::repeat_n(' ', pad));
                column += pad;
            }
            '\n' | '\r' => {
                out.push(c);
                column = 0;
            }
            _ => {
                out.push(c);
                column += 1;
            }
        }
    }
    out
}

fn break_long_word(chunks: &mut Vec<Vec<char>>, line: &mut Vec<Vec<char>>, space_left: i64) {
    if space_left <= 0 {
        if line.is_empty() {
            line.extend(chunks.pop());
        }
        return;
    }
    let chunk = chunks.last_mut().expect("caller saw a chunk");
    let space = space_left as usize;
    let mut end = space.min(chunk.len());
    if chunk.len() > space
        && let Some(hyphen) = chunk[..space].iter().rposition(|&c| c == '-')
        && chunk[..hyphen].iter().any(|&c| c != '-')
    {
        end = hyphen + 1;
    }
    line.push(chunk.drain(..end).collect());
}

/// `TextWrapper.wordsep_re.split`, without the empty strings.
fn split(text: &[char]) -> Vec<Vec<char>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < text.len() {
        let end = chunk_end(text, pos);
        out.push(text[pos..end].to_vec());
        pos = end;
    }
    out
}

fn chunk_end(text: &[char], start: usize) -> usize {
    let at = |i: usize, f: fn(char) -> bool| text.get(i).is_some_and(|&c| f(c));
    let before = |i: usize, n: usize, f: fn(char) -> bool| i >= n && f(text[i - n]);
    let dash = |c| c == '-';
    // End of a run of two or more dashes that a word character follows.
    let em_dash_end = |i: usize| {
        let end = i + text[i..].iter().take_while(|&&c| c == '-').count();
        (end >= i + 2 && at(end, is_word)).then_some(end)
    };

    if is_ws(text[start]) {
        return start + text[start..].iter().take_while(|&&c| is_ws(c)).count();
    }
    if before(start, 1, is_word_punct)
        && let Some(end) = em_dash_end(start)
    {
        return end;
    }
    for i in start + 1.. {
        if at(i, dash) {
            let left = before(i, 1, is_letter)
                && (before(i, 2, is_letter) || (before(i, 2, dash) && before(i, 3, is_letter)));
            let right = at(i + 1, is_letter) && (at(i + 2, is_letter) || (at(i + 2, dash) && at(i + 3, is_letter)));
            if left && right {
                return i + 1;
            }
        }
        if i >= text.len() || is_ws(text[i]) || (before(i, 1, is_word_punct) && em_dash_end(i).is_some()) {
            return i;
        }
    }
    unreachable!("the loop returns at the end of the text")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_the_python_docs() {
        let text: Vec<char> = "Look, goof-ball -- use the -b option!--x".chars().collect();
        let chunks: Vec<String> = split(&text).into_iter().map(String::from_iter).collect();
        assert_eq!(
            chunks,
            ["Look,", " ", "goof-", "ball", " ", "--", " ", "use", " ", "the", " ", "-b", " ", "option!", "--", "x"]
        );
    }

    #[test]
    fn long_words_break() {
        assert_eq!(wrap("aaa bbbbbbbbbbbb-cc dd", 8, "", "  "), ["aaa bbbb", "  bbbbbb", "  bb-cc", "  dd"]);
    }
}
