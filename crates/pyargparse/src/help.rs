//! `HelpFormatter`: usage and help text.

use crate::env::terminal_columns;
use crate::model::{Arg, Kind, Nargs, Parser};
use crate::textwrap;
use crate::theme::Theme;

const MAX_HELP_POSITION: i64 = 24;
const INDENT: i64 = 2;

struct Formatter {
    theme: Theme,
    width: i64,
    max_help_position: i64,
}

/// Printed width: characters outside colour codes.
fn visible(text: &str) -> i64 {
    let mut count = 0;
    let mut in_code = false;
    for c in text.chars() {
        match c {
            '\x1b' => in_code = true,
            'm' if in_code => in_code = false,
            _ if in_code => {}
            _ => count += 1,
        }
    }
    count
}

fn pad(n: i64) -> String {
    " ".repeat(n.max(0) as usize)
}

fn collapse(text: &str) -> String {
    let is_ws = |c: char| matches!(c, '\t'..='\r' | ' ');
    text.split(is_ws).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `format_help`'s final clean-up: at most one blank line in a row, one newline at the end.
fn finish(text: &str) -> String {
    let mut out = String::new();
    let mut newlines = 0;
    for c in text.chars() {
        newlines = if c == '\n' { newlines + 1 } else { 0 };
        if newlines <= 2 {
            out.push(c);
        }
    }
    format!("{}\n", out.trim_matches('\n'))
}

impl Formatter {
    fn new() -> Self {
        let width = terminal_columns() - 2;
        Formatter {
            theme: Theme::current(),
            width,
            max_help_position: MAX_HELP_POSITION.min((width - 20).max(INDENT * 2)),
        }
    }

    fn args_text(&self, arg: &Arg) -> String {
        let label = arg.label();
        match arg.nargs {
            Nargs::One => label,
            Nargs::Optional => format!("[{label}]"),
            Nargs::ZeroOrMore => format!("[{label} ...]"),
            Nargs::OneOrMore => format!("{label} [{label} ...]"),
            Nargs::Parser => format!("{label} ..."),
            Nargs::Exact(n) => vec![label; n].join(" "),
        }
    }

    /// Usage parts, and the index where positionals start.
    fn usage_parts(&self, parser: &Parser) -> (Vec<String>, usize) {
        let t = &self.theme;
        let mut parts = Vec::new();
        let mut done = vec![false; parser.args.len()];
        for (i, arg) in parser.args.iter().enumerate().filter(|(_, a)| a.is_option()) {
            if done[i] {
                continue;
            }
            let members = match parser.mutexes.iter().find(|m| m.contains(&i)) {
                Some(mutex) => mutex.clone(),
                None => vec![i],
            };
            let grouped = members.len() > 1;
            let start = parts.len();
            for &member in &members {
                done[member] = true;
                let arg = if grouped { &parser.args[member] } else { arg };
                let flag = arg.flags[0];
                let color = if flag.len() > 2 { t.summary_long } else { t.summary_short };
                let part = if arg.nargs == Nargs::Exact(0) {
                    format!("{color}{flag}{}", t.reset)
                } else {
                    format!("{color}{flag} {}{}{}", t.summary_label, self.args_text(arg), t.reset)
                };
                parts.push(if grouped { part + " |" } else { format!("[{part}]") });
            }
            if grouped {
                parts[start].insert(0, '[');
                let last = parts.last_mut().expect("a group has members");
                last.truncate(last.len() - 2);
                last.push(']');
            }
        }
        let split = parts.len();
        for arg in parser.args.iter().filter(|a| !a.is_option()) {
            parts.push(format!("{}{}{}", t.summary_action, self.args_text(arg), t.reset));
        }
        (parts, split)
    }

    fn usage(&self, parser: &Parser) -> String {
        const PREFIX: &str = "usage: ";
        let t = &self.theme;
        let prog = parser.prog.as_str();
        let (parts, split) = self.usage_parts(parser);
        let mut usage = parts.join(" ");
        if !prog.is_empty() {
            usage = format!("{prog} {usage}");
        }
        let prefix_len = PREFIX.len() as i64;
        if prefix_len + visible(&usage) > self.width {
            usage = self.wrapped_usage(prog, &parts, split, prefix_len);
        }
        let rest = usage.strip_prefix(prog).unwrap_or(&usage);
        format!("{}{PREFIX}{}{}{prog}{}{rest}\n\n", t.usage, t.reset, t.prog, t.reset)
    }

    fn wrapped_usage(&self, prog: &str, parts: &[String], split: usize, prefix_len: i64) -> String {
        let (options, positionals) = parts.split_at(split);
        let prog_len = visible(prog);
        let with_prog = |rest: &[String]| [&[prog.to_owned()], rest].concat();
        let lines = if (prefix_len + prog_len) as f64 <= 0.75 * self.width as f64 {
            let indent = prefix_len + prog_len + 1;
            if options.is_empty() {
                self.usage_lines(&with_prog(positionals), indent, Some(prefix_len))
            } else {
                let mut lines = self.usage_lines(&with_prog(options), indent, Some(prefix_len));
                lines.extend(self.usage_lines(positionals, indent, None));
                lines
            }
        } else {
            let mut lines = self.usage_lines(parts, prefix_len, None);
            if lines.len() > 1 {
                lines = self.usage_lines(options, prefix_len, None);
                lines.extend(self.usage_lines(positionals, prefix_len, None));
            }
            with_prog(&lines)
        };
        lines.join("\n")
    }

    fn usage_lines(&self, parts: &[String], indent: i64, prefix_len: Option<i64>) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line: Vec<&str> = Vec::new();
        let mut len = prefix_len.unwrap_or(indent) - 1;
        for part in parts {
            let part_len = visible(part);
            if len + 1 + part_len > self.width && !line.is_empty() {
                lines.push(pad(indent) + &line.join(" "));
                line.clear();
                len = indent - 1;
            }
            line.push(part);
            len += part_len + 1;
        }
        if !line.is_empty() {
            lines.push(pad(indent) + &line.join(" "));
        }
        if prefix_len.is_some() {
            lines[0].drain(..indent as usize);
        }
        lines
    }

    fn text(&self, text: &str, indent: i64) -> String {
        let width = (self.width - indent).max(11);
        let indent = pad(indent);
        textwrap::fill(&collapse(text), width, &indent, &indent) + "\n\n"
    }

    fn invocation(&self, arg: &Arg) -> String {
        let t = &self.theme;
        if !arg.is_option() {
            return format!("{}{}{}", t.action, arg.label(), t.reset);
        }
        let color = |f: &&str| format!("{}{f}{}", if f.len() > 2 { t.long } else { t.short }, t.reset);
        let flags = arg.flags.iter().map(color).collect::<Vec<_>>().join(", ");
        if arg.nargs == Nargs::Exact(0) {
            return flags;
        }
        format!("{flags} {}{}{}", t.label, self.args_text(arg), t.reset)
    }

    fn action(&self, arg: &Arg, indent: i64, longest: i64) -> String {
        let help_position = (longest + 2).min(self.max_help_position);
        let help_width = (self.width - help_position).max(11);
        let action_width = help_position - indent - 2;
        let header = self.invocation(arg);
        let len = visible(&header);
        let mut out = pad(indent) + &header;
        match arg.help {
            None => out.push('\n'),
            Some(help) => {
                let first_indent = if len <= action_width {
                    out += &pad(action_width - len + 2);
                    0
                } else {
                    out.push('\n');
                    help_position
                };
                for (i, line) in textwrap::wrap(&collapse(help), help_width, "", "").iter().enumerate() {
                    out += &pad(if i == 0 { first_indent } else { help_position });
                    out += line;
                    out.push('\n');
                }
            }
        }
        if let Kind::Subparsers(entries) = &arg.kind {
            for entry in entries {
                out += &self.action(&entry.pseudo, indent + INDENT, longest);
            }
        }
        out
    }

    fn longest_invocation(&self, parser: &Parser) -> i64 {
        let mut longest = 0;
        for arg in &parser.args {
            longest = longest.max(visible(&self.invocation(arg)) + INDENT);
            if let Kind::Subparsers(entries) = &arg.kind {
                for entry in entries {
                    longest = longest.max(visible(&self.invocation(&entry.pseudo)) + 2 * INDENT);
                }
            }
        }
        longest
    }
}

impl Parser {
    pub fn format_usage(&self) -> String {
        finish(&Formatter::new().usage(self))
    }

    pub fn format_help(&self) -> String {
        let f = Formatter::new();
        let longest = f.longest_invocation(self);
        let mut out = f.usage(self);
        out += &self.description.map(|d| f.text(d, 0)).unwrap_or_default();
        for group in &self.groups {
            let mut body = group.description.map(|d| f.text(d, INDENT)).unwrap_or_default();
            for &member in &group.members {
                body += &f.action(&self.args[member], INDENT, longest);
            }
            if !body.is_empty() {
                out += &format!("\n{}{}:{}\n{body}\n", f.theme.heading, group.title, f.theme.reset);
            }
        }
        finish(&out)
    }

    pub(crate) fn format_version(text: &str) -> String {
        finish(&Formatter::new().text(text, 0))
    }
}
