//! Rust side of tools/pyre_fuzz.py. Commands on stdin, one per line, with `\\`, `\n` and `\r` escaped:
//! `C` clears the corpus, `L<text>` adds a line, `P<flags> <pattern>` compiles,
//! `I` runs finditer and `R` runs every method over the corpus.
//! `P` answers `ok <groups>` or `err <message>`; `I` and `R` answer `<index> <result>` for lines
//! with a match, then `.`.

use pyre::{Captures, Regex};
use std::io::{BufRead, BufWriter, Write};

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                _ => '\\',
            },
            c => c,
        });
    }
    out
}

fn show(caps: &Captures) -> String {
    let spans = caps.0.iter().map(|s| s.map_or("-".into(), |(a, b)| format!("{a}:{b}")));
    spans.collect::<Vec<_>>().join(",")
}

fn check_hints(re: &Regex, line: &str, caps: &Captures) {
    let (s, e) = caps.0[0].expect("group 0 is always set");
    if let Some(first) = re.first_bytes() {
        assert!(first[usize::from(line.as_bytes()[s])], "first_bytes of {:?} on {line:?}", re.pattern());
    }
    if let Some(literals) = re.required_literals() {
        // Lookarounds are not mined for literals, so they lie inside the match itself.
        assert!(literals.iter().any(|l| line[s..e].contains(l)), "literals of {:?} on {line:?}", re.pattern());
    }
}

fn evaluate(re: &Regex, line: &str, all: bool) -> Option<String> {
    let found = re.find_iter(line);
    found.iter().for_each(|caps| check_hints(re, line, caps));
    let iter = found.iter().map(show).collect::<Vec<_>>().join(";");
    if !all {
        return (!found.is_empty()).then_some(iter);
    }
    let search = re.search(line);
    assert_eq!(re.is_match(line), search.is_some());
    let half = line.char_indices().nth(line.chars().count() / 2).map_or(line.len(), |(i, _)| i);
    let start = re.match_start(line);
    let search = search.as_ref().map(show).unwrap_or_default();
    let start = start.as_ref().map(show).unwrap_or_default();
    let out = format!("{search}|{start}|{iter}|{}", u8::from(re.is_match_to(line, half)));
    (out != "|||0").then_some(out)
}

fn main() -> std::io::Result<()> {
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut corpus: Vec<String> = Vec::new();
    let mut current = None;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let (op, arg) = line.split_at(1);
        match op {
            "C" => corpus.clear(),
            "L" => corpus.push(unescape(arg)),
            "P" => {
                let (flags, pattern) = arg.split_once(' ').expect("flags and pattern");
                match Regex::new(&unescape(pattern), flags.parse().expect("numeric flags")) {
                    Ok(re) => {
                        writeln!(out, "ok {}", re.groups())?;
                        current = Some(re);
                    }
                    Err(e) => {
                        writeln!(out, "err {}", e.to_string().replace('\\', "\\\\").replace('\n', "\\n"))?;
                        current = None;
                    }
                }
            }
            "I" | "R" => {
                if let Some(re) = &current {
                    for (i, text) in corpus.iter().enumerate() {
                        if let Some(result) = evaluate(re, text, op == "R") {
                            writeln!(out, "{i} {result}")?;
                        }
                    }
                }
                writeln!(out, ".")?;
            }
            _ => panic!("unknown command {op:?}"),
        }
    }
    out.flush()
}
