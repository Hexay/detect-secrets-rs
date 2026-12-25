//! Backtracking state. Each `Frame` is what one suspended context of `sre_lib.h` does when its jump fails.

use crate::program::{Program, Single};
use crate::utf8::step_back;

pub const NONE: usize = usize::MAX;
pub const NO_REP: u32 = u32::MAX;

/// `LASTMARK_SAVE`, plus `MARK_PUSH` when `pushed`.
#[derive(Clone, Copy)]
pub struct Save {
    marks: u32,
    pushed: bool,
}

pub enum Frame {
    /// `alt` is known to be viable; `end` when only the marks are left to restore.
    Branch { alt: u32, end: u32, p: usize, save: Save },
    /// Bits of the untried alternatives.
    Switch { start: u32, rest: u64, p: usize, save: Save },
    MaxOne { single: u32, after: u32, lo: usize, p: usize, save: Save },
    MinOne { single: u32, after: u32, count: u32, p: usize, save: Save },
    Repeat,
    Count { rep: u32, count: u32 },
    MaxBody { rep: u32, count: u32, p: usize, last: usize, save: Save },
    Tail { rep: u32 },
    MinTail { rep: u32, count: u32, p: usize, save: Save },
    MinBody { rep: u32, count: u32, last: usize },
    Barrier,
}

/// `SRE_REPEAT`.
pub struct Rep {
    pub id: u32,
    /// Iterations started, i.e. `count + 1`.
    pub done: u32,
    pub prev: u32,
    pub last: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Atomic,
    Assert,
    AssertNot,
    PossessiveMin,
    PossessiveMore,
}

/// A body that is matched on its own (`DO_JUMP0`), and the stack heights to cut back to afterwards.
pub struct Barrier {
    pub kind: Kind,
    /// Where to continue, or the loop of a possessive repeat.
    pub target: u32,
    pub count: u32,
    pub p: usize,
    pub save: Save,
    pub frames: usize,
    pub saved: usize,
    pub reps: usize,
    pub repeat: u32,
}

#[derive(Default)]
pub struct Scratch {
    pub frames: Vec<Frame>,
    pub barriers: Vec<Barrier>,
    pub reps: Vec<Rep>,
    pub marks: Vec<usize>,
    pub saved: Vec<usize>,
}

pub struct Matcher<'a> {
    pub prog: &'a Program,
    pub hay: &'a [u8],
    pub s: &'a mut Scratch,
    /// `lastmark + 1`: marks from here on are unset, whatever they hold.
    pub marks: usize,
    pub repeat: u32,
    pub start: usize,
    pub must_advance: bool,
}

impl Matcher<'_> {
    pub fn save(&mut self) -> Save {
        self.save_if(self.repeat != NO_REP)
    }

    pub fn save_if(&mut self, wanted: bool) -> Save {
        let pushed = wanted && self.marks > 0;
        if pushed {
            self.s.saved.extend_from_slice(&self.s.marks[..self.marks]);
        }
        Save { marks: self.marks as u32, pushed }
    }

    pub fn restore(&mut self, save: Save, keep: bool) {
        self.marks = save.marks as usize;
        if save.pushed {
            let base = self.s.saved.len() - self.marks;
            self.s.marks[..self.marks].copy_from_slice(&self.s.saved[base..]);
            if !keep {
                self.s.saved.truncate(base);
            }
        }
    }

    pub fn set_mark(&mut self, i: usize, p: usize) {
        if i >= self.marks {
            self.s.marks[self.marks..i].fill(NONE);
            self.marks = i + 1;
        }
        self.s.marks[i] = p;
    }

    /// Span of a zero-based group.
    pub fn group(&self, group: usize) -> Option<(usize, usize)> {
        let i = 2 * group;
        if i + 1 >= self.marks {
            return None;
        }
        let (s, e) = (self.s.marks[i], self.s.marks[i + 1]);
        (s != NONE && e != NONE && s <= e).then_some((s, e))
    }

    #[inline(always)]
    pub fn allows(&self, first: u32, p: usize) -> bool {
        match self.prog.firsts.get(first as usize) {
            Some(table) => self.hay.get(p).is_some_and(|&b| table[usize::from(b)]),
            None => true,
        }
    }

    pub fn next_alt(&self, from: u32, end: u32, p: usize) -> Option<u32> {
        (from..end).find(|&i| self.allows(self.prog.alts[i as usize].first, p))
    }

    /// Undoes work up to the latest untried choice; `None` when there is none left.
    pub fn backtrack(&mut self) -> Option<(u32, usize)> {
        loop {
            match self.s.frames.pop()? {
                Frame::Branch { alt, end, p, save } => {
                    if alt == end {
                        self.restore(save, false);
                        continue;
                    }
                    let next = self.next_alt(alt + 1, end, p).or(self.prog.exact.then_some(end));
                    self.restore(save, next.is_some());
                    if let Some(alt) = next {
                        self.s.frames.push(Frame::Branch { alt, end, p, save });
                    }
                    return Some((self.prog.alts[alt as usize].pc, p));
                }
                Frame::Switch { start, rest, p, save } => {
                    let alt = start + rest.trailing_zeros();
                    let rest = rest & (rest - 1);
                    self.restore(save, rest != 0);
                    if rest != 0 {
                        self.s.frames.push(Frame::Switch { start, rest, p, save });
                    }
                    return Some((self.prog.alts[alt as usize].pc, p));
                }
                Frame::MaxOne { single, after, lo, p, save } => {
                    let found = self.give_back(&self.prog.singles[single as usize], lo, p);
                    let more = found.is_some_and(|p| p > lo || self.prog.exact);
                    self.restore(save, more);
                    let Some(p) = found else { continue };
                    if more {
                        self.s.frames.push(Frame::MaxOne { single, after, lo, p, save });
                    }
                    return Some((after, p));
                }
                Frame::MinOne { single, after, count, p, save } => {
                    let found = self.take_more(&self.prog.singles[single as usize], count, p);
                    self.restore(save, found.is_some());
                    let Some((p, count)) = found else { continue };
                    self.s.frames.push(Frame::MinOne { single, after, count, p, save });
                    return Some((after, p));
                }
                Frame::Repeat => self.drop_rep(),
                Frame::Count { rep, count } => self.s.reps[rep as usize].done = count,
                Frame::MaxBody { rep, count, p, last, save } => {
                    self.restore(save, false);
                    let r = &mut self.s.reps[rep as usize];
                    (r.last, r.done) = (last, count);
                    return Some((self.leave_loop(rep), p));
                }
                Frame::Tail { rep } => self.repeat = rep,
                Frame::MinTail { rep, count, p, save } => {
                    self.repeat = rep;
                    self.restore(save, false);
                    let r = &mut self.s.reps[rep as usize];
                    let l = self.prog.loops[r.id as usize];
                    if count >= l.max && l.max != u32::MAX || p == r.last {
                        continue;
                    }
                    let last = std::mem::replace(&mut r.last, p);
                    r.done = count + 1;
                    self.s.frames.push(Frame::MinBody { rep, count, last });
                    return Some((l.body, p));
                }
                Frame::MinBody { rep, count, last } => {
                    let r = &mut self.s.reps[rep as usize];
                    (r.last, r.done) = (last, count);
                }
                Frame::Barrier => {
                    let b = self.s.barriers.pop().expect("one per frame");
                    match b.kind {
                        Kind::Atomic | Kind::Assert => {}
                        Kind::PossessiveMin => self.drop_rep(),
                        Kind::AssertNot => {
                            self.restore(b.save, false);
                            return Some((b.target, b.p));
                        }
                        Kind::PossessiveMore => {
                            self.restore(b.save, false);
                            self.drop_rep();
                            return Some((self.prog.loops[b.target as usize].after, b.p));
                        }
                    }
                }
            }
        }
    }

    /// Runs what follows the loop, outside of it.
    pub fn leave_loop(&mut self, rep: u32) -> u32 {
        let r = &self.s.reps[rep as usize];
        self.repeat = r.prev;
        self.s.frames.push(Frame::Tail { rep });
        self.prog.loops[r.id as usize].after
    }

    pub fn drop_rep(&mut self) {
        self.repeat = self.s.reps.pop().expect("one per frame").prev;
    }

    /// Next shorter length worth trying.
    fn give_back(&self, single: &Single, lo: usize, mut p: usize) -> Option<usize> {
        let Some(table) = self.prog.firsts.get(single.tail as usize) else {
            return (p > lo).then(|| step_back(self.hay, p));
        };
        while p > lo {
            p -= 1;
            // Continuation bytes are never in the table.
            if table[usize::from(self.hay[p])] {
                return Some(p);
            }
        }
        None
    }

    /// Next greater length worth trying.
    fn take_more(&self, single: &Single, mut count: u32, mut p: usize) -> Option<(usize, u32)> {
        let class = &self.prog.classes[single.class as usize];
        while count < single.max {
            p += class.step(self.hay, p)?;
            // An unlimited repeat must not reach the limit by counting.
            count += u32::from(single.max != u32::MAX);
            if self.allows(single.tail, p) {
                return Some((p, count));
            }
        }
        None
    }
}
