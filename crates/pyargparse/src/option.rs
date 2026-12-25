//! Deciding whether a string is an option, and which one.

use crate::model::Parser;
use crate::num::decimal_digit;

/// One reading of an option string. `action` is `None` when no such option exists.
pub struct Candidate {
    pub action: Option<usize>,
    pub flag: String,
    pub has_equals: bool,
    pub explicit: Option<String>,
}

impl Parser {
    pub(crate) fn find_flag(&self, flag: &str) -> Option<usize> {
        self.args.iter().position(|a| a.flags.contains(&flag))
    }

    /// `_parse_optional`: `None` means the string is a positional.
    pub(crate) fn read_option(&self, text: &str) -> Option<Vec<Candidate>> {
        let whole = |action| {
            Some(vec![Candidate { action, flag: text.to_owned(), has_equals: false, explicit: None }])
        };
        if !text.starts_with('-') {
            return None;
        }
        if let Some(action) = self.find_flag(text) {
            return whole(Some(action));
        }
        if text.len() == 1 {
            return None;
        }
        if let Some((flag, value)) = text.split_once('=')
            && let Some(action) = self.find_flag(flag)
        {
            return Some(vec![Candidate {
                action: Some(action),
                flag: flag.to_owned(),
                has_equals: true,
                explicit: Some(value.to_owned()),
            }]);
        }
        let candidates = self.abbreviations(text);
        if !candidates.is_empty() {
            return Some(candidates);
        }
        let number = text[1..].strip_prefix('.').unwrap_or(&text[1..]);
        if number.chars().next().is_some_and(|c| decimal_digit(c).is_some()) || text.contains(' ') {
            return None;
        }
        whole(None)
    }

    /// `_get_option_tuples`.
    fn abbreviations(&self, text: &str) -> Vec<Candidate> {
        let (prefix, value) = text.split_once('=').map_or((text, None), |(p, v)| (p, Some(v)));
        let short_len = 1 + text[1..].chars().next().map_or(0, char::len_utf8);
        let is_long = text.starts_with("--");
        let mut out = Vec::new();
        for (action, arg) in self.args.iter().enumerate() {
            for flag in arg.flags {
                let (has_equals, explicit) = if !is_long && *flag == &text[..short_len] {
                    (false, Some(&text[short_len..]))
                } else if flag.starts_with(prefix) {
                    (value.is_some(), value)
                } else {
                    continue;
                };
                out.push(Candidate {
                    action: Some(action),
                    flag: (*flag).to_owned(),
                    has_equals,
                    explicit: explicit.map(str::to_owned),
                });
            }
        }
        out
    }
}
