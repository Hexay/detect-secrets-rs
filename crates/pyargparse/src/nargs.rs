//! Matching of argument counts against the `A`/`O`/`-` pattern string argparse builds.

use crate::model::{Arg, Nargs};

/// `_match_argument` for an option: how many strings it takes, or the error text.
pub fn match_option(arg: &Arg, pattern: &[u8]) -> Result<usize, String> {
    let run = pattern.iter().take_while(|&&c| c == b'A').count();
    let expected = |what: &str| Err(format!("expected {what}"));
    match arg.nargs {
        Nargs::One if run == 0 => expected("one argument"),
        Nargs::One => Ok(1),
        Nargs::Optional => Ok(run.min(1)),
        Nargs::ZeroOrMore => Ok(run),
        Nargs::OneOrMore if run == 0 => expected("at least one argument"),
        Nargs::OneOrMore => Ok(run),
        Nargs::Parser => unreachable!("subparsers are positional"),
        // An exact count also swallows strings that look like options.
        Nargs::Exact(n) if pattern.len() >= n && !pattern[..n].contains(&b'-') => Ok(n),
        Nargs::Exact(1) => expected("1 argument"),
        Nargs::Exact(n) => expected(&format!("{n} arguments")),
    }
}

/// `_match_arguments_partial`: string counts for the longest prefix of positionals that fits.
pub fn match_positionals(args: &[&Arg], pattern: &[u8]) -> Vec<usize> {
    for take in (1..=args.len()).rev() {
        let mut counts = Vec::new();
        if match_all(&args[..take], pattern, &mut counts) {
            let end: usize = counts.iter().sum();
            if pattern.get(end) == Some(&b'O') {
                while counts.pop_if(|n| *n == 0).is_some() {}
            }
            return counts;
        }
    }
    Vec::new()
}

fn match_all(args: &[&Arg], pattern: &[u8], counts: &mut Vec<usize>) -> bool {
    let Some((first, rest)) = args.split_first() else {
        return true;
    };
    for len in candidates(first.nargs, pattern) {
        counts.push(len);
        if match_all(rest, &pattern[len..], counts) {
            return true;
        }
        counts.pop();
    }
    false
}

/// Lengths the positional's regex can match, in the order greedy backtracking tries them.
fn candidates(nargs: Nargs, pattern: &[u8]) -> Vec<usize> {
    let run = |from: usize, set: &[u8]| pattern[from..].iter().take_while(|c| set.contains(c)).count();
    let dashes = run(0, b"-");
    let has_arg = pattern.get(dashes) == Some(&b'A');
    let after_args = |mut end: usize, n: usize| {
        for _ in 0..n {
            end += run(end, b"-");
            if pattern.get(end) != Some(&b'A') {
                return None;
            }
            end += 1;
        }
        Some(end)
    };
    let (min, max) = match nargs {
        Nargs::One | Nargs::Exact(_) => {
            let n = if let Nargs::Exact(n) = nargs { n } else { 1 };
            let Some(end) = after_args(0, n) else {
                return Vec::new();
            };
            (end, end + run(end, b"-"))
        }
        Nargs::Optional if has_arg => {
            let end = dashes + 1;
            return (end..=end + run(end, b"-")).rev().chain((0..=dashes).rev()).collect();
        }
        Nargs::Optional => (0, dashes),
        Nargs::ZeroOrMore => (0, run(0, b"A-")),
        Nargs::OneOrMore if has_arg => (dashes + 1, run(0, b"A-")),
        Nargs::Parser if has_arg => (dashes + 1, pattern.len()),
        Nargs::OneOrMore | Nargs::Parser => return Vec::new(),
    };
    (min..=max).rev().collect()
}
