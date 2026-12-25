//! Parsed pattern, mirroring `re._parser.SubPattern`.

pub const MAXREPEAT: u32 = u32::MAX;
const MAXWIDTH: u128 = 1 << 64;

pub type Seq = Vec<Node>;
/// (min, max) width in characters.
pub type Width = (u128, u128);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cat {
    Digit,
    NotDigit,
    Space,
    NotSpace,
    Word,
    NotWord,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Negate,
    Lit(u32),
    Range(u32, u32),
    Cat(Cat),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// `^` without MULTILINE, and `\A`.
    Beginning,
    BeginningLine,
    End,
    EndLine,
    EndString,
    Boundary,
    NonBoundary,
    AsciiBoundary,
    AsciiNonBoundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Greed {
    Max,
    Min,
    Possessive,
}

#[derive(Debug, Clone)]
pub enum Node {
    Lit(u32),
    NotLit(u32),
    Any,
    In(Vec<Item>),
    /// `^`, before MULTILINE is applied.
    Caret,
    /// `$`, before MULTILINE is applied.
    Dollar,
    At(At),
    Branch(Vec<Seq>),
    Sub { group: Option<usize>, add: u32, del: u32, body: Seq },
    Atomic(Seq),
    Repeat { greed: Greed, min: u32, max: u32, body: Seq },
    GroupRef(usize),
    Cond { group: usize, yes: Seq, no: Option<Seq> },
    Assert { behind: bool, negate: bool, body: Seq },
    Fail,
}

impl Node {
    pub fn is_at(&self) -> bool {
        matches!(self, Node::Caret | Node::Dollar | Node::At(_))
    }

    /// Tuple equality in `_parse_sub`: nodes holding a `SubPattern` only equal themselves there.
    pub fn same(&self, other: &Node) -> bool {
        match (self, other) {
            (Node::Lit(a), Node::Lit(b)) | (Node::NotLit(a), Node::NotLit(b)) => a == b,
            (Node::In(a), Node::In(b)) => a == b,
            (Node::At(a), Node::At(b)) => a == b,
            (Node::GroupRef(a), Node::GroupRef(b)) => a == b,
            (Node::Any, Node::Any)
            | (Node::Caret, Node::Caret)
            | (Node::Dollar, Node::Dollar)
            | (Node::Fail, Node::Fail) => true,
            _ => false,
        }
    }
}

/// `SubPattern.getwidth`; `groups[i]` is the width of capture group `i`.
pub fn width(seq: &[Node], groups: &[Option<Width>]) -> Width {
    let (mut lo, mut hi) = (0u128, 0u128);
    for node in seq {
        let (l, h) = match node {
            Node::Lit(_) | Node::NotLit(_) | Node::Any | Node::In(_) => (1, 1),
            Node::Branch(alts) => alts
                .iter()
                .map(|alt| width(alt, groups))
                .fold((MAXWIDTH, 0), |acc, w| (acc.0.min(w.0), acc.1.max(w.1))),
            Node::Sub { body, .. } | Node::Atomic(body) => width(body, groups),
            Node::Repeat { min, max, body, .. } => {
                let (l, h) = width(body, groups);
                let hi = if *max == MAXREPEAT && h > 0 { MAXWIDTH } else { h * u128::from(*max) };
                (l * u128::from(*min), hi)
            }
            Node::GroupRef(g) => groups.get(*g).copied().flatten().unwrap_or((0, MAXWIDTH)),
            Node::Cond { yes, no, .. } => {
                let (l, h) = width(yes, groups);
                match no {
                    Some(no) => {
                        let (l2, h2) = width(no, groups);
                        (l.min(l2), h.max(h2))
                    }
                    None => (0, h),
                }
            }
            Node::Caret | Node::Dollar | Node::At(_) | Node::Assert { .. } | Node::Fail => (0, 0),
        };
        lo += l;
        hi += h;
    }
    (lo.min(MAXWIDTH), hi.min(MAXWIDTH))
}
