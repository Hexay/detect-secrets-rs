//! `plugins.high_entropy_strings`.

use std::sync::LazyLock;

use memchr::memchr2;
use pycompat::json::Value;

use crate::crash::{Result, Stop, crash};

/// Summation order is part of the result: floating point addition is not associative.
const BASE64: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/\\-_=";
const HEX: &[u8] = b"0123456789abcdefABCDEF";
/// `int()` raises `ValueError` beyond this many digits.
const MAX_INT_DIGITS: usize = 4300;

static LN_2: LazyLock<f64> = LazyLock::new(|| std::hint::black_box(2.0f64).ln());

pub struct Entropy {
    is_hex: bool,
    charset: &'static [u8],
    members: [bool; 256],
    limit: f64,
    /// Shorter strings cannot exceed the limit: entropy is at most `log2(length)`.
    min_len: usize,
}

impl Entropy {
    pub fn new(is_hex: bool, limit: &Value) -> Result<Self> {
        let limit = limit.as_f64().ok_or_else(|| Stop::Crash("TypeError: limit is not a number".into()))?;
        if !(0.0..=8.0).contains(&limit) && !limit.is_nan() {
            return crash("ValueError: The limit set for HighEntropyStrings must be between 0.0 and 8.0");
        }
        let charset = if is_hex { HEX } else { BASE64 };
        let mut members = [false; 256];
        charset.iter().for_each(|&b| members[usize::from(b)] = true);
        // The margin outweighs any rounding in the sum.
        let min_len = (1..=256).find(|&len| log2(len as f64) + 1e-6 > limit).unwrap_or(256);
        Ok(Entropy { is_hex, charset, members, limit, min_len })
    }

    /// With `eager`, a line without any quoted candidate yields its unquoted runs regardless of entropy.
    pub fn analyze<'l>(&self, line: &'l str, eager: bool, out: &mut Vec<&'l str>) {
        self.quoted(line, if eager { 1 } else { self.min_len }, out);
        if out.is_empty() && eager {
            self.unquoted(line, out);
        } else {
            out.retain(|s| self.shannon(s) > self.limit);
        }
    }

    /// `(['"])([charset]+)(\1)` with `findall`'s left-to-right, non-overlapping scan, dropping values
    /// shorter than `min_len`.
    fn quoted<'l>(&self, line: &'l str, min_len: usize, out: &mut Vec<&'l str>) {
        let bytes = line.as_bytes();
        let mut pos = 0;
        while let Some(offset) = memchr2(b'"', b'\'', &bytes[pos..]) {
            let open = pos + offset;
            let end = self.run_end(bytes, open + 1);
            // Quotes are outside both charsets, so the run cannot backtrack onto the closing quote.
            if end > open + 1 && bytes.get(end) == Some(&bytes[open]) {
                if end - open > min_len {
                    out.push(&line[open + 1..end]);
                }
                pos = end + 1;
            } else {
                pos = end.max(open + 1);
            }
        }
    }

    fn unquoted<'l>(&self, line: &'l str, out: &mut Vec<&'l str>) {
        let bytes = line.as_bytes();
        let mut pos = 0;
        while let Some(offset) = bytes[pos..].iter().position(|&b| self.members[usize::from(b)]) {
            let start = pos + offset;
            pos = self.run_end(bytes, start);
            out.push(&line[start..pos]);
        }
    }

    fn run_end(&self, bytes: &[u8], start: usize) -> usize {
        start + bytes[start..].iter().take_while(|&&b| self.members[usize::from(b)]).count()
    }

    /// `calculate_shannon_entropy`, including the all-digits discount of the hex detector.
    fn shannon(&self, data: &str) -> f64 {
        let len = data.len() as f64;
        let mut counts = [0u32; 256];
        data.bytes().for_each(|b| counts[usize::from(b)] += 1);

        let mut entropy = 0.0;
        for &c in self.charset {
            let count = counts[usize::from(c)];
            if count > 0 {
                let p = f64::from(count) / len;
                entropy += -p * log2(p);
            }
        }
        let is_number = || data.len() <= MAX_INT_DIGITS && data.bytes().all(|b| b.is_ascii_digit());
        if self.is_hex && data.len() > 1 && is_number() {
            entropy -= 1.2 / log2(len);
        }
        entropy
    }

    /// `format_scan_result` for a secret whose value is known.
    pub fn verdict(&self, secret: &str) -> String {
        let entropy = pycompat::float::round(self.shannon(secret), 3);
        let label = if entropy < self.limit { "False" } else { "True " };
        format!("{label} ({})", pycompat::float::repr(entropy))
    }
}

/// `math.log(x, 2)` divides two natural logarithms, which differs from `log2` in the last bit.
fn log2(x: f64) -> f64 {
    x.ln() / *LN_2
}
