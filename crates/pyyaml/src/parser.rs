//! `yaml.parser.Parser`: documents and nodes.

use crate::scanner::{Scanner, Tok};
use crate::{Failure, Result};
use std::borrow::Cow;
use std::collections::HashMap;

const DEFAULT_TAGS: [(&str, &str); 2] = [("!", "!"), ("!!", "tag:yaml.org,2002:")];

#[derive(Debug, Default)]
pub struct Props<'a> {
    pub anchor: Option<&'a str>,
    pub tag: Option<Cow<'a, str>>,
}

#[derive(Debug)]
pub enum Event<'a> {
    StreamStart,
    StreamEnd,
    DocStart,
    DocEnd,
    Alias(&'a str),
    /// `implicit`: the tag may be guessed from the text.
    Scalar { props: Props<'a>, implicit: bool, text: Cow<'a, str> },
    SeqStart(Props<'a>),
    SeqEnd,
    MapStart(Props<'a>),
    MapEnd,
}

#[derive(Clone, Copy)]
pub enum State {
    StreamStart,
    ImplicitDocStart,
    DocStart,
    DocEnd,
    DocContent,
    BlockNode,
    BlockSeqFirst,
    BlockSeqEntry,
    IndentlessEntry,
    BlockMapFirst,
    BlockMapKey,
    BlockMapValue,
    FlowSeqFirst,
    FlowSeqEntry,
    FlowSeqMapKey,
    FlowSeqMapValue,
    FlowSeqMapEnd,
    FlowMapFirst,
    FlowMapKey,
    FlowMapValue,
    FlowMapEmptyValue,
}

pub struct Parser<'a> {
    pub scanner: Scanner<'a>,
    current: Option<Event<'a>>,
    pub state: Option<State>,
    pub states: Vec<State>,
    /// Start lines of the open collections.
    pub marks: Vec<usize>,
    tag_handles: HashMap<&'a str, Cow<'a, str>>,
    pub is_inline_key: bool,
}

/// `check_token(...)`
macro_rules! at {
    ($p:expr, $($pat:pat_param)|+) => { matches!($p.scanner.peek()?.tok, $($pat)|+) };
}
pub(crate) use at;

pub fn empty_scalar<'a>() -> Event<'a> {
    Event::Scalar { props: Props::default(), implicit: true, text: "".into() }
}

impl<'a> Parser<'a> {
    pub fn new(src: &'a str) -> Result<Self> {
        Ok(Self {
            scanner: Scanner::new(src)?,
            current: None,
            state: Some(State::StreamStart),
            states: Vec::new(),
            marks: Vec::new(),
            tag_handles: HashMap::new(),
            is_inline_key: false,
        })
    }

    pub fn peek_event(&mut self) -> Result<&Event<'a>> {
        if self.current.is_none() {
            let state = self.state.expect("no event is requested after the stream end");
            self.current = Some(self.step(state)?);
        }
        Ok(self.current.as_ref().expect("just filled"))
    }

    pub fn next_event(&mut self) -> Result<Event<'a>> {
        self.peek_event()?;
        Ok(self.current.take().expect("just filled"))
    }

    pub fn pop_state(&mut self) {
        self.state = self.states.pop();
    }

    /// An empty scalar when `absent`, else a node after which `then` runs.
    pub fn node_or_empty(&mut self, absent: bool, then: State, block: bool, indentless: bool) -> Result<Event<'a>> {
        if absent {
            self.state = Some(then);
            return Ok(empty_scalar());
        }
        self.states.push(then);
        self.node(block, indentless)
    }

    fn step(&mut self, state: State) -> Result<Event<'a>> {
        match state {
            State::StreamStart => {
                self.scanner.next()?;
                self.state = Some(State::ImplicitDocStart);
                Ok(Event::StreamStart)
            }
            State::ImplicitDocStart => {
                let explicit = Tok::is_document_prefix;
                if explicit(&self.scanner.peek()?.tok) || at!(self, Tok::StreamEnd) {
                    return self.document_start();
                }
                self.add_default_tags();
                self.states.push(State::DocEnd);
                self.state = Some(State::BlockNode);
                Ok(Event::DocStart)
            }
            State::DocStart => self.document_start(),
            State::DocEnd => {
                if at!(self, Tok::DocEnd) {
                    self.scanner.next()?;
                }
                self.state = Some(State::DocStart);
                Ok(Event::DocEnd)
            }
            State::DocContent => {
                let tok = &self.scanner.peek()?.tok;
                if tok.is_document_prefix() || matches!(tok, Tok::DocEnd | Tok::StreamEnd) {
                    self.pop_state();
                    return Ok(empty_scalar());
                }
                self.node(true, false)
            }
            State::BlockNode => self.node(true, false),
            _ => self.collection_step(state),
        }
    }

    fn add_default_tags(&mut self) {
        for (handle, prefix) in DEFAULT_TAGS {
            self.tag_handles.entry(handle).or_insert(Cow::Borrowed(prefix));
        }
    }

    fn document_start(&mut self) -> Result<Event<'a>> {
        while at!(self, Tok::DocEnd) {
            self.scanner.next()?;
        }
        if at!(self, Tok::StreamEnd) {
            self.scanner.next()?;
            self.state = None;
            return Ok(Event::StreamEnd);
        }
        self.tag_handles.clear();
        let mut has_version = false;
        while !at!(self, Tok::DocStart) {
            match self.scanner.next()?.tok {
                Tok::YamlDirective { major_is_one: true } if !has_version => has_version = true,
                Tok::TagDirective { handle, prefix } if !self.tag_handles.contains_key(handle) => {
                    self.tag_handles.insert(handle, prefix);
                }
                Tok::OtherDirective => {}
                _ => return Err(Failure::Parsing),
            }
        }
        self.add_default_tags();
        self.scanner.next()?;
        self.states.push(State::DocEnd);
        self.state = Some(State::DocContent);
        Ok(Event::DocStart)
    }

    fn props(&mut self) -> Result<Props<'a>> {
        let mut props = Props::default();
        loop {
            let wanted = match self.scanner.peek()?.tok {
                Tok::Anchor(_) => props.anchor.is_none(),
                Tok::Tag { .. } => props.tag.is_none(),
                _ => false,
            };
            if !wanted {
                return Ok(props);
            }
            match self.scanner.next()?.tok {
                Tok::Anchor(name) => props.anchor = Some(name),
                Tok::Tag { handle: None, suffix } => props.tag = Some(suffix),
                Tok::Tag { handle: Some(handle), suffix } => {
                    // An undefined handle is only reported once both properties are read.
                    let prefix = self.tag_handles.get(handle).cloned();
                    if prefix.is_none() && props.anchor.is_none() && at!(self, Tok::Anchor(_)) {
                        self.scanner.next()?;
                    }
                    props.tag = Some(prefix.ok_or(Failure::Parsing)? + suffix);
                }
                _ => unreachable!("only properties are wanted"),
            }
        }
    }

    pub fn node(&mut self, block: bool, indentless: bool) -> Result<Event<'a>> {
        if at!(self, Tok::Alias(_)) {
            let Tok::Alias(name) = self.scanner.next()?.tok else { unreachable!("peeked an alias") };
            self.pop_state();
            return Ok(Event::Alias(name));
        }
        let props = self.props()?;
        let no_tag = props.tag.is_none();
        let guess_tag = props.tag.as_deref().is_none_or(|t| t == "!");
        let (event, state) = match self.scanner.peek()?.tok {
            Tok::BlockEntry if indentless => (Event::SeqStart(props), State::IndentlessEntry),
            Tok::Scalar { .. } => {
                let Tok::Scalar { text, plain } = self.scanner.next()?.tok else { unreachable!("peeked a scalar") };
                self.pop_state();
                let implicit = guess_tag && (plain || !no_tag);
                return Ok(Event::Scalar { props, implicit, text });
            }
            Tok::FlowSeqStart => (Event::SeqStart(props), State::FlowSeqFirst),
            Tok::FlowMapStart => (Event::MapStart(props), State::FlowMapFirst),
            Tok::BlockSeqStart if block => (Event::SeqStart(props), State::BlockSeqFirst),
            Tok::BlockMapStart if block => (Event::MapStart(props), State::BlockMapFirst),
            _ if props.anchor.is_some() || !no_tag => {
                self.pop_state();
                return Ok(Event::Scalar { props, implicit: guess_tag, text: "".into() });
            }
            _ => return Err(Failure::Parsing),
        };
        self.state = Some(state);
        Ok(event)
    }
}

impl Tok<'_> {
    fn is_document_prefix(&self) -> bool {
        matches!(
            self,
            Tok::YamlDirective { .. } | Tok::TagDirective { .. } | Tok::OtherDirective | Tok::DocStart
        )
    }
}
