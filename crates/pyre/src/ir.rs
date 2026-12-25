//! Pattern with flags resolved: the first half of `re._compiler._compile`.

use crate::ast::{At, Greed, Item, Node, Width, width};
use crate::charset::{Class, Fold, Rule};
use crate::parser::UNICODE;
use crate::{ASCII, DOTALL, Error, IGNORECASE, MULTILINE};
use std::collections::HashMap;

const TYPE_FLAGS: u32 = ASCII | UNICODE;

#[derive(Debug)]
pub enum Ir {
    Char(char),
    Class(u32),
    At(At),
    /// `2 * (group - 1)`, plus one for the end.
    Mark(u32),
    Branch(Vec<Vec<Ir>>),
    Atomic(Vec<Ir>),
    Repeat { greed: Greed, min: u32, max: u32, body: Vec<Ir> },
    /// Groups are counted from zero here.
    GroupRef { group: u32, fold: Fold },
    Cond { group: u32, yes: Vec<Ir>, no: Vec<Ir> },
    Assert { back: u32, negate: bool, body: Vec<Ir> },
    Fail,
}

impl Ir {
    /// Whether this node or one inside it satisfies `test`; the inside of a `Cond` is not searched.
    pub fn any(&self, test: fn(&Ir) -> bool) -> bool {
        test(self)
            || match self {
                Ir::Branch(alts) => alts.iter().flatten().any(|node| node.any(test)),
                Ir::Atomic(body) | Ir::Repeat { body, .. } | Ir::Assert { body, .. } => {
                    body.iter().any(|node| node.any(test))
                }
                _ => false,
            }
    }

    pub fn is_cond(&self) -> bool {
        matches!(self, Ir::Cond { .. })
    }

    /// Whether the outcome depends on what a group captured.
    pub fn reads_groups(&self) -> bool {
        matches!(self, Ir::Cond { .. } | Ir::GroupRef { .. })
    }
}

pub struct Lowerer<'a> {
    pub classes: Vec<Class>,
    index: HashMap<Rule, u32>,
    group_widths: &'a [Option<Width>],
}

fn fold_of(flags: u32) -> Fold {
    match (flags & IGNORECASE != 0, flags & UNICODE != 0) {
        (false, _) => Fold::None,
        (true, true) => Fold::Unicode,
        (true, false) => Fold::Ascii,
    }
}

fn combine(flags: u32, add: u32, del: u32) -> u32 {
    let base = if add & TYPE_FLAGS != 0 { flags & !TYPE_FLAGS } else { flags };
    (base | add) & !del
}

/// `_compile_info` compiles the opening set with the global flags even inside `(?a:...)` or `(?u:...)`,
/// so `search` skips starts that only the scoped reading of `\w`, `\d` or `\s` accepts.
pub fn misread_start(mut seq: &[Node], global: u32) -> Option<Rule> {
    let mut flags = global;
    while let Node::Sub { add, del, body, .. } = seq.first()? {
        flags = combine(flags, *add, *del);
        seq = body;
    }
    let Node::In(items) = seq.first()? else { return None };
    let fold = fold_of(flags);
    let usable = items.iter().all(|item| match *item {
        Item::Lit(c) => !fold.any_cased(c, c),
        Item::Range(lo, hi) => fold == Fold::None || hi <= 0xffff && !fold.any_cased(lo, hi),
        Item::Negate | Item::Cat(_) => true,
    });
    let differs = (flags ^ global) & UNICODE != 0;
    (usable && differs).then(|| Rule::set(items, global & UNICODE == 0, Fold::None))
}

impl<'a> Lowerer<'a> {
    pub fn new(group_widths: &'a [Option<Width>]) -> Self {
        Lowerer { classes: Vec::new(), index: HashMap::new(), group_widths }
    }

    pub fn class(&mut self, rule: Rule) -> u32 {
        if let Some(&id) = self.index.get(&rule) {
            return id;
        }
        let id = self.classes.len() as u32;
        self.classes.push(Class::new(rule.clone()));
        self.index.insert(rule, id);
        id
    }

    pub fn lower(&mut self, seq: &[Node], flags: u32) -> Result<Vec<Ir>, Error> {
        let mut out = Vec::with_capacity(seq.len());
        for node in seq {
            self.node(node, flags, &mut out)?;
        }
        Ok(out)
    }

    fn node(&mut self, node: &Node, flags: u32, out: &mut Vec<Ir>) -> Result<(), Error> {
        let fold = fold_of(flags);
        let ir = match node {
            Node::Lit(c) if fold.any_cased(*c, *c) => Ir::Class(self.class(Rule::literal(*c, false, fold))),
            // A lone surrogate never occurs in valid UTF-8.
            Node::Lit(c) => char::from_u32(*c).map_or(Ir::Fail, Ir::Char),
            Node::NotLit(c) => Ir::Class(self.class(Rule::literal(*c, true, fold))),
            Node::Any => Ir::Class(self.class(Rule::any(flags & DOTALL != 0))),
            Node::In(items) => Ir::Class(self.class(Rule::set(items, flags & UNICODE == 0, fold))),
            Node::Caret => Ir::At(if flags & MULTILINE != 0 { At::BeginningLine } else { At::Beginning }),
            Node::Dollar => Ir::At(if flags & MULTILINE != 0 { At::EndLine } else { At::End }),
            Node::At(At::Boundary) if flags & UNICODE == 0 => Ir::At(At::AsciiBoundary),
            Node::At(At::NonBoundary) if flags & UNICODE == 0 => Ir::At(At::AsciiNonBoundary),
            Node::At(at) => Ir::At(*at),
            Node::Branch(alts) => {
                Ir::Branch(alts.iter().map(|alt| self.lower(alt, flags)).collect::<Result<_, _>>()?)
            }
            Node::Sub { group, add, del, body } => {
                let mark = group.map(|g| 2 * (g as u32 - 1));
                out.extend(mark.map(Ir::Mark));
                out.extend(self.lower(body, combine(flags, *add, *del))?);
                out.extend(mark.map(|m| Ir::Mark(m + 1)));
                return Ok(());
            }
            Node::Atomic(body) => Ir::Atomic(self.lower(body, flags)?),
            Node::Repeat { greed, min, max, body } => {
                let mut body = self.lower(body, flags)?;
                if let [Ir::Char(c)] = body[..] {
                    body = vec![Ir::Class(self.class(Rule::literal(c as u32, false, Fold::None)))];
                }
                Ir::Repeat { greed: *greed, min: *min, max: *max, body }
            }
            Node::GroupRef(g) => Ir::GroupRef { group: *g as u32 - 1, fold },
            Node::Cond { group, yes, no } => Ir::Cond {
                group: *group as u32 - 1,
                yes: self.lower(yes, flags)?,
                no: self.lower(no.as_deref().unwrap_or(&[]), flags)?,
            },
            Node::Assert { behind, negate, body } => {
                let back = if *behind { self.back_width(body)? } else { 0 };
                Ir::Assert { back, negate: *negate, body: self.lower(body, flags)? }
            }
            Node::Fail => Ir::Fail,
        };
        out.push(ir);
        Ok(())
    }

    fn back_width(&self, body: &[Node]) -> Result<u32, Error> {
        let (lo, hi) = width(body, self.group_widths);
        let back = u32::try_from(lo).map_err(|_| Error { message: "looks too much behind".into() })?;
        if lo != hi {
            return Err(Error { message: "look-behind requires fixed-width pattern".into() });
        }
        Ok(back)
    }
}
