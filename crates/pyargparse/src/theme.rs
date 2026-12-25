//! `_colorize.Argparse` colours.

use crate::env::can_colorize;

#[derive(Default)]
pub struct Theme {
    pub usage: &'static str,
    pub prog: &'static str,
    pub heading: &'static str,
    pub summary_long: &'static str,
    pub summary_short: &'static str,
    pub summary_label: &'static str,
    pub summary_action: &'static str,
    pub long: &'static str,
    pub short: &'static str,
    pub label: &'static str,
    pub action: &'static str,
    pub reset: &'static str,
}

const COLORS: Theme = Theme {
    usage: "\x1b[1;34m",
    prog: "\x1b[1;35m",
    heading: "\x1b[1;34m",
    summary_long: "\x1b[36m",
    summary_short: "\x1b[32m",
    summary_label: "\x1b[33m",
    summary_action: "\x1b[32m",
    long: "\x1b[1;36m",
    short: "\x1b[1;32m",
    label: "\x1b[1;33m",
    action: "\x1b[1;32m",
    reset: "\x1b[0m",
};

impl Theme {
    pub fn current() -> Self {
        if can_colorize() { COLORS } else { Theme::default() }
    }
}
