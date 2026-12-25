//! Merge keys: `SafeConstructor.flatten_mapping`.

use crate::compose::{Content, Node, NodeId};
use crate::construct::{Document, MAX_FRAMES};
use crate::tag::Tag;
use crate::{Failure, Result, crash, recursion_error};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

impl<'a> Document<'a> {
    fn is_mapping(&self, id: NodeId) -> bool {
        matches!(self.node(id).content, Content::Map(_) | Content::Wrapped { .. })
    }

    /// `flatten_mapping`
    pub fn flatten(&mut self, id: NodeId, depth: usize) -> Result<()> {
        if depth * 2 > MAX_FRAMES {
            return recursion_error();
        }
        let Content::Map(pairs) = &mut self.nodes[id as usize].content else { return Ok(()) };
        let mut pairs = std::mem::take(pairs);
        let mut has_merge = false;
        for &(key, _) in &pairs {
            let tag = &mut self.nodes[key as usize].tag;
            match tag {
                Tag::Value => *tag = Tag::Str,
                Tag::Merge => has_merge = true,
                _ => {}
            }
        }
        if !has_merge {
            self.nodes[id as usize].content = Content::Map(pairs);
            return Ok(());
        }
        let mut positions = HashMap::new();
        let mut merged_nodes = Vec::new();
        for &(key, value) in &pairs {
            if self.node(key).tag != Tag::Merge {
                continue;
            }
            let Content::Text(text) = &self.node(key).content else {
                return crash("TypeError", "cannot use 'list' as a dict key (unhashable type: 'list')");
            };
            match positions.entry(text.as_ref()) {
                Entry::Occupied(at) => merged_nodes[*at.get()] = value,
                Entry::Vacant(at) => {
                    at.insert(merged_nodes.len());
                    merged_nodes.push(value);
                }
            }
        }
        pairs.retain(|&(key, _)| self.node(key).tag != Tag::Merge);
        self.nodes[id as usize].content = Content::Map(pairs);

        let mut merge = Vec::new();
        let mut seen = HashSet::new();
        for value in merged_nodes {
            let sources = match &self.node(value).content {
                Content::Seq(items) => items.iter().rev().copied().collect(),
                _ => vec![value],
            };
            for source in sources {
                if !self.is_mapping(source) {
                    return Err(Failure::Parsing);
                }
                self.expand(source);
                self.flatten(source, depth + 1)?;
                let Content::Map(items) = &self.node(source).content else { unreachable!("just expanded") };
                merge.extend(items.iter().filter(|(key, _)| seen.insert(*key)));
            }
        }
        let Content::Map(pairs) = &mut self.nodes[id as usize].content else { unreachable!("stored above") };
        merge.append(pairs);
        *pairs = merge;
        Ok(())
    }

    fn add(&mut self, tag: Tag, content: Content<'a>) -> NodeId {
        self.nodes.push(Node { tag, line: 0, content });
        self.built.push(false);
        (self.nodes.len() - 1) as NodeId
    }

    /// Turns a wrapped value into the mapping node it stands for.
    fn expand(&mut self, id: NodeId) {
        let Content::Wrapped { key, value, line } = self.node(id).content else { return };
        let scalar = |content: &Content<'a>| match content {
            Content::Text(text) => Content::Text(text.clone()),
            _ => Content::NodeList,
        };
        let fields = [
            ("__value__", self.node(value).tag, scalar(&self.node(value).content)),
            ("__line__", Tag::Int, Content::Text(line.to_string().into())),
            ("__original_key__", Tag::Str, scalar(&self.node(key).content)),
        ];
        let pairs = fields.map(|(name, tag, content)| {
            (self.add(Tag::Str, Content::Text(name.into())), self.add(tag, content))
        });
        self.nodes[id as usize].content = Content::Map(pairs.to_vec());
    }
}
