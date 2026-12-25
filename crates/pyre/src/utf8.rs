//! Stepping through bytes known to be valid UTF-8.

#[inline(always)]
pub fn char_len(b: u8) -> usize {
    match b {
        0..0xc0 => 1,
        0xc0..0xe0 => 2,
        0xe0..0xf0 => 3,
        _ => 4,
    }
}

pub fn decode(hay: &[u8], p: usize) -> (u32, usize) {
    let b = u32::from(hay[p]);
    let tail = |i: usize| u32::from(hay[p + i]) & 0x3f;
    match char_len(hay[p]) {
        1 => (b, 1),
        2 => ((b & 0x1f) << 6 | tail(1), 2),
        3 => ((b & 0x0f) << 12 | tail(1) << 6 | tail(2), 3),
        _ => ((b & 0x07) << 18 | tail(1) << 12 | tail(2) << 6 | tail(3), 4),
    }
}

/// First byte of the encoding of `c`.
pub fn lead(c: u32) -> u8 {
    match c {
        0..0x80 => c as u8,
        0x80..0x800 => 0xc0 | (c >> 6) as u8,
        0x800..0x10000 => 0xe0 | (c >> 12) as u8,
        _ => 0xf0 | (c >> 18) as u8,
    }
}

#[inline(always)]
pub fn is_continuation(b: u8) -> bool {
    b & 0xc0 == 0x80
}

/// Start of the character that ends right before `p`.
#[inline(always)]
pub fn step_back(hay: &[u8], mut p: usize) -> usize {
    p -= 1;
    while is_continuation(hay[p]) {
        p -= 1;
    }
    p
}

/// Position `n` characters before `p`, if there are that many.
pub fn back(hay: &[u8], mut p: usize, n: u32) -> Option<usize> {
    for _ in 0..n {
        if p == 0 {
            return None;
        }
        p = step_back(hay, p);
    }
    Some(p)
}
