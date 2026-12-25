//! `yaml.constructor.SafeConstructor`. Nodes are checked in PyYAML's order here; `Document::value` then yields
//! the Python object behind a node without storing it.

use crate::compose::{Composition, Content, Node, NodeId, Pair};
use crate::number::{construct_float, construct_int};
use crate::tag::Tag;
use crate::timestamp::{self, Timestamp};
use crate::value::{Key, Value, decode_base64};
use crate::{Failure, Result, crash, recursion_error};
use std::collections::{HashMap, HashSet, VecDeque};

/// Beyond this many keys a mapping is checked for duplicates by hashing.
const SMALL_MAP: usize = 8;
/// Nested frames after which Python gives up; see `compose::MAX_DEPTH`.
pub const MAX_FRAMES: usize = 960;

pub struct Document<'a> {
    pub nodes: Vec<Node<'a>>,
    pub has_alias: bool,
    pub built: Vec<bool>,
    /// Text source of scalars given as `{=: text}`, fixed at construction because flattening retags `=` keys.
    scalar_sources: HashMap<NodeId, NodeId>,
    /// Items of the dicts that had duplicate keys.
    deduplicated: HashMap<NodeId, Vec<Pair>>,
}

pub fn construct(composition: Composition<'_>, root: NodeId) -> Result<Document<'_>> {
    let Composition { nodes, has_alias, .. } = composition;
    let built = vec![false; nodes.len()];
    let mut document = Document {
        nodes,
        has_alias,
        built,
        scalar_sources: HashMap::new(),
        deduplicated: HashMap::new(),
    };
    let mut generators = VecDeque::new();
    document.object(root, &mut generators)?;
    while let Some(id) = generators.pop_front() {
        document.fill(id, &mut generators)?;
    }
    Ok(document)
}

impl<'a> Document<'a> {
    pub fn node(&self, id: NodeId) -> &Node<'a> {
        &self.nodes[id as usize]
    }

    /// Items of a dict or set as constructed.
    pub fn pairs(&self, id: NodeId) -> &[Pair] {
        match (&self.node(id).content, self.deduplicated.get(&id)) {
            (_, Some(pairs)) | (Content::Map(pairs), None) => pairs,
            _ => &[],
        }
    }

    /// `construct_object`: scalars are done at once, containers are filled later.
    fn object(&mut self, id: NodeId, generators: &mut VecDeque<NodeId>) -> Result<()> {
        if std::mem::replace(&mut self.built[id as usize], true) {
            return Ok(());
        }
        let node = self.node(id);
        match node.tag {
            Tag::Map => match node.content {
                Content::Wrapped { value, .. } if self.node(value).tag == Tag::Str => {}
                _ => generators.push_back(id),
            },
            Tag::Seq | Tag::Set | Tag::Omap | Tag::Pairs => generators.push_back(id),
            Tag::Merge | Tag::Value | Tag::ForeignMap | Tag::ForeignStr | Tag::ForeignBinary | Tag::Foreign => {
                return Err(Failure::Parsing);
            }
            _ => {
                let source = self.scalar_source(id)?;
                if source != id {
                    self.scalar_sources.insert(id, source);
                }
                self.value(id)?;
            }
        }
        Ok(())
    }

    /// The second step of a two-step constructor.
    fn fill(&mut self, id: NodeId, generators: &mut VecDeque<NodeId>) -> Result<()> {
        let node = &mut self.nodes[id as usize];
        match (node.tag, &mut node.content) {
            (Tag::Map, &mut Content::Wrapped { value, .. }) => self.raw_value(value).map(drop),
            (Tag::Map | Tag::Set, Content::Map(_)) => self.fill_mapping(id, generators),
            (Tag::Seq, Content::Seq(items)) => {
                let items = std::mem::take(items);
                for &item in &items {
                    self.object(item, generators)?;
                }
                self.nodes[id as usize].content = Content::Seq(items);
                Ok(())
            }
            (Tag::Omap | Tag::Pairs, Content::Seq(items)) => {
                for item in items.clone() {
                    let Content::Map(pairs) = &self.node(item).content else { return Err(Failure::Parsing) };
                    let &[(key, value)] = pairs.as_slice() else { return Err(Failure::Parsing) };
                    self.object(key, generators)?;
                    self.object(value, generators)?;
                }
                Ok(())
            }
            _ => Err(Failure::Parsing),
        }
    }

    fn fill_mapping(&mut self, id: NodeId, generators: &mut VecDeque<NodeId>) -> Result<()> {
        self.flatten(id, 0)?;
        let Content::Map(pairs) = &mut self.nodes[id as usize].content else { unreachable!("checked by the caller") };
        let pairs = std::mem::take(pairs);
        for &(key, value) in &pairs {
            self.object(key, generators)?;
            let tag = self.node(key).tag;
            if matches!(tag, Tag::Map | Tag::Seq | Tag::Set | Tag::Omap | Tag::Pairs) {
                return Err(Failure::Parsing);
            }
            self.object(value, generators)?;
        }
        if let Some(unique) = self.without_duplicates(&pairs)? {
            self.deduplicated.insert(id, unique);
        }
        self.nodes[id as usize].content = Content::Map(pairs);
        Ok(())
    }

    /// Dict semantics: the first position of a key with its last value. `None` when all keys differ.
    fn without_duplicates(&self, pairs: &[Pair]) -> Result<Option<Vec<Pair>>> {
        let keys = pairs.iter().map(|&(key, _)| self.key(key)).collect::<Result<Vec<_>>>()?;
        let unique = if keys.len() <= SMALL_MAP {
            keys.iter().enumerate().all(|(i, key)| !keys[..i].contains(key))
        } else {
            let mut seen = HashSet::with_capacity(keys.len());
            keys.iter().all(|key| seen.insert(key))
        };
        if unique {
            return Ok(None);
        }
        let mut positions = HashMap::new();
        let mut out: Vec<Pair> = Vec::new();
        for (key, &(id, value)) in keys.iter().zip(pairs) {
            match positions.get(key) {
                Some(&at) => {
                    let pair: &mut Pair = &mut out[at];
                    pair.1 = value;
                }
                None => {
                    positions.insert(key, out.len());
                    out.push((id, value));
                }
            }
        }
        Ok(Some(out))
    }

    fn key(&self, id: NodeId) -> Result<Key<'_>> {
        self.value(id)?.key().map_err(|_| Failure::Parsing)
    }

    /// The scalar node whose value `construct_scalar` returns.
    fn scalar_source(&self, id: NodeId) -> Result<NodeId> {
        let mut at = id;
        for _ in 0..MAX_FRAMES {
            match &self.node(at).content {
                Content::Text(_) | Content::NodeList => return Ok(at),
                Content::Map(pairs) => {
                    let value = pairs.iter().find(|&&(key, _)| self.node(key).tag == Tag::Value);
                    at = value.ok_or(Failure::Parsing)?.1;
                }
                Content::Seq(_) | Content::Wrapped { .. } => return Err(Failure::Parsing),
            }
        }
        recursion_error()
    }

    pub fn value(&self, id: NodeId) -> Result<Value<'_>> {
        let node = self.node(id);
        match node.tag {
            Tag::Map => return Ok(Value::Dict),
            Tag::Set => return Ok(Value::Set),
            Tag::Seq | Tag::Omap | Tag::Pairs => return Ok(Value::List),
            Tag::Timestamp if !matches!(node.content, Content::Text(_)) => {
                return crash("TypeError", "expected string or bytes-like object, got 'list'");
            }
            _ => {}
        }
        let source = match (&node.content, self.scalar_sources.get(&id)) {
            (Content::Text(_), _) | (_, None) => id,
            (_, Some(&source)) => source,
        };
        self.scalar(id, node.tag, &self.node(source).content)
    }

    /// `value` for a text node as detect-secrets copies it: its own children do not count as `{=: text}`.
    pub fn raw_value(&self, id: NodeId) -> Result<Value<'_>> {
        let node = self.node(id);
        self.scalar(id, node.tag, &node.content)
    }

    fn scalar<'d>(&'d self, id: NodeId, tag: Tag, content: &'d Content<'a>) -> Result<Value<'d>> {
        let Content::Text(text) = content else {
            return match tag {
                Tag::Str => Ok(Value::List),
                Tag::Binary => crash("AttributeError", "'list' object has no attribute 'encode'"),
                _ => Err(Failure::Parsing),
            };
        };
        Ok(match tag {
            Tag::Str => Value::Str(text),
            Tag::Null => Value::None,
            Tag::Bool => match text.to_lowercase().as_str() {
                "yes" | "true" | "on" => Value::Bool(true),
                "no" | "false" | "off" => Value::Bool(false),
                other => return crash("KeyError", pycompat::text::repr(other)),
            },
            Tag::Int => Value::Int(construct_int(text)?),
            Tag::Float => {
                let (value, is_shared_nan) = construct_float(text)?;
                // Node 0 is the document root, which is never a key next to another one.
                Value::Float { value, nan: if is_shared_nan { 0 } else { id } }
            }
            Tag::Binary => Value::Bytes(decode_base64(text)?),
            Tag::Timestamp => match timestamp::construct(text)? {
                Timestamp::Date(date) => Value::Date(date),
                Timestamp::DateTime(time) => Value::DateTime(time),
            },
            _ => return Err(Failure::Parsing),
        })
    }
}
