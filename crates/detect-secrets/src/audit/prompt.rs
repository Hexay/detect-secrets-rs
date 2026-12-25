//! `audit.io`: the interactive screen.

use std::io::{BufRead, IsTerminal, Write};

use pycompat::output::native_newlines;

use crate::color::{BOLD, LIGHT_GREEN, PURPLE, RED_BACKGROUND, colorize};
use crate::crash::{Result, crash};
use crate::secret::Secret;
use crate::snippet::Snippet;

const RULE: &str = "----------";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Yes,
    No,
    Skip,
    Back,
    Quit,
}

pub struct Entry<'a> {
    pub index: usize,
    pub total: usize,
    pub secret: &'a Secret,
    pub header: Option<String>,
}

/// Standard output with Python's buffering: `clear` writes directly, so on a pipe it overtakes pending text.
pub struct Screen {
    pending: String,
    is_terminal: bool,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.flush();
    }
}

impl Screen {
    pub fn new() -> Self {
        Screen { pending: String::new(), is_terminal: std::io::stdout().is_terminal() }
    }

    pub fn print(&mut self, text: &str) {
        self.pending.push_str(text);
        self.pending.push('\n');
        if self.is_terminal {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let mut stdout = std::io::stdout();
        let _ = stdout.write_all(native_newlines(&self.pending).as_bytes()).and_then(|()| stdout.flush());
        self.pending.clear();
    }

    pub fn clear(&self) {
        let (shell, args) = if cfg!(windows) { ("cmd", ["/c", "cls"]) } else { ("/bin/sh", ["-c", "clear"]) };
        let _ = std::process::Command::new(shell).args(args).status();
    }

    /// Shows the secret in its file. Returns the line to report if the value is not on the raw line.
    pub fn show(&mut self, entry: &Entry, raw_lines: &[String], value: &str) -> Result<Option<i64>> {
        self.print_header(entry);
        let snippet = Snippet::around(raw_lines, entry.secret.line_number as usize);
        let numbered = |(i, line): (usize, &str)| {
            format!("{}:{line}", colorize(&(snippet.start_line + i + 1).to_string(), LIGHT_GREEN))
        };
        let mut lines: Vec<String> = snippet.iter().enumerate().map(numbered).collect();
        let Some(target) = lines.get_mut(snippet.target_index) else {
            return crash("IndexError: list index out of range");
        };
        *target = if value.is_empty() {
            colorize(target, BOLD)
        } else {
            match highlight(target, value) {
                Some(line) => line,
                None => return Ok(Some(snippet.target_index as i64)),
            }
        };
        self.print(&lines.join("\n"));
        self.print(RULE);
        Ok(None)
    }

    pub fn show_not_found(&mut self, entry: &Entry, line_number: i64) {
        self.print_header(entry);
        self.print(&format!(
            "ERROR: Secret not found on line {line_number}!\nTry recreating your baseline to fix this issue."
        ));
        self.print(RULE);
    }

    fn print_header(&mut self, entry: &Entry) {
        let purple = |text: &str| colorize(text, PURPLE);
        self.print(&format!(
            "{} {} {} {}",
            colorize("Secret:     ", BOLD),
            purple(&entry.index.to_string()),
            colorize("of", BOLD),
            purple(&entry.total.to_string())
        ));
        self.print(&format!("{} {}", colorize("Filename:   ", BOLD), purple(&entry.secret.filename)));
        self.print(&format!("{} {}", colorize("Secret Type:", BOLD), purple(&entry.secret.kind)));
        self.print(RULE);
        if let Some(header) = &entry.header {
            self.print(header);
        }
    }

    /// `get_user_decision`.
    pub fn ask(&mut self, can_label: bool, can_step_back: bool) -> Result<Choice> {
        let mut options = Vec::new();
        if can_label {
            options.extend([("yes", Choice::Yes), ("no", Choice::No)]);
        }
        options.push(("skip", Choice::Skip));
        if can_step_back {
            options.push(("back", Choice::Back));
        }
        options.push(("quit", Choice::Quit));
        let question =
            if can_label { "Should this string be committed to the repository?" } else { "What would you like to do?" };
        let labels: Vec<String> = options.iter().map(|(name, _)| format!("({}){}", &name[..1], &name[1..])).collect();
        let prompt = format!("{question} {}: ", labels.join(", "));

        loop {
            self.pending.push_str(&prompt);
            self.flush();
            let mut input = String::new();
            match std::io::stdin().lock().read_line(&mut input) {
                Ok(0) => return crash("EOFError: EOF when reading a line"),
                Ok(_) => {}
                Err(_) => return crash("UnicodeDecodeError: input is not UTF-8"),
            }
            let Some(first) = input.trim_end_matches(['\r', '\n']).chars().next() else { continue };
            let key = first.to_uppercase().to_string().to_lowercase();
            if let Some((_, choice)) = options.iter().find(|(name, _)| name[..1] == key) {
                return Ok(*choice);
            }
            self.print("Invalid input.");
        }
    }
}

/// Highlights the first case-insensitive occurrence. Upstream finds it in the lowercased line but slices the
/// original, so positions are counted in characters.
fn highlight(line: &str, value: &str) -> Option<String> {
    let lower = line.to_lowercase();
    let start = lower[..lower.find(&value.to_lowercase())?].chars().count();
    let part = |skip: usize, take: usize| line.chars().skip(skip).take(take).collect::<String>();
    let length = value.chars().count();
    let highlighted = colorize(&part(start, length), RED_BACKGROUND);
    Some(format!("{}{highlighted}{}", part(0, start), part(start + length, usize::MAX)))
}
