//! `posixpath` functions on `str` paths.

pub fn basename(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, base)| base)
}

/// Extension part of `os.path.splitext`: leading dots of the file name never start an extension.
pub fn extension(path: &str) -> &str {
    let base = basename(path);
    match base.rfind('.') {
        Some(dot) if base[..dot].bytes().any(|b| b != b'.') => &base[dot..],
        _ => "",
    }
}

pub fn join(a: &str, b: &str) -> String {
    if b.starts_with('/') || a.is_empty() {
        b.to_owned()
    } else if a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

pub fn normpath(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    // POSIX keeps exactly two leading slashes; three or more collapse to one.
    let slashes = path.bytes().take_while(|&b| b == b'/').count();
    let root = match slashes {
        0 => "",
        2 => "//",
        _ => "/",
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_none_or(|&p| p == "..") => {
                if root.is_empty() {
                    parts.push(part);
                }
            }
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let joined = format!("{root}{}", parts.join("/"));
    if joined.is_empty() { ".".into() } else { joined }
}

pub fn getcwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn abspath(path: &str) -> String {
    if path.starts_with('/') { normpath(path) } else { normpath(&join(&getcwd(), path)) }
}

/// `os.path.relpath(path, start)`; an empty `start` means the current directory. `path` must not be empty.
pub fn relpath(path: &str, start: &str) -> String {
    let start = abspath(if start.is_empty() { "." } else { start });
    let path = abspath(path);
    let parts = |p: &str| p.split('/').filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let (start, path) = (parts(&start), parts(&path));
    let common = start.iter().zip(&path).take_while(|(a, b)| a == b).count();
    let mut out = vec!["..".to_owned(); start.len() - common];
    out.extend_from_slice(&path[common..]);
    if out.is_empty() { ".".into() } else { out.join("/") }
}

/// `os.path.realpath(path)` (non-strict): missing components are kept as they are.
pub fn realpath(path: &str) -> String {
    if let Ok(p) = std::fs::canonicalize(if path.is_empty() { "." } else { path }) {
        return p.to_string_lossy().into_owned();
    }
    let absolute = if path.starts_with('/') { path.to_owned() } else { join(&getcwd(), path) };
    let mut resolved = String::from("/");
    let mut pending: Vec<String> = absolute.split('/').rev().map(str::to_owned).collect();
    let mut links = 0;
    while let Some(part) = pending.pop() {
        match part.as_str() {
            "" | "." => continue,
            ".." => {
                resolved = resolved.rsplit_once('/').map_or("", |(head, _)| head).to_owned();
                if resolved.is_empty() {
                    resolved.push('/');
                }
                continue;
            }
            _ => {}
        }
        let next = join(&resolved, &part);
        match std::fs::read_link(&next) {
            // A symlink loop is left unresolved, like CPython does.
            Ok(target) if links < 40 => {
                links += 1;
                let target = target.to_string_lossy().into_owned();
                if target.starts_with('/') {
                    resolved = "/".into();
                }
                pending.extend(target.split('/').rev().map(str::to_owned));
            }
            _ => resolved = next,
        }
    }
    resolved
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
    fn normpath_matches_python() {
        for (path, want) in [
            ("a//b/../c/.", "a/c"),
            ("../../a", "../../a"),
            ("/../a", "/a"),
            ("//a", "//a"),
            ("///a", "/a"),
            ("a/..", "."),
        ] {
            assert_eq!(normpath(path), want, "{path}");
        }
    }

    #[test]
    fn relpath_walks_up() {
        assert_eq!(relpath("/a/b/c", "/a/d"), "../b/c");
        assert_eq!(relpath("/a", "/a"), ".");
    }
}
