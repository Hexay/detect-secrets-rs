//! Rejects start positions by their first three bytes, with alternatives spread over eight buckets.

use crate::charset::{Class, NO};
use crate::first::First;
use crate::ir::Ir;

const DEPTH: usize = 3;
const MAX_PREFIXES: usize = 256;
type Set = [bool; 256];
const ALL: Set = [true; 256];

/// Bytes a match may begin with, position by position.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Prefix {
    sets: Vec<Set>,
    /// Anything may follow `sets`.
    open: bool,
}

impl Prefix {
    fn full(&self) -> bool {
        self.open || self.sets.len() >= DEPTH
    }

    fn then(&self, set: Set) -> Prefix {
        let mut next = self.clone();
        next.sets.push(set);
        next
    }
}

fn range(lo: u8, hi: u8) -> Set {
    std::array::from_fn(|b| (usize::from(lo)..=usize::from(hi)).contains(&b))
}

fn opened(mut prefixes: Vec<Prefix>) -> Vec<Prefix> {
    prefixes.iter_mut().for_each(|p| p.open = true);
    prefixes
}

fn walk(seq: &[Ir], mut from: Vec<Prefix>, classes: &[Class]) -> Option<Vec<Prefix>> {
    for node in seq {
        let (mut out, live): (Vec<_>, Vec<_>) = from.into_iter().partition(Prefix::full);
        if live.is_empty() {
            return Some(out);
        }
        out.extend(step(node, live, classes)?);
        out.sort_unstable();
        out.dedup();
        if out.len() > MAX_PREFIXES {
            return None;
        }
        from = out;
    }
    Some(from)
}

fn step(node: &Ir, live: Vec<Prefix>, classes: &[Class]) -> Option<Vec<Prefix>> {
    Some(match node {
        Ir::Char(c) => {
            let mut buf = [0; 4];
            let bytes = c.encode_utf8(&mut buf).bytes();
            bytes.fold(live, |acc, b| acc.iter().map(|p| p.then(range(b, b))).collect())
        }
        Ir::Class(id) => {
            let table = &classes[*id as usize].table;
            let ascii: Set = std::array::from_fn(|b| b < 0x80 && table[b] != NO);
            let wide: Set = std::array::from_fn(|b| b >= 0xc0 && table[b] != NO);
            let mut out = Vec::new();
            for p in live {
                if ascii.contains(&true) {
                    out.push(p.then(ascii));
                }
                if wide.contains(&true) {
                    out.extend(opened(vec![p.then(wide).then(range(0x80, 0xbf))]));
                }
            }
            out
        }
        Ir::At(_) | Ir::Mark(_) | Ir::Assert { .. } => live,
        Ir::Atomic(body) => walk(body, live, classes)?,
        Ir::Branch(alts) => {
            let mut out = Vec::new();
            for alt in alts {
                out.extend(walk(alt, live.clone(), classes)?);
            }
            out
        }
        Ir::Repeat { min, max, body, .. } => {
            let mut out = live;
            for _ in 0..(*min).min(DEPTH as u32) {
                out = walk(body, out, classes)?;
            }
            if *min as usize > DEPTH {
                // Only a body that can be empty gets here with room left.
                out = opened(out);
            } else if max > min {
                let more = walk(body, out.clone(), classes)?;
                out.extend(if *max == min + 1 { more } else { opened(more) });
            }
            out
        }
        Ir::GroupRef { .. } | Ir::Cond { .. } => opened(live),
        Ir::Fail => vec![],
    })
}

pub struct Prefilter {
    tables: Box<[[u8; 256]; DEPTH]>,
}

impl Prefilter {
    /// `None` when looking further than the first byte would not reject much more.
    pub fn new(seq: &[Ir], first: &First, classes: &[Class]) -> Option<Self> {
        if first.empty {
            return None;
        }
        let prefixes = walk(seq, vec![Prefix { sets: vec![], open: false }], classes)?;
        let mut tables = Box::new([[0u8; 256]; DEPTH]);
        let per_bucket = prefixes.len().div_ceil(8).max(1);
        for (i, prefix) in prefixes.iter().enumerate() {
            let bit = 1 << (i / per_bucket);
            for (depth, table) in tables.iter_mut().enumerate() {
                let set = prefix.sets.get(depth).unwrap_or(&ALL);
                table.iter_mut().zip(set).filter(|(_, hit)| **hit).for_each(|(t, _)| *t |= bit);
            }
        }
        let share = |set: &dyn Fn(usize) -> bool| (0x20..0x7f).filter(|&b| set(b)).count() as f64 / 95.0;
        let pass: f64 = (0..8).map(|i| tables.iter().map(|t| share(&|b| t[b] >> i & 1 == 1)).product::<f64>()).sum();
        (pass < 0.5 * share(&|b| first.bytes[b])).then_some(Prefilter { tables })
    }

    /// First position in `from..=last` that may start a match.
    #[inline]
    pub fn find(&self, hay: &[u8], from: usize, last: usize) -> Option<usize> {
        let [a, b, c] = &*self.tables;
        let whole = hay.len().saturating_sub(DEPTH - 1).min(last + 1).max(from);
        let window = &hay[from..hay.len().min(whole + DEPTH - 1)];
        let hit = window
            .windows(DEPTH)
            .position(|w| a[usize::from(w[0])] & b[usize::from(w[1])] & c[usize::from(w[2])] != 0);
        if let Some(n) = hit {
            return Some(from + n);
        }
        // A match may end before three bytes are left.
        (whole..hay.len().min(last + 1)).find(|&p| a[usize::from(hay[p])] != 0)
    }
}
