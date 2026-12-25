//! Character classes: `_optimize_charset` semantics behind a 256-entry byte table.

use crate::ast::{Cat, Item};
use crate::unicode;
use crate::utf8::{char_len, decode, lead};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fold {
    None,
    Ascii,
    Unicode,
}

impl Fold {
    pub fn lower(self, c: u32) -> u32 {
        match self {
            Fold::None => c,
            Fold::Ascii => unicode::lower_ascii(c),
            Fold::Unicode => unicode::lower(c),
        }
    }

    pub fn any_cased(self, lo: u32, hi: u32) -> bool {
        match self {
            Fold::None => false,
            Fold::Ascii => [(0x41, 0x5a), (0x61, 0x7a)].iter().any(|&(a, b)| a <= hi && lo <= b),
            Fold::Unicode => unicode::any_cased(lo, hi),
        }
    }
}

/// Membership rule for one character; also the key under which classes are shared.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Rule {
    negate: bool,
    /// Applied to the subject character before testing.
    fold: Fold,
    ascii: bool,
    ranges: Vec<(u32, u32)>,
    /// `RANGE_UNI_IGNORE`: also tested against the uppercase.
    astral: Vec<(u32, u32)>,
    cats: Vec<Cat>,
}

fn within(ranges: &[(u32, u32)], c: u32) -> bool {
    ranges.iter().any(|&(lo, hi)| lo <= c && c <= hi)
}

impl Rule {
    fn empty(ascii: bool) -> Self {
        Rule { negate: false, fold: Fold::None, ascii, ranges: vec![], astral: vec![], cats: vec![] }
    }

    pub fn any(dotall: bool) -> Self {
        let ranges = if dotall { vec![] } else { vec![(10, 10)] };
        Rule { negate: true, ranges, ..Rule::empty(false) }
    }

    pub fn literal(c: u32, negate: bool, fold: Fold) -> Self {
        let mut rule = Rule { negate, ..Rule::empty(false) };
        // Decided on the character as written, where a set decides after lowering it.
        if fold.any_cased(c, c) {
            rule.fold = fold;
            rule.add_folded(fold.lower(c), fold);
        } else {
            rule.ranges.push((c, c));
        }
        rule.normalized()
    }

    pub fn set(items: &[Item], ascii: bool, fold: Fold) -> Self {
        let mut rule = Rule::empty(ascii);
        let mut cased = false;
        for item in items {
            match *item {
                Item::Negate => rule.negate = true,
                Item::Cat(cat) => rule.cats.push(cat),
                Item::Lit(c) => {
                    let c = fold.lower(c);
                    rule.add_folded(c, fold);
                    cased |= fold.any_cased(c, c);
                }
                Item::Range(lo, hi) => {
                    rule.add_range(lo, hi, fold);
                    cased |= fold.any_cased(lo, hi) || (fold != Fold::None && hi > 0xffff);
                }
            }
        }
        if cased {
            rule.fold = fold;
        }
        rule.normalized()
    }

    fn add_folded(&mut self, c: u32, fold: Fold) {
        self.ranges.push((c, c));
        if fold == Fold::Unicode {
            self.ranges.extend(unicode::extra_cases(c).iter().map(|&k| (k, k)));
        }
    }

    fn add_range(&mut self, lo: u32, hi: u32, fold: Fold) {
        self.ranges.push((lo, hi));
        if fold == Fold::None {
            return;
        }
        let (a, b) = (lo.max(0x41), hi.min(0x5a));
        if a <= b {
            self.ranges.push((a + 32, b + 32));
        }
        if fold == Fold::Ascii {
            return;
        }
        if hi > 0xffff {
            self.astral.push((lo, hi));
        }
        let top = hi.min(0xffff);
        let start = self.ranges.len();
        if hi >= 0x80 {
            let lowered = unicode::lower_pairs().filter(|&(c, _)| lo <= c && c <= top);
            self.ranges.extend(lowered.map(|(_, l)| (l, l)));
        }
        let direct = |k: u32| lo <= k && k <= top || a <= b && a + 32 <= k && k <= b + 32;
        let extras: Vec<(u32, u32)> = unicode::extra_case_entries()
            .iter()
            .filter(|&&(k, _)| direct(k) || within(&self.ranges[start..], k))
            .flat_map(|&(_, others)| others.iter().map(|&o| (o, o)))
            .collect();
        self.ranges.extend(extras);
    }

    fn normalized(mut self) -> Self {
        self.ranges.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::with_capacity(self.ranges.len());
        for (lo, hi) in self.ranges {
            match merged.last_mut() {
                Some(last) if lo <= last.1.saturating_add(1) => last.1 = last.1.max(hi),
                _ => merged.push((lo, hi)),
            }
        }
        self.ranges = merged;
        self
    }

    fn in_cat(&self, cat: Cat, c: u32) -> bool {
        let digit = |c| if self.ascii { (0x30..=0x39).contains(&c) } else { unicode::is_digit(c) };
        let space = |c| if self.ascii { matches!(c, 9..=13 | 32) } else { unicode::is_space(c) };
        let word = |c| if self.ascii { unicode::is_ascii_word(c) } else { unicode::is_word(c) };
        match cat {
            Cat::Digit => digit(c),
            Cat::NotDigit => !digit(c),
            Cat::Space => space(c),
            Cat::NotSpace => !space(c),
            Cat::Word => word(c),
            Cat::NotWord => !word(c),
        }
    }

    pub fn contains(&self, c: u32) -> bool {
        let c = self.fold.lower(c);
        let hit = within(&self.ranges, c)
            || self.cats.iter().any(|&cat| self.in_cat(cat, c))
            || !self.astral.is_empty() && within(&self.astral, unicode::upper_astral(c));
        hit != self.negate
    }

    /// The verdict shared by all non-ASCII characters, if there is one.
    fn uniform(&self) -> Option<bool> {
        if self.fold == Fold::Unicode || !self.astral.is_empty() {
            return None;
        }
        if self.ranges.iter().any(|r| r.0 <= 0x80 && r.1 >= 0x10ffff) {
            return Some(!self.negate);
        }
        if self.ranges.last().is_some_and(|r| r.1 >= 0x80) || !(self.cats.is_empty() || self.ascii) {
            return None;
        }
        let negative = self.cats.iter().any(|c| matches!(c, Cat::NotDigit | Cat::NotSpace | Cat::NotWord));
        Some(negative != self.negate)
    }

    fn mark_lead_bytes(&self, table: &mut [u8; 256]) {
        if self.negate || !self.cats.is_empty() || !self.astral.is_empty() {
            table[0xc2..=0xf4].fill(MAYBE);
            return;
        }
        for &(lo, hi) in self.ranges.iter().filter(|r| r.1 >= 0x80) {
            table[usize::from(lead(lo.max(0x80)))..=usize::from(lead(hi))].fill(MAYBE);
        }
        if self.fold == Fold::Unicode {
            for (c, _) in unicode::lower_pairs().filter(|&(_, l)| within(&self.ranges, l)) {
                table[usize::from(lead(c))] = MAYBE;
            }
        }
    }
}

pub const NO: u8 = 0;
pub const YES: u8 = 1;
/// The character has to be decoded and put to `Rule::contains`.
pub const MAYBE: u8 = 2;

pub struct Class {
    /// Verdict per byte. When all non-ASCII characters match, continuation bytes say `YES` too.
    pub table: [u8; 256],
    rule: Rule,
}

impl Class {
    pub fn new(rule: Rule) -> Self {
        let mut table = [NO; 256];
        for c in 0..0x80u8 {
            table[usize::from(c)] = u8::from(rule.contains(u32::from(c)));
        }
        match rule.uniform() {
            Some(hit) => table[0x80..].fill(u8::from(hit)),
            None => rule.mark_lead_bytes(&mut table),
        }
        Class { table, rule }
    }

    /// Length in bytes of the character at `p` if it belongs to the class.
    #[inline(always)]
    pub fn step(&self, hay: &[u8], p: usize) -> Option<usize> {
        let &b = hay.get(p)?;
        match self.table[usize::from(b)] {
            NO => None,
            YES => Some(char_len(b)),
            _ => self.step_decoded(hay, p),
        }
    }

    #[inline(never)]
    fn step_decoded(&self, hay: &[u8], p: usize) -> Option<usize> {
        let (c, len) = decode(hay, p);
        self.rule.contains(c).then_some(len)
    }

    /// End of the longest run of class characters from `p`.
    #[inline(always)]
    pub fn run(&self, hay: &[u8], mut p: usize) -> usize {
        loop {
            while p < hay.len() && self.table[usize::from(hay[p])] == YES {
                p += 1;
            }
            if p >= hay.len() || self.table[usize::from(hay[p])] == NO {
                return p;
            }
            match self.step_decoded(hay, p) {
                Some(len) => p += len,
                None => return p,
            }
        }
    }

    /// End of a run of at most `max` characters, and how many there were.
    #[inline(always)]
    pub fn run_up_to(&self, hay: &[u8], mut p: usize, max: u32) -> (usize, u32) {
        let mut n = 0;
        while n < max {
            let Some(len) = self.step(hay, p) else { break };
            p += len;
            n += 1;
        }
        (p, n)
    }
}
