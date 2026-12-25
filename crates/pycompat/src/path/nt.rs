//! `ntpath` functions on `str` paths. Compiled everywhere so that they can be tested everywhere.

fn is_separator(c: char) -> bool {
    matches!(c, '\\' | '/')
}

fn normcase(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

/// `splitroot`: drive or UNC share, root separator, and the rest.
fn split_root(path: &str) -> (&str, &str, &str) {
    let after = |from: usize| path[from..].find(is_separator).map(|i| from + i);
    let mut chars = path.chars();
    let (first, second) = (chars.next(), chars.next());
    if first.is_some_and(is_separator) {
        if !second.is_some_and(is_separator) {
            return ("", &path[..1], &path[1..]);
        }
        let is_device_unc = path.get(..8).is_some_and(|p| normcase(p) == r"\\?\unc\");
        let share = after(if is_device_unc { 8 } else { 2 }).and_then(|server| after(server + 1));
        return match share {
            Some(end) => (&path[..end], &path[end..end + 1], &path[end + 1..]),
            None => (path, "", ""),
        };
    }
    if second == Some(':') {
        let drive = first.map_or(0, char::len_utf8) + 1;
        let root = drive + usize::from(path[drive..].starts_with(is_separator));
        return (&path[..drive], &path[drive..root], &path[root..]);
    }
    ("", "", path)
}

pub fn is_absolute(path: &str) -> bool {
    let (drive, root, _) = split_root(path);
    !root.is_empty() && !drive.is_empty() || path.starts_with(r"\\")
}

pub fn basename(path: &str) -> &str {
    let rest = split_root(path).2;
    rest.rsplit_once(is_separator).map_or(rest, |(_, base)| base)
}

pub fn join(a: &str, b: &str) -> String {
    let (mut drive, root, rest) = split_root(a);
    let (b_drive, b_root, b_rest) = split_root(b);
    if !b_root.is_empty() {
        let drive = if !b_drive.is_empty() || drive.is_empty() { b_drive } else { drive };
        return format!("{drive}{b_root}{b_rest}");
    }
    if !b_drive.is_empty() && b_drive != drive {
        if b_drive.to_lowercase() != drive.to_lowercase() {
            return b.to_owned();
        }
        drive = b_drive;
    }
    let separator = if rest.is_empty() || rest.ends_with(is_separator) { "" } else { "\\" };
    let rest = format!("{rest}{separator}{b_rest}");
    // A UNC share needs a separator before a relative path.
    let needs_root = !rest.is_empty() && root.is_empty() && !drive.is_empty() && !drive.ends_with([':', '\\', '/']);
    format!("{drive}{}{rest}", if needs_root { "\\" } else { root })
}

pub fn normpath(path: &str) -> String {
    let path = path.replace('/', "\\");
    let (drive, root, rest) = split_root(&path);
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('\\') {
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
    let joined = format!("{drive}{root}{}", parts.join("\\"));
    if joined.is_empty() { ".".into() } else { joined }
}

/// `relpath` of two absolute, normalised paths. Python raises if the drives differ; this returns `path`.
pub fn relative(path: &str, start: &str) -> String {
    let ((drive, _, rest), (start_drive, _, start_rest)) = (split_root(path), split_root(start));
    if normcase(drive) != normcase(start_drive) {
        return path.to_owned();
    }
    let parts = |p: &str| p.split('\\').filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let (start, path) = (parts(start_rest), parts(rest));
    let common = start.iter().zip(&path).take_while(|(a, b)| normcase(a) == normcase(b)).count();
    let mut out = vec!["..".to_owned(); start.len() - common];
    out.extend_from_slice(&path[common..]);
    if out.is_empty() { ".".into() } else { out.join("\\") }
}

pub fn to_local(path: &str) -> String {
    path.replace('/', "\\")
}

/// Whether two paths are equal as `pathlib` compares them.
pub fn is_same(a: &str, b: &str) -> bool {
    normcase(a) == normcase(b)
}

pub fn realpath(absolute: &str) -> String {
    let mut existing = normpath(absolute);
    let mut missing = Vec::new();
    loop {
        if let Ok(path) = std::fs::canonicalize(&existing) {
            let resolved = without_verbatim_prefix(&path.to_string_lossy());
            return missing.iter().rev().fold(resolved, |path, part: &String| join(&path, part));
        }
        let name = basename(&existing).to_owned();
        if name.is_empty() {
            return normpath(absolute);
        }
        existing.truncate(existing.len() - name.len());
        if split_root(&existing).2.ends_with('\\') {
            existing.pop();
        }
        missing.push(name);
    }
}

fn without_verbatim_prefix(path: &str) -> String {
    match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pair of these fragments, checked against CPython by `tools/ntpath_vectors.py`.
    #[test]
    fn matches_ntpath() {
        for line in include_str!("../../testdata/ntpath.tsv").lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let [a, b, joined, normal, base] = fields[..] else { panic!("bad vector {line:?}") };
            assert_eq!(join(a, b), joined, "join {a:?} {b:?}");
            assert_eq!(normpath(joined), normal, "normpath {joined:?}");
            assert_eq!(basename(joined), base, "basename {joined:?}");
        }
    }

    #[test]
    fn relative_ignores_case() {
        assert_eq!(relative(r"C:\Repo\a\b.py", r"c:\repo"), r"a\b.py");
        assert_eq!(relative(r"C:\a", r"C:\a\b"), "..");
        assert_eq!(relative(r"C:\a", r"C:\a"), ".");
    }
}
