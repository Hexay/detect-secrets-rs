//! `YAMLFileParser.__iter__`: breadth-first search for the wrapped string values.

use crate::compose::{Content, NodeId, Pair};
use crate::construct::Document;
use crate::tag::Tag;
use crate::value::Value;
use crate::{Result, crash};
use std::collections::VecDeque;

const LINE: &str = "__line__";

/// Where a `YAMLValue` field comes from.
#[derive(Debug, Clone, Copy)]
pub enum Field {
    /// The object constructed from a node.
    Object(NodeId),
    /// The raw text of a mapping key.
    KeyText(NodeId),
    /// The text of a wrapped value under its own tag.
    ValueText(NodeId),
}

#[derive(Debug)]
pub struct Entry {
    pub key: Field,
    pub value: Field,
    pub line: i64,
}

#[derive(Clone, Copy)]
enum Item {
    Node(NodeId),
    Tuple(Pair),
}

struct Search<'d, 'a> {
    document: &'d Document<'a>,
    line_count: usize,
    queue: VecDeque<Item>,
    /// Python walks shared objects again, but that only yields duplicates of entries already found.
    visited: Vec<bool>,
    entries: Vec<Entry>,
}

pub fn entries(document: &Document, root: NodeId, line_count: usize) -> Result<Vec<Entry>> {
    let visited = vec![false; document.nodes.len()];
    let mut search = Search { document, line_count, queue: VecDeque::new(), visited, entries: Vec::new() };
    search.push(root);
    while let Some(item) = search.queue.pop_front() {
        match item {
            Item::Node(id) => search.visit(id)?,
            Item::Tuple((key, value)) => {
                if search.is_line_key(key) || search.is_line_key(value) {
                    return crash("TypeError", "tuple indices must be integers or slices, not str");
                }
                search.push(key);
                search.push(value);
            }
        }
    }
    if document.has_alias && search.has_cycle(root) {
        return crash("RecursionError", "detect-secrets never finishes on this recursive document");
    }
    Ok(search.entries)
}

impl Search<'_, '_> {
    fn text(&self, id: NodeId) -> Option<&str> {
        if self.document.node(id).tag != Tag::Str {
            return None;
        }
        match self.document.value(id) {
            Ok(Value::Str(text)) => Some(text),
            _ => None,
        }
    }

    fn is_line_key(&self, id: NodeId) -> bool {
        self.text(id) == Some(LINE)
    }

    /// Queues what can lead to an entry or an error; other scalars are skipped by Python too.
    fn push(&mut self, id: NodeId) {
        let is_relevant = match self.document.node(id).tag {
            Tag::Str => self.text(id).is_some_and(|text| text.len() >= LINE.len() && text.contains(LINE)),
            Tag::Map | Tag::Seq | Tag::Set | Tag::Omap | Tag::Pairs => true,
            _ => false,
        };
        if is_relevant && !std::mem::replace(&mut self.visited[id as usize], true) {
            self.queue.push_back(Item::Node(id));
        }
    }

    fn visit(&mut self, id: NodeId) -> Result<()> {
        let document = self.document;
        let node = document.node(id);
        match (node.tag, &node.content) {
            (Tag::Str, _) => return crash("TypeError", "string indices must be integers, not 'str'"),
            (Tag::Map, &Content::Wrapped { key, value, line }) => {
                if line as usize > self.line_count {
                    return crash("IndexError", "list index out of range");
                }
                let (key, value) = (Field::KeyText(key), Field::ValueText(value));
                self.entries.push(Entry { key, value, line: line.into() });
            }
            (Tag::Map, _) => {
                let pairs = document.pairs(id);
                if let Some(&(_, line)) = pairs.iter().find(|&&(key, _)| self.is_line_key(key)) {
                    return self.yield_dict(pairs, line);
                }
                pairs.iter().for_each(|&(_, value)| self.push(value));
            }
            (Tag::Set, _) => {
                let pairs = document.pairs(id);
                if pairs.iter().any(|&(key, _)| self.is_line_key(key)) {
                    return crash("TypeError", "'set' object is not subscriptable");
                }
                pairs.iter().for_each(|&(key, _)| self.push(key));
            }
            (Tag::Omap | Tag::Pairs, Content::Seq(items)) => {
                self.queue.extend(items.iter().map(|&item| Item::Tuple(document.pairs(item)[0])));
            }
            (_, Content::Seq(items)) => {
                if items.iter().any(|&item| self.is_line_key(item)) {
                    return crash("TypeError", "list indices must be integers or slices, not str");
                }
                items.iter().for_each(|&item| self.push(item));
            }
            _ => {}
        }
        Ok(())
    }

    fn children(&self, id: NodeId) -> Vec<NodeId> {
        let document = self.document;
        let node = document.node(id);
        match (node.tag, &node.content) {
            (Tag::Map, _) => {
                let pairs = document.pairs(id);
                let is_entry = pairs.iter().any(|&(key, _)| self.is_line_key(key));
                if is_entry { Vec::new() } else { pairs.iter().map(|&(_, value)| value).collect() }
            }
            (Tag::Omap | Tag::Pairs, Content::Seq(items)) => {
                items.iter().map(|&item| document.pairs(item)[0].1).collect()
            }
            (Tag::Seq, Content::Seq(items)) => items.clone(),
            _ => Vec::new(),
        }
    }

    /// Whether the walk from `root` comes back to an object it is inside of.
    fn has_cycle(&self, root: NodeId) -> bool {
        let mut done = vec![false; self.document.nodes.len()];
        let mut open = done.clone();
        let mut stack = vec![(root, self.children(root))];
        open[root as usize] = true;
        while let Some((id, children)) = stack.last_mut() {
            match children.pop() {
                None => {
                    open[*id as usize] = false;
                    done[*id as usize] = true;
                    stack.pop();
                }
                Some(child) if open[child as usize] => return true,
                Some(child) if done[child as usize] => {}
                Some(child) => {
                    open[child as usize] = true;
                    stack.push((child, self.children(child)));
                }
            }
        }
        false
    }

    /// A dict that spells out the meta-tags itself, or got them by merging a string (`<<: text`).
    fn yield_dict(&mut self, pairs: &[Pair], line: NodeId) -> Result<()> {
        let field = |name: &str| match pairs.iter().find(|&&(key, _)| self.text(key) == Some(name)) {
            Some(&(_, value)) => Ok(Field::Object(value)),
            None => crash("KeyError", format!("'{name}'")),
        };
        let (key, value) = (field("__original_key__")?, field("__value__")?);
        let line = match self.document.value(line)? {
            Value::Bool(b) => i64::from(b),
            Value::Int(n) => match n.to_i64() {
                Some(n) if n > i64::MIN => n,
                _ => return crash("IndexError", "cannot fit 'int' into an index-sized integer"),
            },
            Value::Float { .. } => return crash("TypeError", "list indices must be integers or slices, not float"),
            other => {
                let class = other.type_name();
                return crash("TypeError", format!("unsupported operand type(s) for -: '{class}' and 'int'"));
            }
        };
        let count = self.line_count as i64;
        if !(-count..count).contains(&(line - 1)) {
            return crash("IndexError", "list index out of range");
        }
        self.entries.push(Entry { key, value, line });
        Ok(())
    }
}
