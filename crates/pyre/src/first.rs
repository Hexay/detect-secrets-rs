//! Which bytes can come next, and which literals must occur: facts used only to skip work.

use crate::charset::{Class, NO};
use crate::ir::Ir;
use crate::utf8::{is_continuation, lead};

/// Superset of the bytes that can start a match of some program tail.
#[derive(Clone, PartialEq, Eq)]
pub struct First {
    pub bytes: [bool; 256],
    /// The tail may match without consuming, so `bytes` rules nothing out.
    pub empty: bool,
}

impl First {
    pub const END: First = First { bytes: [false; 256], empty: true };

    pub fn union(mut self, other: &First) -> First {
        for (a, b) in self.bytes.iter_mut().zip(&other.bytes) {
            *a |= b;
        }
        self.empty |= other.empty;
        self
    }

    pub fn of_class(class: &Class) -> First {
        let bytes = std::array::from_fn(|b| class.table[b] != NO && !is_continuation(b as u8));
        First { bytes, empty: false }
    }

    pub fn overlaps(&self, other: &First) -> bool {
        self.empty || other.empty || self.bytes.iter().zip(&other.bytes).any(|(a, b)| *a && *b)
    }
}

/// `First` of `seq` followed by something with `First` `next`.
pub fn first_seq(seq: &[Ir], next: &First, classes: &[Class]) -> First {
    seq.iter().rev().fold(next.clone(), |next, node| first_node(node, &next, classes))
}

pub fn first_node(node: &Ir, next: &First, classes: &[Class]) -> First {
    match node {
        Ir::Char(c) => {
            let mut bytes = [false; 256];
            bytes[usize::from(lead(*c as u32))] = true;
            First { bytes, empty: false }
        }
        Ir::Class(id) => First::of_class(&classes[*id as usize]),
        Ir::At(_) | Ir::Mark(_) | Ir::Assert { .. } => next.clone(),
        Ir::Branch(alts) => {
            let none = First { bytes: [false; 256], empty: false };
            alts.iter().fold(none, |acc, alt| acc.union(&first_seq(alt, next, classes)))
        }
        Ir::Atomic(body) => first_seq(body, next, classes),
        Ir::Repeat { max: 0, .. } => next.clone(),
        Ir::Repeat { min, body, .. } => {
            let first = first_seq(body, next, classes);
            if *min == 0 { first.union(next) } else { first }
        }
        Ir::GroupRef { .. } => First::END,
        Ir::Cond { yes, no, .. } => first_seq(yes, next, classes).union(&first_seq(no, next, classes)),
        Ir::Fail => First { bytes: [false; 256], empty: false },
    }
}

/// Literals of which every match contains at least one; `None` when nothing useful is known.
pub fn required(seq: &[Ir]) -> Option<Vec<String>> {
    let mut best: Option<Vec<String>> = None;
    let mut run = String::new();
    for node in seq {
        let found = match node {
            Ir::Char(c) => {
                run.push(*c);
                continue;
            }
            // Zero-width, so the characters around it stay adjacent.
            Ir::Mark(_) | Ir::At(_) | Ir::Assert { .. } => continue,
            Ir::Branch(alts) => {
                alts.iter().map(|alt| required(alt)).collect::<Option<Vec<_>>>().map(|sets| sets.concat())
            }
            Ir::Atomic(body) => required(body),
            Ir::Repeat { min: 1.., body, .. } => required(body),
            _ => None,
        };
        best = better(best, literal(&mut run));
        best = better(best, found);
    }
    better(best, literal(&mut run))
}

fn literal(run: &mut String) -> Option<Vec<String>> {
    (!run.is_empty()).then(|| vec![std::mem::take(run)])
}

/// Prefers the set whose shortest literal is longest, then the smaller set.
fn better(a: Option<Vec<String>>, b: Option<Vec<String>>) -> Option<Vec<String>> {
    const MAX_ALTERNATIVES: usize = 64;
    let score = |s: &Vec<String>| (s.iter().map(String::len).min(), std::cmp::Reverse(s.len()));
    let b = b.filter(|s| s.len() <= MAX_ALTERNATIVES);
    match (a, b) {
        (Some(a), Some(b)) => Some(if score(&b) > score(&a) { b } else { a }),
        (a, b) => a.or(b),
    }
}
