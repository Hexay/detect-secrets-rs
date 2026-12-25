//! `util.color`.

use std::io::IsTerminal;

pub const BOLD: &str = "[1m";
pub const RED: &str = "[91m";
pub const RED_BACKGROUND: &str = "[41m";
pub const LIGHT_GREEN: &str = "[92m";
pub const PURPLE: &str = "[95m";

fn is_supported() -> bool {
    let differs = |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.into()) != "0";
    (differs("CLICOLOR", "1") && std::io::stdout().is_terminal()) || differs("CLICOLOR_FORCE", "0")
}

pub fn colorize(text: &str, color: &str) -> String {
    if is_supported() { format!("\x1b{color}{text}\x1b[0m") } else { text.to_owned() }
}
