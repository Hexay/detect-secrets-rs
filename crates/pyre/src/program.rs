//! Code generation: the second half of `re._compiler._compile`.

use crate::ast::{At, Greed};
use crate::charset::{Class, Fold};
use crate::first::{First, first_node, first_seq};
use crate::ir::Ir;

/// Index into `Program::firsts` meaning "nothing is ruled out".
pub const NO_FIRST: u32 = u32::MAX;

#[derive(Debug, Clone, Copy)]
pub enum Op {
    Byte(u8),
    /// Range of `Program::literals`.
    Str(u32, u32),
    Class(u32),
    At(At),
    Mark(u32),
    Jump(u32),
    /// Range of `Program::alts`.
    Branch(u32, u32),
    /// Many alternatives: index into `Program::switches`.
    Switch(u32),
    /// Index into `Program::singles`.
    MaxOne(u32),
    MinOne(u32),
    /// The operand is the matching `Until`.
    Repeat(u32),
    /// Index into `Program::loops`.
    MaxUntil(u32),
    MinUntil(u32),
    /// Body follows and ends in `Success`.
    Possessive(u32),
    Atomic { after: u32 },
    Assert { back: u32, after: u32 },
    AssertNot { back: u32, after: u32 },
    GroupRef(u32, Fold),
    /// Jumps to `no` when the group is unset.
    Cond { group: u32, no: u32 },
    Fail,
    Success,
}

/// Repeat of a single-character item.
#[derive(Debug, Clone, Copy)]
pub struct Single {
    pub class: u32,
    pub min: u32,
    pub max: u32,
    /// `First` of what follows.
    pub tail: u32,
    /// Giving characters back can never help.
    pub possessive: bool,
}

/// Repeat of anything else.
#[derive(Debug, Clone, Copy)]
pub struct Loop {
    pub body: u32,
    pub after: u32,
    pub min: u32,
    pub max: u32,
    /// `First` of one more iteration.
    pub first: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Alt {
    pub pc: u32,
    pub first: u32,
}

/// Alternatives (as bits, counted from `start`) worth trying for each next byte.
pub struct Switch {
    pub start: u32,
    pub masks: Box<[u64; 256]>,
    pub at_end: u64,
}

#[derive(Default)]
pub struct Program {
    pub ops: Vec<Op>,
    pub literals: Vec<u8>,
    pub classes: Vec<Class>,
    pub alts: Vec<Alt>,
    pub switches: Vec<Switch>,
    pub singles: Vec<Single>,
    pub loops: Vec<Loop>,
    pub firsts: Vec<[bool; 256]>,
    /// `(?(1)...)` inside group 1 sees end marks left over from abandoned paths, so every step that
    /// writes or restores marks has to happen just as in SRE.
    pub exact: bool,
}

impl Program {
    pub fn build(seq: &[Ir], classes: Vec<Class>) -> Self {
        let mut p = Program { classes, exact: seq.iter().any(|node| node.any(Ir::is_cond)), ..Program::default() };
        p.seq(seq, &First::END);
        p.ops.push(Op::Success);
        p
    }

    fn pc(&self) -> u32 {
        self.ops.len() as u32
    }

    fn first_id(&mut self, first: &First) -> u32 {
        if first.empty || self.exact {
            return NO_FIRST;
        }
        let found = self.firsts.iter().position(|f| *f == first.bytes);
        found.unwrap_or_else(|| {
            self.firsts.push(first.bytes);
            self.firsts.len() - 1
        }) as u32
    }

    fn seq(&mut self, seq: &[Ir], next: &First) {
        // tails[i] is the First of everything after seq[i].
        let mut tails = vec![next.clone()];
        for node in seq.iter().skip(1).rev() {
            let tail = first_node(node, &tails[tails.len() - 1], &self.classes);
            tails.push(tail);
        }
        tails.reverse();
        let mut i = 0;
        while i < seq.len() {
            let chars = seq[i..].iter().map_while(|n| if let Ir::Char(c) = n { Some(*c) } else { None });
            let text: String = chars.collect();
            if text.is_empty() {
                self.node(&seq[i], &tails[i]);
                i += 1;
                continue;
            }
            i += text.chars().count();
            self.ops.push(if let [b] = *text.as_bytes() {
                Op::Byte(b)
            } else {
                let start = self.literals.len() as u32;
                self.literals.extend_from_slice(text.as_bytes());
                Op::Str(start, self.literals.len() as u32)
            });
        }
    }

    fn node(&mut self, node: &Ir, next: &First) {
        match node {
            Ir::Char(_) => unreachable!("handled by seq"),
            Ir::Class(id) => self.ops.push(Op::Class(*id)),
            Ir::At(at) => self.ops.push(Op::At(*at)),
            Ir::Mark(m) => self.ops.push(Op::Mark(*m)),
            Ir::Fail => self.ops.push(Op::Fail),
            Ir::GroupRef { group, fold } => self.ops.push(Op::GroupRef(*group, *fold)),
            Ir::Branch(alts) => {
                let alts: Vec<&[Ir]> = alts.iter().map(Vec::as_slice).collect();
                self.branch(&alts, next);
            }
            Ir::Atomic(body) => {
                let at = self.reserve();
                self.isolated(body);
                self.ops[at] = Op::Atomic { after: self.pc() };
            }
            Ir::Assert { back, negate, body } => {
                let at = self.reserve();
                self.isolated(body);
                let (back, after) = (*back, self.pc());
                self.ops[at] = if *negate { Op::AssertNot { back, after } } else { Op::Assert { back, after } };
            }
            Ir::Cond { group, yes, no } => {
                let at = self.reserve();
                self.seq(yes, next);
                let skip = self.reserve();
                self.ops[at] = Op::Cond { group: *group, no: self.pc() };
                self.seq(no, next);
                self.ops[skip] = Op::Jump(self.pc());
            }
            Ir::Repeat { greed, min, max, body } => self.repeat(*greed, *min, *max, body, next),
        }
    }

    fn reserve(&mut self) -> usize {
        self.ops.push(Op::Fail);
        self.ops.len() - 1
    }

    /// A body whose choices are dropped once it has matched.
    fn isolated(&mut self, body: &[Ir]) {
        self.seq(body, &First::END);
        self.ops.push(Op::Success);
    }

    fn branch(&mut self, alts: &[&[Ir]], next: &First) {
        const SWITCH: std::ops::RangeInclusive<usize> = 5..=64;
        let start = self.alts.len();
        let end = start + alts.len();
        let op = self.reserve();
        let switched = SWITCH.contains(&alts.len()) && !self.exact;
        let mut switch = Switch { start: start as u32, masks: Box::new([0; 256]), at_end: 0 };
        self.alts.resize(end, Alt { pc: 0, first: NO_FIRST });
        let mut jumps = Vec::new();
        for (i, alt) in alts.iter().enumerate() {
            let first = first_seq(alt, next, &self.classes);
            self.alts[start + i] = Alt { pc: self.pc(), first: self.first_id(&first) };
            for (mask, hit) in switch.masks.iter_mut().zip(&first.bytes) {
                *mask |= u64::from(switched && (*hit || first.empty)) << (i % 64);
            }
            switch.at_end |= u64::from(first.empty) << (i % 64);
            self.seq(alt, next);
            jumps.push(self.reserve());
        }
        self.ops[op] = if switched {
            self.switches.push(switch);
            Op::Switch(self.switches.len() as u32 - 1)
        } else {
            Op::Branch(start as u32, end as u32)
        };
        for at in jumps {
            self.ops[at] = Op::Jump(self.pc());
        }
    }

    fn repeat(&mut self, greed: Greed, min: u32, max: u32, body: &[Ir], next: &First) {
        if let [Ir::Class(class)] = *body {
            let disjoint = !self.exact && !First::of_class(&self.classes[class as usize]).overlaps(next);
            let single = Single {
                class,
                min,
                max,
                tail: self.first_id(next),
                possessive: greed == Greed::Possessive || disjoint,
            };
            let id = self.singles.len() as u32;
            self.singles.push(single);
            // When disjoint, the tail can only match at the end of the run, whatever the greed.
            self.ops.push(if greed == Greed::Min && !disjoint { Op::MinOne(id) } else { Op::MaxOne(id) });
            return;
        }
        match (greed, min, max) {
            // Without a second iteration the loop bookkeeping is unobservable.
            _ if self.exact => {}
            (Greed::Max, 0, 1) => return self.branch(&[body, &[]], next),
            (Greed::Min, 0, 1) => return self.branch(&[&[], body], next),
            _ => {}
        }
        let id = self.loops.len();
        self.loops.push(Loop { body: self.pc() + 1, after: 0, min, max, first: NO_FIRST });
        let at = self.reserve();
        if greed == Greed::Possessive {
            self.isolated(body);
            self.ops[at] = Op::Possessive(id as u32);
            self.loops[id].after = self.pc();
            return;
        }
        let once = first_seq(body, next, &self.classes);
        self.loops[id].first = self.first_id(&once);
        self.seq(body, &once.union(next));
        self.ops[at] = Op::Repeat(self.pc());
        self.ops.push(if greed == Greed::Max { Op::MaxUntil(id as u32) } else { Op::MinUntil(id as u32) });
        self.loops[id].after = self.pc();
    }
}
