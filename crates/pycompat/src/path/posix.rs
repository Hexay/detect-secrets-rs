//! `posixpath` functions on `str` paths.

pub fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
}

pub fn basename(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, base)| base)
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

/// `relpath` of two absolute, normalised paths.
pub fn relative(path: &str, start: &str) -> String {
    let parts = |p: &str| p.split('/').filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let (start, path) = (parts(start), parts(path));
    let common = start.iter().zip(&path).take_while(|(a, b)| a == b).count();
    let mut out = vec!["..".to_owned(); start.len() - common];
    out.extend_from_slice(&path[common..]);
    if out.is_empty() { ".".into() } else { out.join("/") }
}

pub fn to_local(path: &str) -> String {
    path.replace('\\', "/")
}

pub fn is_same(a: &str, b: &str) -> bool {
    a == b
}

pub fn realpath(absolute: &str) -> String {
    if let Ok(p) = std::fs::canonicalize(absolute) {
        return p.to_string_lossy().into_owned();
    }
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
    fn relative_walks_up() {
        assert_eq!(relative("/a/b/c", "/a/d"), "../b/c");
        assert_eq!(relative("/a", "/a"), ".");
    }
}
