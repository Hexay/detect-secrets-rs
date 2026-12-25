//! `os.path` functions on `str` paths, with the rules of the system this is built for.

#[cfg_attr(not(windows), allow(dead_code))]
mod nt;
#[cfg_attr(windows, allow(dead_code))]
mod posix;

#[cfg(windows)]
use nt as native;
#[cfg(not(windows))]
use posix as native;

/// `is_same` compares as `pathlib` does; `to_local` is upstream's `convert_local_os_path`.
pub use native::{basename, is_same, join, normpath, to_local};

/// Extension part of `os.path.splitext`: leading dots of the file name never start an extension.
pub fn extension(path: &str) -> &str {
    let base = basename(path);
    match base.rfind('.') {
        Some(dot) if base[..dot].bytes().any(|b| b != b'.') => &base[dot..],
        _ => "",
    }
}

pub fn getcwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn absolute(path: &str) -> String {
    if native::is_absolute(path) { path.to_owned() } else { join(&getcwd(), path) }
}

pub fn abspath(path: &str) -> String {
    normpath(&absolute(path))
}

/// `os.path.relpath(path, start)`; an empty `start` means the current directory. `path` must not be empty.
pub fn relpath(path: &str, start: &str) -> String {
    native::relative(&abspath(path), &abspath(if start.is_empty() { "." } else { start }))
}

/// `os.path.realpath(path)` (non-strict): missing components are kept as they are.
pub fn realpath(path: &str) -> String {
    native::realpath(&absolute(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_matches_splitext() {
        for (path, want) in [
            ("a/b.tar.gz", ".gz"),
            (".env", ""),
            ("a.d/x", ""),
            ("..a.b", ".b"),
            ("a.", "."),
            ("...x", ""),
        ] {
            assert_eq!(extension(path), want, "{path}");
        }
    }

    #[test]
    fn realpath_keeps_missing_parts() {
        let here = realpath(".");
        assert_eq!(realpath("no-such-dir/x"), join(&join(&here, "no-such-dir"), "x"));
        assert_eq!(relpath("no-such-dir/../src", ""), "src");
    }
}
