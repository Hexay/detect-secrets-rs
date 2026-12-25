//! Batch driver for `tools/pyini_diff.py`: reads `[flag u8][len u32le][text]` frames, writes `[len u32le][payload]`.

use std::io::{self, BufReader, BufWriter, Read, Write};

use pyini::{Failure, transform};

fn main() -> io::Result<()> {
    let mut input = BufReader::new(io::stdin().lock());
    let mut output = BufWriter::new(io::stdout().lock());
    let mut head = [0; 5];
    while input.read_exact(&mut head).is_ok() {
        let mut text = vec![0; u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize];
        input.read_exact(&mut text)?;
        let text = String::from_utf8(text).expect("frames are UTF-8");
        let mut payload = Vec::new();
        match transform(&text, head[0] == 1) {
            Ok(lines) => {
                payload.push(b'L');
                for line in lines {
                    payload.extend((line.len() as u32).to_le_bytes());
                    payload.extend(line.as_bytes());
                }
            }
            Err(Failure::Parsing) => payload.push(b'P'),
            Err(Failure::Crash(what)) => {
                payload.push(b'C');
                payload.extend(what.as_bytes());
            }
        }
        output.write_all(&(payload.len() as u32).to_le_bytes())?;
        output.write_all(&payload)?;
    }
    output.flush()
}
