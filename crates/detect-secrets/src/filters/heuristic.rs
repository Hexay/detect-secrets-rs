//! `filters.heuristic`.

use std::sync::LazyLock;

use pycompat::path::{basename, extension};
use pyre::{IGNORECASE, Regex};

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

pub fn id_regex() -> Regex {
    Regex::new(r"(^(id|myid|userid)|_id)s?[^a-z0-9]", IGNORECASE).expect("built-in regex")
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
    static REGEX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"([^\v=!:]*)\s*(:=?|[!=]{1,3})\s*([\w.-]+[\[\(][^\v]*[\]\)])", 0).expect("built-in regex")
    });
    line.contains([':', '=', '!'])
        && line.contains(['[', '('])
        && line.contains([']', ')'])
        && line.chars().count() <= 1000
        && REGEX.is_match(line)
}
