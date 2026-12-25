//! Everything that starts with `(`.

use crate::ast::{Node, Seq};
use crate::parser::{Parser, UNICODE};
use crate::token::{Tok, quote};
use crate::{ASCII, DOTALL, Error, IGNORECASE, MULTILINE, VERBOSE};

const TYPE_FLAGS: u32 = ASCII | UNICODE | 4;

fn flag(tok: Tok) -> Option<u32> {
    if tok.escaped {
        return None;
    }
    Some(match tok.c {
        'i' => IGNORECASE,
        'L' => 4,
        'm' => MULTILINE,
        's' => DOTALL,
        'x' => VERBOSE,
        'a' => ASCII,
        'u' => UNICODE,
        _ => return None,
    })
}

impl Parser {
    pub fn paren(&mut self, out: &mut Seq, verbose: &mut bool, nested: usize, first: bool) -> Result<(), Error> {
        let start = self.src.tell() - 1;
        if !self.src.eat('?')? {
            return self.group(out, start, *verbose, nested, Some(None), (0, 0));
        }
        let tok = self.required()?;
        match tok.c {
            _ if tok.escaped => {}
            'P' => return self.python_extension(out, start, *verbose, nested),
            ':' => return self.group(out, start, *verbose, nested, None, (0, 0)),
            '#' => return self.comment(start),
            '=' | '!' | '<' => return self.assertion(out, start, *verbose, nested, tok.c),
            '(' => return self.conditional(out, start, *verbose, nested),
            '>' => {
                let body = self.group_body(start, *verbose, nested)?;
                out.push(Node::Atomic(body));
                return Ok(());
            }
            _ if tok.c == '-' || flag(tok).is_some() => {
                return match self.flags(tok)? {
                    Some(flags) => self.group(out, start, *verbose, nested, None, flags),
                    None if !first || !out.is_empty() => {
                        let message = "global flags not at the start of the expression";
                        Err(self.src.error(message, self.src.tell() - start))
                    }
                    None => {
                        *verbose = self.flags & VERBOSE != 0;
                        Ok(())
                    }
                };
            }
            _ => {}
        }
        Err(self.src.error(&format!("unknown extension ?{}", tok.text()), tok.len() + 1))
    }

    fn required(&mut self) -> Result<Tok, Error> {
        self.src.get()?.ok_or_else(|| self.src.error("unexpected end of pattern", 0))
    }

    fn close_paren(&mut self, start: usize) -> Result<(), Error> {
        if self.src.eat(')')? {
            return Ok(());
        }
        Err(self.src.error("missing ), unterminated subpattern", self.src.tell() - start))
    }

    fn group_body(&mut self, start: usize, verbose: bool, nested: usize) -> Result<Seq, Error> {
        let body = self.alternation(verbose, nested + 1)?;
        self.close_paren(start)?;
        Ok(body)
    }

    /// `capture`: `None` for a non-capturing group, `Some(name)` otherwise.
    fn group(
        &mut self,
        out: &mut Seq,
        start: usize,
        verbose: bool,
        nested: usize,
        capture: Option<Option<String>>,
        (add, del): (u32, u32),
    ) -> Result<(), Error> {
        let group = match capture {
            None => None,
            Some(name) => {
                let gid = self.group_widths.len();
                self.group_widths.push(None);
                if let Some(name) = name {
                    if let Some(old) = self.names.get(&name) {
                        let message =
                            format!("redefinition of group name {} as group {gid}; was group {old}", quote(&name));
                        return Err(self.src.error(&message, name.chars().count() + 1));
                    }
                    self.names.insert(name, gid);
                }
                Some(gid)
            }
        };
        let verbose = (verbose || add & VERBOSE != 0) && del & VERBOSE == 0;
        let body = self.group_body(start, verbose, nested)?;
        if let Some(gid) = group {
            self.close_group(gid, &body);
        }
        out.push(Node::Sub { group, add, del, body });
        Ok(())
    }

    fn python_extension(&mut self, out: &mut Seq, start: usize, verbose: bool, nested: usize) -> Result<(), Error> {
        if self.src.eat('<')? {
            let name = self.src.get_until('>', "group name")?;
            self.src.check_group_name(&name)?;
            return self.group(out, start, verbose, nested, Some(Some(name)), (0, 0));
        }
        if self.src.eat('=')? {
            let name = self.src.get_until(')', "group name")?;
            self.src.check_group_name(&name)?;
            let gid = self.named(&name)?;
            if !self.is_closed(gid) {
                return Err(self.src.error("cannot refer to an open group", name.chars().count() + 1));
            }
            self.check_lookbehind_group(gid)?;
            out.push(Node::GroupRef(gid));
            return Ok(());
        }
        let tok = self.required()?;
        Err(self.src.error(&format!("unknown extension ?P{}", tok.text()), tok.len() + 2))
    }

    fn named(&self, name: &str) -> Result<usize, Error> {
        self.names.get(name).copied().ok_or_else(|| {
            self.src.error(&format!("unknown group name {}", quote(name)), name.chars().count() + 1)
        })
    }

    fn comment(&mut self, start: usize) -> Result<(), Error> {
        loop {
            match self.src.get()? {
                None => {
                    return Err(self.src.error("missing ), unterminated comment", self.src.tell() - start));
                }
                Some(tok) if tok.is(')') => return Ok(()),
                Some(_) => {}
            }
        }
    }

    fn assertion(
        &mut self,
        out: &mut Seq,
        start: usize,
        verbose: bool,
        nested: usize,
        mut kind: char,
    ) -> Result<(), Error> {
        let behind = kind == '<';
        let outer = self.lookbehind_groups;
        if behind {
            let tok = self.required()?;
            if !tok.is_in("=!") {
                return Err(self.src.error(&format!("unknown extension ?<{}", tok.text()), tok.len() + 2));
            }
            kind = tok.c;
            self.lookbehind_groups = outer.or(Some(self.group_widths.len()));
        }
        let body = self.alternation(verbose, nested + 1)?;
        self.lookbehind_groups = outer;
        self.close_paren(start)?;
        let negate = kind == '!';
        out.push(if negate && body.is_empty() { Node::Fail } else { Node::Assert { behind, negate, body } });
        Ok(())
    }

    fn conditional(&mut self, out: &mut Seq, start: usize, verbose: bool, nested: usize) -> Result<(), Error> {
        let name = self.src.get_until(')', "group name")?;
        let len = name.chars().count();
        let group = if name.bytes().all(|b| b.is_ascii_digit()) {
            let group = name.parse::<usize>().unwrap_or(usize::MAX);
            if group == 0 {
                return Err(self.src.error("bad group number", len + 1));
            }
            if group >= (u32::MAX / 2) as usize {
                let digits = name.trim_start_matches('0');
                return Err(self.src.error(&format!("invalid group reference {digits}"), len + 1));
            }
            if !self.cond_refs.iter().any(|r| r.0 == group) {
                self.cond_refs.push((group, self.src.tell() - len - 1));
            }
            group
        } else {
            self.src.check_group_name(&name)?;
            self.named(&name)?
        };
        self.check_lookbehind_group(group)?;
        let yes = self.sequence(verbose, nested + 1, false)?;
        let no = if self.src.eat('|')? {
            let no = self.sequence(verbose, nested + 1, false)?;
            if self.src.next_is('|') {
                return Err(self.src.error("conditional backref with more than two branches", 0));
            }
            Some(no)
        } else {
            None
        };
        self.close_paren(start)?;
        out.push(Node::Cond { group, yes, no });
        Ok(())
    }

    /// `_parse_flags`; `None` means the flags were global.
    fn flags(&mut self, mut tok: Tok) -> Result<Option<(u32, u32)>, Error> {
        let (mut add, mut del) = (0, 0);
        if !tok.is('-') {
            loop {
                let bit = flag(tok).expect("caller and loop check membership");
                if bit == 4 {
                    return Err(self.src.error("bad inline flags: cannot use 'L' flag with a str pattern", 0));
                }
                add |= bit;
                if bit & TYPE_FLAGS != 0 && add & TYPE_FLAGS != bit {
                    return Err(self.src.error("bad inline flags: flags 'a', 'u' and 'L' are incompatible", 0));
                }
                tok = self.flag_token("missing -, : or )", ")-:")?;
                if tok.is_in(")-:") {
                    break;
                }
            }
        }
        if tok.is(')') {
            self.flags |= add;
            return Ok(None);
        }
        if tok.is('-') {
            tok = self.flag_token("missing flag", "")?;
            loop {
                let bit = flag(tok).expect("flag_token checks membership");
                if bit & TYPE_FLAGS != 0 {
                    return Err(self.src.error("bad inline flags: cannot turn off flags 'a', 'u' and 'L'", 0));
                }
                del |= bit;
                tok = self.flag_token("missing :", ":")?;
                if tok.is(':') {
                    break;
                }
            }
        }
        if add & del != 0 {
            return Err(self.src.error("bad inline flags: flag turned on and off", 1));
        }
        Ok(Some((add, del)))
    }

    fn flag_token(&mut self, missing: &str, stops: &str) -> Result<Tok, Error> {
        let Some(tok) = self.src.get()? else {
            return Err(self.src.error(missing, 0));
        };
        if tok.is_in(stops) || flag(tok).is_some() {
            return Ok(tok);
        }
        let alpha = !tok.escaped && tok.c.is_alphabetic();
        Err(self.src.error(if alpha { "unknown flag" } else { missing }, tok.len()))
    }
}
