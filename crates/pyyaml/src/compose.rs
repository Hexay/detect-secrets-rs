//! `yaml.composer.Composer` under detect-secrets' `_compose_node_shim` and `_tag_dict_values`.

use crate::parser::{Event, Parser};
use crate::tag::Tag;
use crate::{Failure, Result, crash, recursion_error};
use std::borrow::Cow;
use std::collections::HashMap;

pub type NodeId = u32;
pub type Pair = (NodeId, NodeId);

#[derive(Debug, Clone)]
pub enum Content<'a> {
    Text(Cow<'a, str>),
    /// A scalar node whose value is the child list of a collection node.
    NodeList,
    Seq(Vec<NodeId>),
    Map(Vec<Pair>),
    /// The `{__value__, __line__, __original_key__}` mapping, expanded by `Document::pairs_mut` when needed.
    Wrapped { key: NodeId, value: NodeId, line: u32 },
}

#[derive(Debug)]
pub struct Node<'a> {
    pub tag: Tag,
    /// `__line__`
    pub line: u32,
    pub content: Content<'a>,
}

/// Deepest nesting for which `detect-secrets scan FILE` stays within Python's 1000 frames, measured to one level.
const MAX_DEPTH: usize = 325;

struct Composer<'a> {
    parser: Parser<'a>,
    nodes: Vec<Node<'a>>,
    anchors: HashMap<&'a str, NodeId>,
    depth: usize,
    has_alias: bool,
}

pub struct Composition<'a> {
    pub nodes: Vec<Node<'a>>,
    /// Absent for an empty stream.
    pub root: Option<NodeId>,
    /// Whether a sequence or another object that is not copied is shared, so the document may be recursive.
    pub has_alias: bool,
}

pub fn compose(src: &str) -> Result<Composition<'_>> {
    let mut composer = Composer {
        parser: Parser::new(src)?,
        nodes: Vec::new(),
        anchors: HashMap::new(),
        depth: 0,
        has_alias: false,
    };
    composer.parser.next_event()?;
    if matches!(composer.parser.peek_event()?, Event::StreamEnd) {
        return Ok(Composition { nodes: Vec::new(), root: None, has_alias: false });
    }
    composer.parser.next_event()?;
    let root = composer.node()?;
    composer.parser.next_event()?;
    if !matches!(composer.parser.peek_event()?, Event::StreamEnd) {
        return Err(Failure::Parsing);
    }
    Ok(Composition { nodes: composer.nodes, root: Some(root), has_alias: composer.has_alias })
}

impl<'a> Composer<'a> {
    fn add(&mut self, tag: Tag, content: Content<'a>) -> NodeId {
        self.nodes.push(Node { tag, line: 0, content });
        (self.nodes.len() - 1) as NodeId
    }

    fn node(&mut self) -> Result<NodeId> {
        if self.depth > MAX_DEPTH {
            return recursion_error();
        }
        self.depth += 1;
        let parser = &self.parser;
        let line = match parser.marks.last() {
            Some(&mark) if parser.is_inline_key => mark,
            _ => parser.scanner.reader.line,
        };
        let (id, is_shared) = self.plain_node()?;
        self.nodes[id as usize].line = line as u32 + 1;
        self.depth -= 1;
        if !self.nodes[id as usize].tag.is_map() {
            return Ok(id);
        }
        self.parser.is_inline_key = false;
        self.tag_dict_values(id, is_shared)
    }

    /// `Composer.compose_node`; also whether an alias can still refer to the node.
    fn plain_node(&mut self) -> Result<(NodeId, bool)> {
        let event = self.parser.next_event()?;
        let (props, content) = match event {
            Event::Alias(name) => {
                let id = *self.anchors.get(name).ok_or(Failure::Parsing)?;
                let node = &self.nodes[id as usize];
                self.has_alias |= !node.tag.is_map() && !matches!(node.content, Content::Text(_));
                return Ok((id, true));
            }
            Event::Scalar { props, implicit, text } => {
                let tag = match props.tag.as_deref() {
                    None | Some("!") if implicit => Tag::of_plain(&text),
                    None | Some("!") => Tag::Str,
                    Some(tag) => Tag::new(tag),
                };
                let id = self.anchored(props.anchor, tag, Content::Text(text))?;
                return Ok((id, props.anchor.is_some()));
            }
            Event::SeqStart(props) => (props, Content::Seq(Vec::new())),
            Event::MapStart(props) => (props, Content::Map(Vec::new())),
            _ => unreachable!("the parser only yields node events here"),
        };
        let is_seq = matches!(content, Content::Seq(_));
        let tag = match props.tag.as_deref() {
            None | Some("!") if is_seq => Tag::Seq,
            None | Some("!") => Tag::Map,
            Some(tag) => Tag::new(tag),
        };
        let id = self.anchored(props.anchor, tag, content)?;
        while !matches!(self.parser.peek_event()?, Event::SeqEnd | Event::MapEnd) {
            let child = self.node()?;
            let value = if is_seq { 0 } else { self.node()? };
            match &mut self.nodes[id as usize].content {
                Content::Seq(items) => items.push(child),
                Content::Map(pairs) => pairs.push((child, value)),
                _ => unreachable!("collections keep their kind"),
            }
        }
        self.parser.next_event()?;
        Ok((id, props.anchor.is_some()))
    }

    fn anchored(&mut self, anchor: Option<&'a str>, tag: Tag, content: Content<'a>) -> Result<NodeId> {
        let id = self.add(tag, content);
        if let Some(name) = anchor
            && self.anchors.insert(name, id).is_some()
        {
            return Err(Failure::Parsing);
        }
        Ok(id)
    }

    /// Returns a new node when `map` is shared, as Python always does; otherwise nobody can tell.
    fn tag_dict_values(&mut self, map: NodeId, is_shared: bool) -> Result<NodeId> {
        let node = &mut self.nodes[map as usize];
        let tag = node.tag;
        let mut pairs = match &mut node.content {
            Content::Map(pairs) if is_shared => pairs.clone(),
            Content::Map(pairs) => std::mem::take(pairs),
            Content::Seq(items) if items.is_empty() => Vec::new(),
            Content::Seq(items) => {
                let first = items[0];
                let class = match self.nodes[first as usize].content {
                    Content::Seq(_) => "SequenceNode",
                    Content::Map(_) | Content::Wrapped { .. } => "MappingNode",
                    _ => "ScalarNode",
                };
                return crash("TypeError", format!("cannot unpack non-iterable {class} object"));
            }
            Content::Text(text) if text.is_empty() => {
                return crash("AttributeError", "'ScalarNode' object has no attribute 'flow_style'");
            }
            _ => return crash("ValueError", "not enough values to unpack (expected 2, got 1)"),
        };
        for (key, value) in &mut pairs {
            let Node { tag: value_tag, line, .. } = self.nodes[*value as usize];
            if value_tag.is_text() {
                *value = self.add(tag, Content::Wrapped { key: *key, value: *value, line });
            }
        }
        if is_shared {
            return Ok(self.add(tag, Content::Map(pairs)));
        }
        self.nodes[map as usize].content = Content::Map(pairs);
        Ok(map)
    }
}
