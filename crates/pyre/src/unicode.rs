//! Character properties and case mapping as `_sre` sees them.

use crate::tables;
use std::cmp::Ordering;

fn in_ranges(table: &[(u32, u32)], c: u32) -> bool {
    table
        .binary_search_by(|&(lo, hi)| {
            if hi < c {
                Ordering::Less
            } else if lo > c {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

fn map(table: &[(u32, u32, u32, i32)], c: u32) -> u32 {
    let i = table.partition_point(|&(_, last, _, _)| last < c);
    match table.get(i) {
        Some(&(first, _, step, delta)) if first <= c && (c - first).is_multiple_of(step) => {
            c.wrapping_add_signed(delta)
        }
        _ => c,
    }
}

pub fn is_word(c: u32) -> bool {
    if c < 0x80 { is_ascii_word(c) } else { in_ranges(tables::WORD, c) }
}

pub fn is_ascii_word(c: u32) -> bool {
    c < 0x80 && (c as u8 == b'_' || (c as u8).is_ascii_alphanumeric())
}

pub fn is_digit(c: u32) -> bool {
    if c < 0x80 { (c as u8).is_ascii_digit() } else { in_ranges(tables::DIGIT, c) }
}

pub fn is_space(c: u32) -> bool {
    matches!(
        c,
        9..=13 | 28..=32 | 0x85 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000
    )
}

pub fn lower_ascii(c: u32) -> u32 {
    if (0x41..=0x5a).contains(&c) { c + 32 } else { c }
}

pub fn lower(c: u32) -> u32 {
    if c < 0x80 { lower_ascii(c) } else { map(tables::LOWER, c) }
}

/// Uppercase for non-BMP characters; anything else comes back unchanged.
pub fn upper_astral(c: u32) -> u32 {
    if c < 0x10000 { c } else { map(tables::UPPER, c) }
}

/// Other lowercase characters sharing an uppercase with `c`.
pub fn extra_cases(c: u32) -> &'static [u32] {
    tables::EXTRA_CASES.binary_search_by_key(&c, |e| e.0).map_or(&[], |i| tables::EXTRA_CASES[i].1)
}

/// Every non-ASCII `(c, lower(c))` with `lower(c) != c`.
pub fn lower_pairs() -> impl Iterator<Item = (u32, u32)> {
    tables::LOWER.iter().flat_map(|&(first, last, step, delta)| {
        (first..=last).step_by(step as usize).map(move |c| (c, c.wrapping_add_signed(delta)))
    })
}

pub fn extra_case_entries() -> &'static [(u32, &'static [u32])] {
    tables::EXTRA_CASES
}

pub fn any_cased(lo: u32, hi: u32) -> bool {
    let ascii = [(0x41, 0x5a), (0x61, 0x7a)];
    ascii.iter().chain(tables::CASED).any(|&(a, b)| a <= hi && lo <= b)
}
