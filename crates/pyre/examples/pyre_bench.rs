//! Rust side of tools/pyre_bench.py: `pyre_bench LINES < patterns`, where each pattern line is
//! `<flags> <pattern>` with `\\` and `\n` escaped. Prints nanoseconds per line and the match count.

use pyre::Regex;
use std::time::Instant;

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).expect("path of a text file");
    let text = std::fs::read_to_string(path)?;
    let lines: Vec<&str> = text.split('\n').collect();
    for row in std::io::stdin().lines() {
        let row = row?;
        let (flags, pattern) = row.split_once(' ').expect("flags and pattern");
        let pattern = pattern.replace("\\\\", "\0").replace("\\n", "\n").replace('\0', "\\");
        let re = Regex::new(&pattern, flags.parse().expect("numeric flags")).expect("valid pattern");
        let mut best = f64::MAX;
        let mut found = 0;
        for _ in 0..3 {
            let start = Instant::now();
            found = lines.iter().map(|line| re.find_iter(line).len()).sum();
            best = best.min(start.elapsed().as_nanos() as f64 / lines.len() as f64);
        }
        println!("{best:.1} {found}");
    }
    Ok(())
}
