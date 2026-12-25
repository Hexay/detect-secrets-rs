//! `int` and `float` construction. Integers are unbounded, as in Python.

use crate::{Failure, Result, crash};
use pycompat::text::{repr, strip};
use std::cmp::Ordering;

/// `sys.get_int_max_str_digits()`
const MAX_INT_DIGITS: usize = 4300;
const MAX_BASE60_PLACES: usize = 1000;

/// Zeros of the non-ASCII decimal digit runs in Unicode 16.
const DIGIT_ZEROS: [u32; 75] = [
    0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66, 0xde6, 0xe50, 0xed0, 0xf20,
    0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0,
    0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10, 0x104a0, 0x10d30, 0x10d40, 0x11066, 0x110f0, 0x11136, 0x111d0,
    0x112f0, 0x11450, 0x114d0, 0x11650, 0x116c0, 0x116d0, 0x116da, 0x11730, 0x118e0, 0x11950, 0x11bf0, 0x11c50,
    0x11d50, 0x11da0, 0x11f50, 0x16130, 0x16a60, 0x16ac0, 0x16b50, 0x16d70, 0x1ccf0, 0x1d7ce, 0x1d7d8, 0x1d7e2,
    0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e5f1, 0x1e950, 0x1fbf0,
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Int {
    pub negative: bool,
    /// Little-endian limbs without leading zeros; empty is zero.
    limbs: Vec<u32>,
}

fn compare(a: &[u32], b: &[u32]) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

fn subtract(a: &mut Vec<u32>, b: &[u32]) {
    let mut borrow = 0;
    for (i, limb) in a.iter_mut().enumerate() {
        let diff = i64::from(*limb) - i64::from(b.get(i).copied().unwrap_or(0)) - borrow;
        borrow = i64::from(diff < 0);
        *limb = diff as u32;
    }
    while a.last() == Some(&0) {
        a.pop();
    }
}

impl Int {
    fn scale(&mut self, factor: u32, add: u32) {
        let mut carry = u64::from(add);
        for limb in &mut self.limbs {
            carry += u64::from(*limb) * u64::from(factor);
            *limb = carry as u32;
            carry >>= 32;
        }
        if carry > 0 {
            self.limbs.push(carry as u32);
        }
    }

    fn plus(mut self, mut other: Int) -> Int {
        if self.negative == other.negative {
            let mut carry = 0;
            self.limbs.resize(self.limbs.len().max(other.limbs.len()), 0);
            for (i, limb) in self.limbs.iter_mut().enumerate() {
                carry += u64::from(*limb) + u64::from(other.limbs.get(i).copied().unwrap_or(0));
                *limb = carry as u32;
                carry >>= 32;
            }
            if carry > 0 {
                self.limbs.push(carry as u32);
            }
            return self;
        }
        match compare(&self.limbs, &other.limbs) {
            Ordering::Equal => Int::default(),
            Ordering::Greater => {
                subtract(&mut self.limbs, &other.limbs);
                self
            }
            Ordering::Less => {
                subtract(&mut other.limbs, &self.limbs);
                other
            }
        }
    }

    fn signed(mut self, flip: bool) -> Int {
        self.negative ^= flip && !self.limbs.is_empty();
        self
    }

    /// The exact value of an integral float.
    pub fn from_f64(x: f64) -> Int {
        let bits = x.abs().to_bits();
        let exponent = (bits >> 52) as i32 - 1075;
        let mantissa = (bits & ((1 << 52) - 1)) | 1 << 52;
        if x == 0.0 {
            return Int::default();
        }
        let mut int = Int { negative: x < 0.0, limbs: Vec::new() };
        let mantissa = if exponent < 0 { mantissa >> -exponent } else { mantissa };
        int.limbs = vec![mantissa as u32, (mantissa >> 32) as u32];
        while int.limbs.last() == Some(&0) {
            int.limbs.pop();
        }
        for _ in 0..exponent {
            int.scale(2, 0);
        }
        int
    }

    pub fn to_i64(&self) -> Option<i64> {
        if self.limbs.len() > 2 {
            return None;
        }
        let magnitude = self.limbs.iter().rev().fold(0i128, |n, &limb| n << 32 | i128::from(limb));
        (if self.negative { -magnitude } else { magnitude }).try_into().ok()
    }

    /// `str(int)`
    pub fn decimal(&self) -> Result<String> {
        // Below 4300 digits when shorter than this, so the quadratic loop stays small.
        let too_long = || {
            crash(
                "ValueError",
                "Exceeds the limit (4300 digits) for integer string conversion; use sys.set_int_max_str_digits() to increase the limit",
            )
        };
        if self.limbs.len() > MAX_INT_DIGITS / 9 {
            return too_long();
        }
        let mut limbs = self.limbs.clone();
        let mut chunks = Vec::new();
        while !limbs.is_empty() {
            let mut rest = 0u64;
            for limb in limbs.iter_mut().rev() {
                rest = rest << 32 | u64::from(*limb);
                *limb = (rest / 1_000_000_000) as u32;
                rest %= 1_000_000_000;
            }
            chunks.push(rest);
            while limbs.last() == Some(&0) {
                limbs.pop();
            }
        }
        let mut out = chunks.pop().unwrap_or(0).to_string();
        out.extend(chunks.iter().rev().map(|chunk| format!("{chunk:09}")));
        if out.len() > MAX_INT_DIGITS {
            return too_long();
        }
        Ok(if self.negative { format!("-{out}") } else { out })
    }
}

/// What `int()` and `float()` see: decimal digits of any script as ASCII, surrounding whitespace removed.
fn to_ascii(text: &str) -> String {
    let ascii = |c: char| {
        let zero = DIGIT_ZEROS.iter().find(|&&zero| (zero..zero + 10).contains(&u32::from(c)));
        zero.map_or(c, |zero| (b'0' + (u32::from(c) - zero) as u8) as char)
    };
    strip(text).chars().map(ascii).collect()
}

/// `int(text, base)` for text without underscores.
fn int(text: &str, base: u32) -> Result<Int> {
    let normal = to_ascii(text);
    let negative = normal.starts_with('-');
    let mut digits = normal.strip_prefix(['-', '+']).unwrap_or(&normal).as_bytes();
    let marker = match base {
        2 => b'b',
        8 => b'o',
        16 => b'x',
        _ => b'0',
    };
    if let [b'0', m, rest @ ..] = digits
        && m.to_ascii_lowercase() == marker
        && marker != b'0'
    {
        digits = rest;
    }
    let valid = digits.iter().take_while(|&&b| (b as char).is_digit(base)).count();
    if valid == 0 || valid < digits.len() {
        let shown: String = repr(text).chars().take(200).collect();
        return crash("ValueError", format!("invalid literal for int() with base {base}: {shown}"));
    }
    if base == 10 {
        check_digit_count(valid)?;
    }
    let significant = &digits[digits.iter().take_while(|&&b| b == b'0').count()..];
    let value = |b: u8| (b as char).to_digit(base).expect("checked above");
    let mut out = Int::default();
    if base == 10 {
        for chunk in significant.chunks(9) {
            out.scale(10u32.pow(chunk.len() as u32), chunk.iter().fold(0, |n, &b| n * 10 + value(b)));
        }
    } else {
        // Bit by bit in place, because these bases have no length limit.
        let width = base.ilog2();
        out.limbs = vec![0; (significant.len() * width as usize).div_ceil(32)];
        for (i, &b) in significant.iter().rev().enumerate() {
            let at = i * width as usize;
            let bits = u64::from(value(b)) << (at % 32);
            out.limbs[at / 32] |= bits as u32;
            if bits >> 32 > 0 {
                out.limbs[at / 32 + 1] |= (bits >> 32) as u32;
            }
        }
        while out.limbs.last() == Some(&0) {
            out.limbs.pop();
        }
    }
    Ok(out.signed(negative))
}

/// `sys.set_int_max_str_digits` guard on parsing.
pub fn check_digit_count(digits: usize) -> Result<()> {
    if digits <= MAX_INT_DIGITS {
        return Ok(());
    }
    crash(
        "ValueError",
        format!(
            "Exceeds the limit (4300 digits) for integer string conversion: value has {digits} digits; use sys.set_int_max_str_digits() to increase the limit"
        ),
    )
}

/// Splits the sign off the way both constructors do.
fn split_sign(text: &str) -> Result<(bool, &str)> {
    match text.as_bytes().first() {
        None => crash("IndexError", "string index out of range"),
        Some(sign @ (b'-' | b'+')) => Ok((*sign == b'-', &text[1..])),
        Some(_) => Ok((false, text)),
    }
}

/// `construct_yaml_int`
pub fn construct_int(text: &str) -> Result<Int> {
    let text = text.replace('_', "");
    let (negative, body) = split_sign(&text)?;
    let value = if let Some(digits) = body.strip_prefix("0b") {
        int(digits, 2)?
    } else if let Some(digits) = body.strip_prefix("0x") {
        int(digits, 16)?
    } else if body.is_empty() {
        return crash("IndexError", "string index out of range");
    } else if body == "0" {
        Int::default()
    } else if body.starts_with('0') {
        int(body, 8)?
    } else if body.contains(':') {
        if body.matches(':').count() >= MAX_BASE60_PLACES {
            return Err(Failure::Parsing);
        }
        let mut sum = Int::default();
        for part in body.split(':') {
            sum.scale(60, 0);
            sum = sum.plus(int(part, 10)?);
        }
        sum
    } else {
        int(body, 10)?
    };
    Ok(value.signed(negative))
}

fn float(text: &str) -> Result<f64> {
    to_ascii(text)
        .parse()
        .or_else(|_| crash("ValueError", format!("could not convert string to float: {}", repr(text))))
}

/// `construct_yaml_float`; also whether the result is PyYAML's one shared NaN object.
pub fn construct_float(text: &str) -> Result<(f64, bool)> {
    let text = text.replace('_', "").to_lowercase();
    let (negative, body) = split_sign(&text)?;
    let value = match body {
        ".inf" => f64::INFINITY,
        ".nan" => return Ok((f64::NAN, true)),
        _ if body.contains(':') => {
            let digits = body.split(':').map(float).collect::<Result<Vec<_>>>()?;
            let mut base = Int { negative: false, limbs: vec![1] };
            let mut sum = 0.0;
            for digit in digits.iter().rev() {
                let factor: f64 = base.decimal()?.parse().expect("decimal digits parse");
                if factor.is_infinite() {
                    return crash("OverflowError", "int too large to convert to float");
                }
                sum += digit * factor;
                base.scale(60, 0);
            }
            sum
        }
        _ => float(body)?,
    };
    Ok((if negative { -value } else { value }, false))
}
