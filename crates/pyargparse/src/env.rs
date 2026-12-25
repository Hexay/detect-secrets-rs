//! Terminal width and colour detection, as `shutil.get_terminal_size` and `_colorize.can_colorize`.

use crate::num::parse_int;
use std::io::IsTerminal;

const FALLBACK_COLUMNS: i64 = 80;

fn var(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
}

pub fn terminal_columns() -> i64 {
    match var("COLUMNS").and_then(|v| parse_int(&v)) {
        Some(columns) if columns > 0 => columns,
        _ => stdout_columns().filter(|&c| c > 0).unwrap_or(FALLBACK_COLUMNS),
    }
}

fn stdout_columns() -> Option<i64> {
    terminal_size::terminal_size_of(std::io::stdout()).map(|(width, _)| i64::from(width.0))
}

/// Looks at stdout even for text that goes to stderr, because argparse does.
pub fn can_colorize() -> bool {
    match var("PYTHON_COLORS").as_deref() {
        Some("0") => return false,
        Some("1") => return true,
        _ => {}
    }
    let is_set = |name| var(name).is_some_and(|v| !v.is_empty());
    if is_set("NO_COLOR") {
        return false;
    }
    if is_set("FORCE_COLOR") {
        return true;
    }
    if cfg!(windows) && var("WT_SESSION").is_none() {
        // Older consoles would show the escape codes.
        return false;
    }
    var("TERM").as_deref() != Some("dumb") && std::io::stdout().is_terminal()
}
