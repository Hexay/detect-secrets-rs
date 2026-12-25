//! Batch driver for tools/pyyaml_diff.py: length-prefixed documents on stdin, one length-prefixed result each.
//! A result is `P`, `C` + message, or `L` + length-prefixed lines. With an argument, times that file instead.

use pyyaml::{Failure, transform};
use std::io::{Read, Write};
use std::time::Instant;

fn push(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_le_bytes());
    out.extend(bytes);
}

fn encode(result: Result<Vec<String>, Failure>) -> Vec<u8> {
    match result {
        Err(Failure::Parsing) => b"P".to_vec(),
        Err(Failure::Crash(message)) => [b"C", message.as_bytes()].concat(),
        Ok(lines) => {
            let mut out = b"L".to_vec();
            lines.iter().for_each(|line| push(&mut out, line.as_bytes()));
            out
        }
    }
}

fn time(path: &str) {
    let text = std::fs::read_to_string(path).expect("readable UTF-8 file");
    let runs = 5;
    let start = Instant::now();
    let count = (0..runs).map(|_| transform(&text).map_or(0, |lines| lines.len())).max();
    let seconds = start.elapsed().as_secs_f64() / f64::from(runs);
    let peak = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = peak.lines().find(|l| l.starts_with("VmHWM")).unwrap_or_default();
    let speed = text.len() as f64 / 1e6 / seconds;
    println!("{} bytes, {count:?} lines, {:.3} ms, {speed:.0} MB/s, {peak}", text.len(), seconds * 1e3);
}

fn main() {
    if let Some(path) = std::env::args().nth(1) {
        return time(&path);
    }
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).expect("stdin");
    let mut out = Vec::new();
    let mut rest = input.as_slice();
    while let Some((len, tail)) = rest.split_first_chunk::<4>() {
        let (text, tail) = tail.split_at(u32::from_le_bytes(*len) as usize);
        push(&mut out, &encode(transform(std::str::from_utf8(text).expect("UTF-8"))));
        rest = tail;
    }
    std::io::stdout().write_all(&out).expect("stdout");
}
