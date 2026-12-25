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
    // SAFETY: TIOCGWINSZ writes one `winsize` through a valid pointer.
    unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        (libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size) == 0).then(|| i64::from(size.ws_col))
    }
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
    var("TERM").as_deref() != Some("dumb") && std::io::stdout().is_terminal()
}
