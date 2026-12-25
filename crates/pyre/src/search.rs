//! `Pattern` methods, after `SRE(search)` and the scanner loop of `sre.c`.

use crate::ast::{At, MAXREPEAT, width};
use crate::charset::Class;
use crate::first::{First, first_seq, required};
use crate::ir::{Ir, Lowerer, misread_start};
use crate::prefix::Prefilter;
use crate::program::Program;
use crate::state::{Matcher, NO_REP, Scratch};
use crate::utf8::{back, char_len};
use crate::{Captures, Error, parser};
use std::cell::RefCell;

/// Frames kept between searches; one pathological line should not pin its memory for good.
const KEPT_FRAMES: usize = 1 << 16;

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::default();
}

pub struct Regex {
    pattern: String,
    groups: usize,
    prog: Program,
    /// Bytes a match can start with, unless it can be empty.
    first: Option<[bool; 256]>,
    /// The only byte in `first`.
    first_byte: Option<u8>,
    prefilter: Option<Prefilter>,
    /// Class of an unlimited repeat that opens the pattern.
    opening_run: Option<u32>,
    /// Extra condition on the first character, for `search` but not `match`.
    misread_start: Option<Class>,
    /// Starts with `\A` or a non-MULTILINE `^`.
    anchored: bool,
    /// In characters.
    min_width: usize,
    required: Option<Vec<String>>,
    /// Sole entry of `required`, unless the search for a start looks for it anyway.
    must_contain: Option<String>,
}

impl Regex {
    pub fn new(pattern: &str, flags: u32) -> Result<Self, Error> {
        let parsed = parser::parse(pattern, flags)?;
        let mut lowerer = Lowerer::new(&parsed.group_widths);
        let ir = lowerer.lower(&parsed.seq, parsed.flags)?;
        let classes = lowerer.classes;
        let first = first_seq(&ir, &First::END, &classes);
        let prefilter = Prefilter::new(&ir, &first, &classes);
        let first = Some(first).filter(|f| !f.empty).map(|f| f.bytes);
        let first_byte = first.and_then(|f| {
            let mut bytes = (0..=255u8).filter(|&b| f[usize::from(b)]);
            bytes.next().filter(|_| bytes.next().is_none())
        });
        let start = ir.iter().find(|node| !matches!(node, Ir::Mark(_)));
        let opening_run = match start {
            Some(Ir::Repeat { max: MAXREPEAT, body, .. }) if !ir.iter().any(|node| node.any(Ir::reads_groups)) => match body[..] {
                [Ir::Class(id)] => Some(id),
                _ => None,
            },
            _ => None,
        };
        let required = required(&ir);
        Ok(Regex {
            pattern: pattern.to_owned(),
            groups: parsed.group_widths.len() - 1,
            first,
            first_byte,
            prefilter,
            opening_run,
            misread_start: misread_start(&parsed.seq, parsed.flags).map(Class::new),
            anchored: matches!(start, Some(Ir::At(At::Beginning))),
            min_width: usize::try_from(width(&parsed.seq, &parsed.group_widths).0).unwrap_or(usize::MAX),
            must_contain: required.as_ref().and_then(|r| sole_literal(r, &ir)),
            required,
            prog: Program::build(&ir, classes),
        })
    }

    /// Source text, as `Pattern.pattern`.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// Number of capture groups, excluding group 0.
    pub fn groups(&self) -> usize {
        self.groups
    }

    /// Bytes a match can start with; `None` when a match may be empty.
    pub fn first_bytes(&self) -> Option<&[bool; 256]> {
        self.first.as_ref()
    }

    /// Every match contains at least one of these; `None` when no such set is known.
    pub fn required_literals(&self) -> Option<&[String]> {
        self.required.as_deref()
    }

    pub fn search(&self, hay: &str) -> Option<Captures> {
        if self.lacks_literal(hay) {
            return None;
        }
        self.with_matcher(hay, |m| self.find_from(m, 0).map(|end| self.captures(m, end)))
    }

    pub fn is_match(&self, hay: &str) -> bool {
        !self.lacks_literal(hay) && self.with_matcher(hay, |m| self.find_from(m, 0).is_some())
    }

    /// `Pattern.search(hay, 0, endpos)`, with `endpos` as a byte offset: `$`, `\b` and lookarounds see the end there.
    pub fn is_match_to(&self, hay: &str, endpos: usize) -> bool {
        self.is_match(&hay[..endpos])
    }

    /// `Pattern.match`: anchored at the start only.
    pub fn match_start(&self, hay: &str) -> Option<Captures> {
        self.with_matcher(hay, |m| {
            self.last_start(m.hay)?;
            m.run(0).map(|end| self.captures(m, end))
        })
    }

    /// Successive matches as `finditer` yields them, including its empty-match rules.
    pub fn find_iter(&self, hay: &str) -> Vec<Captures> {
        if self.lacks_literal(hay) {
            return Vec::new();
        }
        self.with_matcher(hay, |m| {
            let mut out = Vec::new();
            let mut from = 0;
            while let Some(end) = self.find_from(m, from) {
                out.push(self.captures(m, end));
                m.must_advance = end == m.start;
                from = end;
            }
            out
        })
    }

    fn lacks_literal(&self, hay: &str) -> bool {
        self.must_contain.as_ref().is_some_and(|literal| !hay.contains(literal.as_str()))
    }

    fn with_matcher<R>(&self, hay: &str, f: impl FnOnce(&mut Matcher<'_>) -> R) -> R {
        SCRATCH.with_borrow_mut(|s| {
            if s.marks.len() < 2 * self.groups {
                s.marks.resize(2 * self.groups, 0);
            }
            let hay = hay.as_bytes();
            let mut m =
                Matcher { prog: &self.prog, hay, s, marks: 0, repeat: NO_REP, start: 0, must_advance: false };
            let out = f(&mut m);
            if s.frames.capacity() > KEPT_FRAMES {
                *s = Scratch::default();
            }
            out
        })
    }

    fn captures(&self, m: &Matcher<'_>, end: usize) -> Captures {
        let mut spans = Vec::with_capacity(self.groups + 1);
        spans.push(Some((m.start, end)));
        spans.extend((0..self.groups).map(|g| m.group(g)));
        Captures(spans)
    }

    /// Last position with `min_width` characters after it.
    fn last_start(&self, hay: &[u8]) -> Option<usize> {
        if self.min_width > hay.len() {
            return None;
        }
        back(hay, hay.len(), self.min_width as u32)
    }

    /// End of the leftmost match at or after `from`; its start is left in `m.start`.
    fn find_from(&self, m: &mut Matcher<'_>, from: usize) -> Option<usize> {
        let last = self.last_start(m.hay)?;
        if self.anchored {
            return if from == 0 { m.run(0) } else { None };
        }
        let mut p = from;
        while p <= last {
            p = self.next_start(m.hay, p, last)?;
            let skipped = self.misread_start.as_ref().is_some_and(|class| class.step(m.hay, p).is_none());
            if !skipped && let Some(end) = m.run(p) {
                return Some(end);
            }
            m.must_advance = false;
            if let Some(id) = self.opening_run {
                // Starting later in the same run leaves only tails that have just failed.
                p = self.prog.classes[id as usize].run(m.hay, p);
            }
            p += m.hay.get(p).map_or(1, |&b| char_len(b));
        }
        None
    }

    fn next_start(&self, hay: &[u8], p: usize, last: usize) -> Option<usize> {
        if let Some(prefilter) = &self.prefilter {
            return prefilter.find(hay, p, last);
        }
        let Some(first) = &self.first else { return Some(p) };
        let window = &hay[p..hay.len().min(last + 1)];
        let skip = match self.first_byte {
            Some(b) => window.iter().position(|&x| x == b),
            None => window.iter().position(|&x| first[usize::from(x)]),
        };
        skip.map(|n| p + n)
    }
}

fn sole_literal(required: &[String], ir: &[Ir]) -> Option<String> {
    let [literal] = required else { return None };
    let opening = ir.iter().map_while(|node| if let Ir::Char(c) = node { Some(*c) } else { None });
    (literal.len() > 1 && !opening.eq(literal.chars())).then(|| literal.clone())
}
