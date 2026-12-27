//! `filters.heuristic`.

use std::sync::LazyLock;

use memchr::memmem;
use pycompat::path::{basename, extension};
use pyre::IGNORECASE;

use crate::lazy_regex::LazyRegex;

const SEQUENCES: [&str; 6] = [
    "ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/",
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZ+/",
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ",
    "01234567890123456789",
    "0123456789ABCDEFABCDEF0123456789ABCDEFABCDEF",
    "ABCDEFGHIJKLMNOPQRSTUVWXYZ=/",
];

const IGNORED_EXTENSIONS: [&str; 39] = [
    ".7z", ".bin", ".bmp", ".bz2", ".class", ".css", ".dmg", ".doc", ".eot", ".exe", ".gif", ".gz", ".ico", ".iml",
    ".ipr", ".iws", ".jar", ".jpg", ".jpeg", ".lock", ".map", ".mo", ".pdf", ".png", ".prefs", ".psd", ".rar",
    ".realm", ".s7z", ".sum", ".svg", ".tar", ".tif", ".tiff", ".ttf", ".webp", ".woff", ".xls", ".xlsx",
];

const LOCK_FILES: [&str; 12] = [
    "Brewfile.lock.json",
    "Cartfile.resolved",
    "composer.lock",
    "Gemfile.lock",
    "Package.resolved",
    "package-lock.json",
    "Podfile.lock",
    "yarn.lock",
    "Pipfile.lock",
    "poetry.lock",
    "Cargo.lock",
    "packages.lock.json",
];

pub fn is_sequential_string(secret: &str) -> bool {
    // `str.upper()` can turn non-ASCII text into ASCII, e.g. U+017F and U+FB01.
    let upper = secret.to_uppercase();
    upper.len() <= SEQUENCES[2].len() && SEQUENCES.iter().any(|s| s.contains(&upper))
}

/// `[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}` anywhere, ignoring case.
pub fn is_potential_uuid(secret: &str) -> bool {
    let is_uuid = |w: &[u8]| {
        w.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
    };
    secret.as_bytes().windows(36).any(is_uuid)
}

pub fn id_regex() -> LazyRegex {
    LazyRegex::new(r"(^(id|myid|userid)|_id)s?[^a-z0-9]", IGNORECASE)
}

/// Where `id_regex` first matches in a line, for asking about many secrets of that line.
pub struct IdMatch(Option<(usize, usize)>);

impl IdMatch {
    pub fn find(regex: &LazyRegex, line: &str) -> Self {
        IdMatch(regex.search(line).and_then(|m| m.span(0)))
    }

    /// `is_likely_id_string`: whether the regex matches in the text before the first occurrence of `secret`, which has
    /// to be in `line`. Nothing in the regex looks past its match, so a match in a prefix is one in the whole line.
    pub fn is_before(&self, regex: &LazyRegex, line: &str, secret: &str) -> bool {
        let Some((start, end)) = self.0 else { return false };
        // Holds every occurrence that begins before `end`.
        let prefix = &line.as_bytes()[..line.len().min(end + secret.len().saturating_sub(1))];
        match memmem::find(prefix, secret.as_bytes()) {
            None => true,
            Some(at) => at > start && regex.is_match_to(line, at),
        }
    }
}

pub fn is_non_text_file(filename: &str) -> bool {
    let ext = extension(filename);
    ext == ".zip" || IGNORED_EXTENSIONS.contains(&ext)
}

pub fn is_lock_file(filename: &str) -> bool {
    LOCK_FILES.contains(&basename(filename))
}

/// `{secret}`, `<secret>` or `${secret}`; strings too short to index count as templated.
pub fn is_templated_secret(secret: &str) -> bool {
    match secret.as_bytes() {
        [] | [b'$'] => true,
        [b'{', .., b'}'] | [b'<', .., b'>'] | [b'$', b'{', .., b'}'] => true,
        _ => false,
    }
}

pub fn is_indirect_reference(line: &str) -> bool {
    static REGEX: LazyLock<LazyRegex> =
        LazyLock::new(|| LazyRegex::new(r"([^\v=!:]*)\s*(:=?|[!=]{1,3})\s*([\w.-]+[\[\(][^\v]*[\]\)])", 0));
    line.contains([':', '=', '!'])
        && line.contains(['[', '('])
        && line.contains([']', ')'])
        && line.chars().count() <= 1000
        && REGEX.is_match(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line of up to six pieces, with every substring of it as the secret.
    #[test]
    fn id_match_agrees_with_searching_each_prefix() {
        const PIECES: [&str; 6] = ["id", "s", "_id", "=", "my", "\u{17f}"];
        let regex = id_regex();
        for seed in 0..6usize.pow(6) {
            let line: String = (0..6).map(|i| PIECES[seed / 6usize.pow(i) % 6]).collect();
            let id = IdMatch::find(&regex, &line);
            let bounds: Vec<usize> = (0..=line.len()).filter(|&i| line.is_char_boundary(i)).collect();
            for (i, &from) in bounds.iter().enumerate() {
                for &to in &bounds[i..bounds.len().min(i + 4)] {
                    let secret = &line[from..to];
                    let expected = regex.is_match_to(&line, line.find(secret).unwrap());
                    assert_eq!(id.is_before(&regex, &line, secret), expected, "{line:?} {secret:?}");
                }
            }
        }
    }
}
