//! Forward execution, after `SRE(match)`.

use crate::ast::At;
use crate::charset::Fold;
use crate::program::Op;
use crate::state::{Barrier, Frame, Kind, Matcher, NO_REP, NONE, Rep};
use crate::unicode::{is_ascii_word, is_word};
use crate::utf8::{back, decode, step_back};

/// Where to continue; `None` means this path failed.
type Next = Option<(u32, usize)>;

impl Matcher<'_> {
    /// End of the match starting at `start`.
    pub fn run(&mut self, start: usize) -> Option<usize> {
        self.s.frames.clear();
        self.s.barriers.clear();
        self.s.reps.clear();
        self.s.saved.clear();
        self.marks = 0;
        self.repeat = NO_REP;
        self.start = start;
        let (mut pc, mut p) = (0u32, start);
        loop {
            let next = match self.prog.ops[pc as usize] {
                Op::Byte(b) => (self.hay.get(p) == Some(&b)).then_some((pc + 1, p + 1)),
                Op::Str(from, to) => {
                    let text = &self.prog.literals[from as usize..to as usize];
                    self.hay[p..].starts_with(text).then_some((pc + 1, p + text.len()))
                }
                Op::Class(id) => self.prog.classes[id as usize].step(self.hay, p).map(|len| (pc + 1, p + len)),
                Op::At(at) => self.at(at, p).then_some((pc + 1, p)),
                Op::Mark(i) => {
                    self.set_mark(i as usize, p);
                    Some((pc + 1, p))
                }
                Op::Jump(to) => Some((to, p)),
                Op::Branch(from, end) => self.branch(from, end, p),
                Op::Switch(id) => self.switch(id, p),
                Op::MaxOne(id) => self.max_one(id, pc + 1, p),
                Op::MinOne(id) => self.min_one(id, pc + 1, p),
                Op::Repeat(until) => {
                    let (Op::MaxUntil(id) | Op::MinUntil(id)) = self.prog.ops[until as usize] else {
                        unreachable!("Repeat points at its Until")
                    };
                    self.push_rep(id);
                    self.s.frames.push(Frame::Repeat);
                    Some((until, p))
                }
                Op::MaxUntil(id) => Some(self.max_until(id, p)),
                Op::MinUntil(id) => self.min_until(id, p),
                Op::Possessive(id) => {
                    self.push_rep(id);
                    Some(self.possessive(id, 0, p, NONE))
                }
                Op::Atomic { after } => {
                    self.push_barrier(Kind::Atomic, after, 0, p);
                    Some((pc + 1, p))
                }
                Op::Assert { back: n, after } => back(self.hay, p, n).map(|from| {
                    self.push_barrier(Kind::Assert, after, 0, p);
                    (pc + 1, from)
                }),
                Op::AssertNot { back: n, after } => match back(self.hay, p, n) {
                    Some(from) => {
                        self.push_barrier(Kind::AssertNot, after, 0, p);
                        Some((pc + 1, from))
                    }
                    None => Some((after, p)),
                },
                Op::GroupRef(group, fold) => self.group_ref(group as usize, fold, p).map(|p| (pc + 1, p)),
                Op::Cond { group, no } => {
                    Some((if self.group(group as usize).is_some() { pc + 1 } else { no }, p))
                }
                Op::Fail => None,
                Op::Success if self.s.barriers.is_empty() => {
                    if !(self.must_advance && p == start) {
                        return Some(p);
                    }
                    None
                }
                Op::Success => self.close_barrier(p),
            };
            (pc, p) = match next {
                Some(next) => next,
                None => self.backtrack()?,
            };
        }
    }

    fn at(&self, at: At, p: usize) -> bool {
        let hay = self.hay;
        match at {
            At::Beginning => p == 0,
            At::BeginningLine => p == 0 || hay[p - 1] == b'\n',
            At::End => p == hay.len() || p + 1 == hay.len() && hay[p] == b'\n',
            At::EndLine => p == hay.len() || hay[p] == b'\n',
            At::EndString => p == hay.len(),
            At::Boundary => self.at_boundary(p, is_word),
            At::NonBoundary => !self.at_boundary(p, is_word),
            At::AsciiBoundary => self.at_boundary(p, is_ascii_word),
            At::AsciiNonBoundary => !self.at_boundary(p, is_ascii_word),
        }
    }

    fn at_boundary(&self, p: usize, word: fn(u32) -> bool) -> bool {
        let before = p > 0 && word(decode(self.hay, step_back(self.hay, p)).0);
        let after = p < self.hay.len() && word(decode(self.hay, p).0);
        before != after
    }

    fn branch(&mut self, from: u32, end: u32, p: usize) -> Next {
        let alt = self.next_alt(from, end, p)?;
        if let Some(next) = self.next_alt(alt + 1, end, p).or(self.prog.exact.then_some(end)) {
            let save = self.save();
            self.s.frames.push(Frame::Branch { alt: next, end, p, save });
        }
        Some((self.prog.alts[alt as usize].pc, p))
    }

    fn switch(&mut self, id: u32, p: usize) -> Next {
        let switch = &self.prog.switches[id as usize];
        let viable = self.hay.get(p).map_or(switch.at_end, |&b| switch.masks[usize::from(b)]);
        if viable == 0 {
            return None;
        }
        let rest = viable & (viable - 1);
        if rest != 0 {
            let save = self.save();
            self.s.frames.push(Frame::Switch { start: switch.start, rest, p, save });
        }
        Some((self.prog.alts[(switch.start + viable.trailing_zeros()) as usize].pc, p))
    }

    fn max_one(&mut self, id: u32, after: u32, p: usize) -> Next {
        let single = &self.prog.singles[id as usize];
        let class = &self.prog.classes[single.class as usize];
        let (lo, n) = class.run_up_to(self.hay, p, single.min);
        if n < single.min {
            return None;
        }
        let p = if single.max == u32::MAX {
            class.run(self.hay, lo)
        } else {
            class.run_up_to(self.hay, lo, single.max - n).0
        };
        if (p > lo || self.prog.exact) && !single.possessive {
            let save = self.save();
            self.s.frames.push(Frame::MaxOne { single: id, after, lo, p, save });
        }
        self.allows(single.tail, p).then_some((after, p))
    }

    fn min_one(&mut self, id: u32, after: u32, p: usize) -> Next {
        let single = &self.prog.singles[id as usize];
        let (p, count) = self.prog.classes[single.class as usize].run_up_to(self.hay, p, single.min);
        if count < single.min {
            return None;
        }
        let save = self.save();
        self.s.frames.push(Frame::MinOne { single: id, after, count, p, save });
        self.allows(single.tail, p).then_some((after, p))
    }

    fn push_rep(&mut self, id: u32) {
        self.s.reps.push(Rep { id, done: 0, prev: self.repeat, last: NONE });
        self.repeat = self.s.reps.len() as u32 - 1;
    }

    fn max_until(&mut self, id: u32, p: usize) -> (u32, usize) {
        let l = self.prog.loops[id as usize];
        let rep = self.repeat;
        let r = &mut self.s.reps[rep as usize];
        let count = r.done;
        if count < l.min {
            r.done = count + 1;
            self.s.frames.push(Frame::Count { rep, count });
            return (l.body, p);
        }
        let last = r.last;
        if (count < l.max || l.max == u32::MAX) && p != last && self.allows(l.first, p) {
            let r = &mut self.s.reps[rep as usize];
            (r.done, r.last) = (count + 1, p);
            let save = self.save_if(true);
            self.s.frames.push(Frame::MaxBody { rep, count, p, last, save });
            return (l.body, p);
        }
        (self.leave_loop(rep), p)
    }

    fn min_until(&mut self, id: u32, p: usize) -> Next {
        let l = self.prog.loops[id as usize];
        let rep = self.repeat;
        let r = &mut self.s.reps[rep as usize];
        let count = r.done;
        if count < l.min {
            r.done = count + 1;
            self.s.frames.push(Frame::Count { rep, count });
            return Some((l.body, p));
        }
        self.repeat = r.prev;
        let save = self.save();
        self.s.frames.push(Frame::MinTail { rep, count, p, save });
        Some((l.after, p))
    }

    /// Starts iteration `count`, or leaves the loop. `last` is where the previous optional iteration began.
    fn possessive(&mut self, id: u32, count: u32, p: usize, last: usize) -> (u32, usize) {
        let l = self.prog.loops[id as usize];
        let kind = if count < l.min {
            Kind::PossessiveMin
        } else if (count < l.max || l.max == u32::MAX) && p != last {
            Kind::PossessiveMore
        } else {
            self.drop_rep();
            return (l.after, p);
        };
        self.push_barrier(kind, id, count, p);
        (l.body, p)
    }

    fn push_barrier(&mut self, kind: Kind, target: u32, count: u32, p: usize) {
        let saved = self.s.saved.len();
        let save = match kind {
            Kind::AssertNot => self.save(),
            _ => self.save_if(kind == Kind::PossessiveMore),
        };
        let (frames, reps) = (self.s.frames.len(), self.s.reps.len());
        self.s.barriers.push(Barrier { kind, target, count, p, save, frames, saved, reps, repeat: self.repeat });
        self.s.frames.push(Frame::Barrier);
    }

    /// The isolated body matched up to `p`: forget its choices.
    fn close_barrier(&mut self, p: usize) -> Next {
        let b = self.s.barriers.pop().expect("checked by the caller");
        self.s.frames.truncate(b.frames);
        self.s.saved.truncate(b.saved);
        self.s.reps.truncate(b.reps);
        self.repeat = b.repeat;
        match b.kind {
            Kind::Atomic => Some((b.target, p)),
            Kind::Assert => Some((b.target, b.p)),
            Kind::AssertNot => None,
            Kind::PossessiveMin => Some(self.possessive(b.target, b.count + 1, p, NONE)),
            Kind::PossessiveMore => Some(self.possessive(b.target, b.count + 1, p, b.p)),
        }
    }

    fn group_ref(&self, group: usize, fold: Fold, mut p: usize) -> Option<usize> {
        let (mut s, e) = self.group(group)?;
        if fold == Fold::None {
            let text = &self.hay[s..e];
            return self.hay[p..].starts_with(text).then_some(p + text.len());
        }
        while s < e {
            if p >= self.hay.len() {
                return None;
            }
            let ((a, a_len), (b, b_len)) = (decode(self.hay, p), decode(self.hay, s));
            if fold.lower(a) != fold.lower(b) {
                return None;
            }
            p += a_len;
            s += b_len;
        }
        Some(p)
    }
}
