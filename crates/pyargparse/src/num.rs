//! `int(str)` and `float(str)`.

use pycompat::text::strip;

const DECIMAL_ZEROS: &[u32] = &include!("decimal_zeros.in");
/// `sys.get_int_max_str_digits()`.
const MAX_INT_DIGITS: usize = 4300;

pub fn decimal_digit(c: char) -> Option<char> {
    if c.is_ascii() {
        return c.is_ascii_digit().then_some(c);
    }
    let code = c as u32;
    let zero = DECIMAL_ZEROS[..DECIMAL_ZEROS.partition_point(|&z| z <= code)].last()?;
    char::from_digit(code.checked_sub(*zero).filter(|&d| d < 10)?, 10)
}

/// Strips whitespace, maps Unicode digits to ASCII and drops underscores that sit between digits.
fn normalize(text: &str) -> Option<String> {
    let chars: Vec<char> = strip(text).chars().map(|c| decimal_digit(c).unwrap_or(c)).collect();
    let is_digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let mut out = String::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        if c != '_' {
            out.push(c);
        } else if i == 0 || !is_digit(i - 1) || !is_digit(i + 1) {
            return None;
        }
    }
    Some(out)
}

/// `None` is `ValueError`. Values outside `i64` saturate.
pub fn parse_int(text: &str) -> Option<i64> {
    let text = normalize(text)?;
    let digits = text.strip_prefix(['+', '-']).unwrap_or(&text);
    if digits.is_empty() || digits.len() > MAX_INT_DIGITS || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(text.parse().unwrap_or(if text.starts_with('-') { i64::MIN } else { i64::MAX }))
}

/// `None` is `ValueError`.
pub fn parse_float(text: &str) -> Option<f64> {
    normalize(text)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_follow_python() {
        assert_eq!(parse_int(" +1_000\n"), Some(1000));
        assert_eq!(parse_int("\u{664}\u{662}"), Some(42));
        for bad in ["", "_1", "1_", "1__0", "1.0", "+ 1", "0x1"] {
            assert_eq!(parse_int(bad), None, "{bad}");
        }
        for (text, want) in [("1_0.5", 10.5), (".5", 0.5), ("5.", 5.0), (" 1E1 ", 10.0), ("-Infinity", f64::NEG_INFINITY)] {
            assert_eq!(parse_float(text), Some(want), "{text}");
        }
        for bad in ["1_.5", "1e", ".", "0x1p3", "1 2", "infin"] {
            assert_eq!(parse_float(bad), None, "{bad}");
        }
    }
}
