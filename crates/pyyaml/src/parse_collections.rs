//! `Parser` states inside block and flow collections, with detect-secrets' `_parse_flow_mapping_key_shim`.

use crate::parser::{Event, Parser, Props, State, at, empty_scalar};
use crate::scanner::Tok;
use crate::{Failure, Result};

impl<'a> Parser<'a> {
    pub fn collection_step(&mut self, state: State) -> Result<Event<'a>> {
        match state {
            State::BlockSeqFirst => {
                self.open()?;
                self.block_seq_entry()
            }
            State::BlockSeqEntry => self.block_seq_entry(),
            State::IndentlessEntry => {
                if !at!(self, Tok::BlockEntry) {
                    self.pop_state();
                    return Ok(Event::SeqEnd);
                }
                self.scanner.next()?;
                let absent = at!(self, Tok::BlockEntry | Tok::Key | Tok::Value | Tok::BlockEnd);
                self.node_or_empty(absent, State::IndentlessEntry, true, false)
            }
            State::BlockMapFirst => {
                self.open()?;
                self.block_map_key()
            }
            State::BlockMapKey => self.block_map_key(),
            State::BlockMapValue => {
                let absent = !at!(self, Tok::Value) || {
                    self.scanner.next()?;
                    at!(self, Tok::Key | Tok::Value | Tok::BlockEnd)
                };
                self.node_or_empty(absent, State::BlockMapKey, true, true)
            }
            State::FlowSeqFirst => {
                self.open()?;
                self.flow_seq_entry(true)
            }
            State::FlowSeqEntry => self.flow_seq_entry(false),
            State::FlowSeqMapKey => {
                self.scanner.next()?;
                let absent = at!(self, Tok::Value | Tok::FlowEntry | Tok::FlowSeqEnd);
                self.node_or_empty(absent, State::FlowSeqMapValue, false, false)
            }
            State::FlowSeqMapValue => {
                let absent = !at!(self, Tok::Value) || {
                    self.scanner.next()?;
                    at!(self, Tok::FlowEntry | Tok::FlowSeqEnd)
                };
                self.node_or_empty(absent, State::FlowSeqMapEnd, false, false)
            }
            State::FlowSeqMapEnd => {
                self.state = Some(State::FlowSeqEntry);
                self.scanner.peek()?;
                Ok(Event::MapEnd)
            }
            State::FlowMapFirst => {
                self.open()?;
                self.flow_map_key(true)
            }
            State::FlowMapKey => self.flow_map_key(false),
            State::FlowMapValue => {
                let absent = !at!(self, Tok::Value) || {
                    self.scanner.next()?;
                    at!(self, Tok::FlowEntry | Tok::FlowMapEnd)
                };
                self.node_or_empty(absent, State::FlowMapKey, false, false)
            }
            State::FlowMapEmptyValue => {
                self.state = Some(State::FlowMapKey);
                self.scanner.peek()?;
                Ok(empty_scalar())
            }
            _ => unreachable!("document states are handled by the caller"),
        }
    }

    fn open(&mut self) -> Result<()> {
        let line = self.scanner.next()?.line;
        self.marks.push(line);
        Ok(())
    }

    fn close(&mut self, event: Event<'a>) -> Result<Event<'a>> {
        self.scanner.next()?;
        self.pop_state();
        self.marks.pop();
        Ok(event)
    }

    fn block_seq_entry(&mut self) -> Result<Event<'a>> {
        if at!(self, Tok::BlockEntry) {
            self.scanner.next()?;
            let absent = at!(self, Tok::BlockEntry | Tok::BlockEnd);
            return self.node_or_empty(absent, State::BlockSeqEntry, true, false);
        }
        if at!(self, Tok::BlockEnd) { self.close(Event::SeqEnd) } else { Err(Failure::Parsing) }
    }

    fn block_map_key(&mut self) -> Result<Event<'a>> {
        if at!(self, Tok::Key) {
            self.scanner.next()?;
            let absent = at!(self, Tok::Key | Tok::Value | Tok::BlockEnd);
            return self.node_or_empty(absent, State::BlockMapValue, true, true);
        }
        if at!(self, Tok::BlockEnd) { self.close(Event::MapEnd) } else { Err(Failure::Parsing) }
    }

    fn separator(&mut self) -> Result<()> {
        if !at!(self, Tok::FlowEntry) {
            return Err(Failure::Parsing);
        }
        self.scanner.next()?;
        Ok(())
    }

    fn flow_seq_entry(&mut self, first: bool) -> Result<Event<'a>> {
        if !at!(self, Tok::FlowSeqEnd) {
            if !first {
                self.separator()?;
            }
            if at!(self, Tok::Key) {
                self.state = Some(State::FlowSeqMapKey);
                return Ok(Event::MapStart(Props::default()));
            }
            if !at!(self, Tok::FlowSeqEnd) {
                self.states.push(State::FlowSeqEntry);
                return self.node(false, false);
            }
        }
        self.close(Event::SeqEnd)
    }

    fn flow_map_key(&mut self, first: bool) -> Result<Event<'a>> {
        let opened_here = first && {
            let line = self.scanner.peek()?.line;
            self.marks.last() == Some(&line)
        };
        self.is_inline_key = opened_here || self.next_is_entry_then_key();
        if !at!(self, Tok::FlowMapEnd) {
            if !first {
                self.separator()?;
            }
            if at!(self, Tok::Key) {
                self.scanner.next()?;
                let absent = at!(self, Tok::Value | Tok::FlowEntry | Tok::FlowMapEnd);
                return self.node_or_empty(absent, State::FlowMapValue, false, false);
            }
            if !at!(self, Tok::FlowMapEnd) {
                self.states.push(State::FlowMapEmptyValue);
                return self.node(false, false);
            }
        }
        self.close(Event::MapEnd)
    }

    /// `_check_next_tokens_shim(FlowEntryToken, KeyToken)`: looks only at tokens already queued, and one is enough.
    fn next_is_entry_then_key(&self) -> bool {
        let tokens = &self.scanner.tokens;
        tokens.front().is_some_and(|t| t.tok == Tok::FlowEntry) && tokens.get(1).is_none_or(|t| t.tok == Tok::Key)
    }
}
