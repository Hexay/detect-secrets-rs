//! `re._parser`: pattern text to `Seq`.

use crate::ast::{Greed, Item, MAXREPEAT, Node, Seq, Width, width};
use crate::token::{Tok, Tokenizer};
use crate::{ASCII, Error, VERBOSE};
use std::collections::HashMap;

pub const UNICODE: u32 = 32;
/// Deeper nesting raises `RecursionError` in CPython; the exact limit there depends on the caller's stack.
const MAX_NESTING: usize = 300;

pub struct Parser {
    pub src: Tokenizer,
    pub flags: u32,
    /// Width per group once closed; index 0 is never closed.
    pub group_widths: Vec<Option<Width>>,
    pub names: HashMap<String, usize>,
    pub lookbehind_groups: Option<usize>,
    /// First position of each numeric conditional reference.
    pub cond_refs: Vec<(usize, usize)>,
}

pub struct Parsed {
    pub seq: Seq,
    pub flags: u32,
    pub group_widths: Vec<Option<Width>>,
}

pub fn parse(pattern: &str, flags: u32) -> Result<Parsed, Error> {
    let mut p = Parser {
        src: Tokenizer::new(pattern)?,
        flags,
        group_widths: vec![None],
        names: HashMap::new(),
        lookbehind_groups: None,
        cond_refs: Vec::new(),
    };
    let seq = p.alternation(flags & VERBOSE != 0, 0)?;
    if p.flags & ASCII == 0 {
        p.flags |= UNICODE;
    } else if p.flags & UNICODE != 0 {
        return Err(Error { message: "ASCII and UNICODE flags are incompatible".into() });
    }
    if p.src.next.is_some() {
        return Err(p.src.error("unbalanced parenthesis", 0));
    }
    for &(group, pos) in &p.cond_refs {
        if group >= p.group_widths.len() {
            return Err(p.src.error_at(&format!("invalid group reference {group}"), pos));
        }
    }
    Ok(Parsed { seq, flags: p.flags, group_widths: p.group_widths })
}

impl Parser {
    pub fn is_closed(&self, group: usize) -> bool {
        self.group_widths.get(group).is_some_and(Option::is_some)
    }

    pub fn check_lookbehind_group(&self, group: usize) -> Result<(), Error> {
        let Some(limit) = self.lookbehind_groups else { return Ok(()) };
        if !self.is_closed(group) {
            return Err(self.src.error("cannot refer to an open group", 0));
        }
        if group >= limit {
            return Err(self.src.error("cannot refer to group defined in the same lookbehind subpattern", 0));
        }
        Ok(())
    }

    /// `_parse_sub`.
    pub fn alternation(&mut self, mut verbose: bool, nested: usize) -> Result<Seq, Error> {
        if nested > MAX_NESTING {
            return Err(Error { message: "maximum recursion depth exceeded".into() });
        }
        let mut items: Vec<Seq> = Vec::new();
        loop {
            let first = nested == 0 && items.is_empty();
            items.push(self.sequence(verbose, nested + 1, first)?);
            if !self.src.eat('|')? {
                break;
            }
            if nested == 0 {
                verbose = self.flags & VERBOSE != 0;
            }
        }
        if items.len() == 1 {
            return Ok(items.remove(0));
        }
        let mut out = Seq::new();
        while items.iter().all(|i| !i.is_empty() && i[0].same(&items[0][0])) {
            out.push(items[0][0].clone());
            for item in &mut items {
                item.remove(0);
            }
        }
        match as_set(&items) {
            Some(set) => out.push(Node::In(set)),
            None => out.push(Node::Branch(items)),
        }
        Ok(out)
    }

    /// `_parse`.
    pub fn sequence(&mut self, mut verbose: bool, nested: usize, first: bool) -> Result<Seq, Error> {
        let mut out = Seq::new();
        while let Some(this) = self.src.next {
            if this.is_in("|)") {
                break;
            }
            self.src.get()?;
            if verbose && this.is_in(" \t\n\r\x0b\x0c") {
                continue;
            }
            if verbose && this.is('#') {
                while self.src.get()?.is_some_and(|t| !t.is('\n')) {}
                continue;
            }
            if this.escaped {
                let node = self.escape(this)?;
                out.push(node);
                continue;
            }
            match this.c {
                '[' => {
                    let node = self.class()?;
                    out.push(node);
                }
                '*' | '+' | '?' | '{' => self.repeat(this, &mut out)?,
                '.' => out.push(Node::Any),
                '(' => self.paren(&mut out, &mut verbose, nested, first)?,
                '^' => out.push(Node::Caret),
                '$' => out.push(Node::Dollar),
                c => out.push(Node::Lit(c as u32)),
            }
        }
        // Splice in non-capturing groups that carry no flags.
        let mut flat = Seq::with_capacity(out.len());
        for node in out {
            match node {
                Node::Sub { group: None, add: 0, del: 0, body } => flat.extend(body),
                node => flat.push(node),
            }
        }
        Ok(flat)
    }

    fn class(&mut self) -> Result<Node, Error> {
        let here = self.src.tell() - 1;
        let negate = self.src.eat('^')?;
        let mut set: Vec<Item> = Vec::new();
        loop {
            let this = self.class_token(here)?;
            if this.is(']') && !set.is_empty() {
                break;
            }
            let low = self.class_item(this)?;
            if !self.src.eat('-')? {
                set.push(low);
                continue;
            }
            let that = self.class_token(here)?;
            if that.is(']') {
                set.extend([low, Item::Lit('-' as u32)]);
                break;
            }
            match (low, self.class_item(that)?) {
                (Item::Lit(lo), Item::Lit(hi)) if lo <= hi => set.push(Item::Range(lo, hi)),
                _ => {
                    let message = format!("bad character range {}-{}", this.text(), that.text());
                    return Err(self.src.error(&message, this.len() + 1 + that.len()));
                }
            }
        }
        let mut unique: Vec<Item> = Vec::new();
        for item in set {
            if !unique.contains(&item) {
                unique.push(item);
            }
        }
        if let [Item::Lit(c)] = unique[..] {
            return Ok(if negate { Node::NotLit(c) } else { Node::Lit(c) });
        }
        if negate {
            unique.insert(0, Item::Negate);
        }
        Ok(Node::In(unique))
    }

    fn class_token(&mut self, here: usize) -> Result<Tok, Error> {
        match self.src.get()? {
            Some(tok) => Ok(tok),
            None => Err(self.src.error("unterminated character set", self.src.tell() - here)),
        }
    }

    fn class_item(&mut self, tok: Tok) -> Result<Item, Error> {
        if tok.escaped { self.class_escape(tok) } else { Ok(Item::Lit(tok.c as u32)) }
    }

    fn repeat(&mut self, this: Tok, out: &mut Seq) -> Result<(), Error> {
        let here = self.src.tell();
        let (min, max) = match this.c {
            '?' => (0, 1),
            '*' => (0, MAXREPEAT),
            '+' => (1, MAXREPEAT),
            _ => match self.braces(here)? {
                Some(bounds) => bounds,
                None => {
                    out.push(Node::Lit('{' as u32));
                    return Ok(());
                }
            },
        };
        let offset = self.src.tell() - here + 1;
        match out.last() {
            None => return Err(self.src.error("nothing to repeat", offset)),
            Some(node) if node.is_at() => return Err(self.src.error("nothing to repeat", offset)),
            Some(Node::Repeat { .. }) => return Err(self.src.error("multiple repeat", offset)),
            Some(_) => {}
        }
        let greed = if self.src.eat('?')? {
            Greed::Min
        } else if self.src.eat('+')? {
            Greed::Possessive
        } else {
            Greed::Max
        };
        let body = match out.pop().expect("checked above") {
            Node::Sub { group: None, add: 0, del: 0, body } => body,
            node => vec![node],
        };
        out.push(Node::Repeat { greed, min, max, body });
        Ok(())
    }

    /// `{m,n}`; `None` means the brace is a literal.
    fn braces(&mut self, here: usize) -> Result<Option<(u32, u32)>, Error> {
        const DIGITS: &str = "0123456789";
        if self.src.next_is('}') {
            return Ok(None);
        }
        let lo = self.src.get_while(usize::MAX, DIGITS)?;
        let hi = if self.src.eat(',')? { self.src.get_while(usize::MAX, DIGITS)? } else { lo.clone() };
        if !self.src.eat('}')? {
            self.src.seek(here)?;
            return Ok(None);
        }
        let number = |text: &str, default: u32| -> Result<u32, Error> {
            if text.is_empty() {
                return Ok(default);
            }
            // CPython raises OverflowError here, which carries no position.
            text.parse::<u32>()
                .ok()
                .filter(|&n| n < MAXREPEAT)
                .ok_or_else(|| Error { message: "the repetition number is too large".into() })
        };
        let (min, max) = (number(&lo, 0)?, number(&hi, MAXREPEAT)?);
        if max < min {
            return Err(self.src.error("min repeat greater than max repeat", self.src.tell() - here));
        }
        Ok(Some((min, max)))
    }

    pub fn close_group(&mut self, group: usize, body: &Seq) {
        self.group_widths[group] = Some(width(body, &self.group_widths));
    }
}

/// Alternatives that are all single characters or plain sets collapse into one set.
fn as_set(items: &[Seq]) -> Option<Vec<Item>> {
    let mut set: Vec<Item> = Vec::new();
    for item in items {
        let members = match item.as_slice() {
            [Node::Lit(c)] => &[Item::Lit(*c)][..],
            [Node::In(av)] if av[0] != Item::Negate => av,
            _ => return None,
        };
        for m in members {
            if !set.contains(m) {
                set.push(*m);
            }
        }
    }
    Some(set)
}
