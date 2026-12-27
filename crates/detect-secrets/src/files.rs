//! Which files a scan covers: `get_files_to_scan` and `util.git`.

use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};

use pycompat::path::{Resolver, getcwd, is_same, join, realpath};
use pycompat::text::{splitlines, strip};

use crate::crash::{Result, Stop};
use crate::log;

enum Valid {
    Everything,
    Tracked(HashSet<String>),
}

pub fn to_scan(paths: &[String], all_files: bool, root: &str) -> Result<Vec<String>> {
    let cwd = getcwd();
    let root = if root.is_empty() { cwd.clone() } else { realpath(root) };
    let mut valid = Valid::Everything;
    if !all_files && paths.iter().any(|p| Path::new(p).is_dir()) {
        let explicit_root = if is_same(&root, &cwd) { None } else { Some(root.as_str()) };
        let Some(git_root) = git_root(explicit_root)? else {
            log::warning("scan", "Did not detect git repository. Try scanning all files instead.");
            return Ok(Vec::new());
        };
        let tracked = tracked_files(&git_root, &cwd)?;
        if tracked.is_empty() {
            return Ok(Vec::new());
        }
        // Walking the current directory reaches every tracked path below it, so the walk can be skipped. A single
        // file is left to the walk because the number of hits decides how it is scanned.
        if is_same(&git_root, &cwd) && is_same(&root, &cwd) && paths == ["."] && tracked.len() > 1 {
            return Ok(tracked.into_iter().collect());
        }
        valid = Valid::Tracked(tracked);
    }

    let mut out = Vec::new();
    let mut resolver = Resolver::default();
    for path in paths {
        let mut consider = |file: &str| {
            let Some(relative) = relative_path(&root, file, &cwd, &mut resolver).filter(|r| !r.is_empty()) else {
                return;
            };
            let wanted = match &valid {
                Valid::Everything => true,
                Valid::Tracked(tracked) => tracked.contains(&relative),
            };
            if wanted {
                out.push(relative);
            }
        };
        if Path::new(path).is_file() {
            consider(&join(&root, path));
        } else {
            walk(path, &mut consider);
        }
    }
    Ok(out)
}

/// Files under `dir` as `os.walk` visits them: symlinked directories are not entered.
fn walk(dir: &str, visit: &mut impl FnMut(&str)) {
    let mut pending = vec![dir.to_owned()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            let path = join(&dir, &name);
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                pending.push(path);
            } else if !(kind.is_symlink() && Path::new(&path).is_dir()) {
                visit(&path);
            }
        }
    }
}

/// `get_relative_path`: upstream slices off the root's length without checking that it is a prefix.
fn relative_path(root: &str, path: &str, cwd: &str, resolver: &mut Resolver) -> Option<String> {
    let real = resolver.realpath(path);
    let skip = root.chars().count() + 1;
    let relative = match real.char_indices().nth(skip) {
        Some((i, _)) => &real[i..],
        None => "",
    };
    if is_same(root, cwd) && !Path::new(relative).is_file() {
        return None;
    }
    Some(relative.to_owned())
}

fn git() -> Command {
    Command::new("git")
}

fn missing_git(_: std::io::Error) -> Stop {
    Stop::Crash("FileNotFoundError: [Errno 2] No such file or directory: 'git'".into())
}

fn utf8(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| Stop::Crash("UnicodeDecodeError: git output is not UTF-8".into()))
}

/// `None` when the directory is not inside a git repository; git's own message reaches stderr.
fn git_root(dir: Option<&str>) -> Result<Option<String>> {
    let mut command = git();
    if let Some(dir) = dir {
        command.args(["-C", dir]);
    }
    let output =
        command.args(["rev-parse", "--show-toplevel"]).stderr(Stdio::inherit()).output().map_err(missing_git)?;
    if !output.status.success() {
        return Ok(None);
    }
    Ok(Some(strip(&utf8(output.stdout)?).to_owned()))
}

/// Names that git quotes (non-ASCII, by default) never match a file, so upstream does not scan them either.
fn tracked_files(root: &str, cwd: &str) -> Result<HashSet<String>> {
    let output = git().args(["-C", root, "ls-files"]).stderr(Stdio::null()).output().map_err(missing_git)?;
    if !output.status.success() {
        return Ok(HashSet::new());
    }
    let listing = utf8(output.stdout)?;
    let mut resolver = Resolver::default();
    let paths =
        splitlines(&listing).into_iter().filter_map(|f| relative_path(root, &join(root, f), cwd, &mut resolver));
    Ok(paths.filter(|p| !p.is_empty()).collect())
}

/// `git diff --name-only`; `None` when git reports an error.
pub fn changed_but_unstaged() -> Result<Option<HashSet<String>>> {
    let output = git().args(["diff", "--name-only"]).stderr(Stdio::inherit()).output().map_err(missing_git)?;
    if !output.status.success() {
        return Ok(None);
    }
    let listing = utf8(output.stdout)?;
    Ok(Some(splitlines(&listing).into_iter().map(str::to_owned).collect()))
}
