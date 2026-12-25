//! `ArgumentParser.parse_args`.

use crate::model::{Arg, ConvertError, Exit, Kind, Namespace, Nargs, Parser, Value};
use crate::nargs::{match_option, match_positionals};
use crate::option::Candidate;
use crate::repr::repr;

enum Stop {
    /// `ArgumentError`, already formatted.
    Error(String),
    Exit(Exit),
}

impl Stop {
    fn argument(arg: &Arg, message: impl std::fmt::Display) -> Self {
        Stop::Error(format!("argument {}: {message}", arg.name()))
    }

    fn print(stdout: String) -> Self {
        Stop::Exit(Exit { stdout, ..Exit::default() })
    }
}

struct Run<'p> {
    parser: &'p Parser,
    strings: &'p [String],
    pattern: Vec<u8>,
    options: Vec<Option<Vec<Candidate>>>,
    positionals: Vec<usize>,
    namespace: Namespace,
    used: Vec<bool>,
    extras: Vec<String>,
    /// Left over by a subparser; reported after this parser's own extras.
    nested_extras: Vec<String>,
}

impl Parser {
    pub fn parse_args(&self, strings: &[String]) -> Result<Namespace, Exit> {
        let (namespace, extras) = self.parse_known(strings)?;
        if extras.is_empty() {
            return Ok(namespace);
        }
        Err(self.error(&format!("unrecognized arguments: {}", extras.join(" "))))
    }

    fn error(&self, message: &str) -> Exit {
        let stderr = format!("{}{}: error: {message}\n", self.format_usage(), self.prog);
        Exit { code: 2, stdout: String::new(), stderr }
    }

    fn parse_known(&self, strings: &[String]) -> Result<(Namespace, Vec<String>), Exit> {
        let mut run = Run::new(self, strings);
        match run.execute() {
            Ok(()) => {
                run.extras.append(&mut run.nested_extras);
                Ok((run.namespace, run.extras))
            }
            Err(Stop::Error(message)) => Err(self.error(&message)),
            Err(Stop::Exit(exit)) => Err(exit),
        }
    }
}

impl<'p> Run<'p> {
    fn new(parser: &'p Parser, strings: &'p [String]) -> Self {
        let mut pattern = Vec::with_capacity(strings.len());
        let mut options = Vec::with_capacity(strings.len());
        for text in strings {
            let after_separator = pattern.contains(&b'-');
            let is_separator = !after_separator && text == "--";
            let option = if after_separator || is_separator { None } else { parser.read_option(text) };
            pattern.push(match (&option, is_separator) {
                (Some(_), _) => b'O',
                (None, true) => b'-',
                (None, false) => b'A',
            });
            options.push(option);
        }
        let stored = parser.args.iter().filter(|a| a.stores());
        Run {
            parser,
            strings,
            pattern,
            options,
            positionals: (0..parser.args.len()).filter(|&i| !parser.args[i].is_option()).collect(),
            namespace: stored.map(|a| (a.dest_key, a.default.clone())).collect(),
            used: vec![false; parser.args.len()],
            extras: Vec::new(),
            nested_extras: Vec::new(),
        }
    }

    fn execute(&mut self) -> Result<(), Stop> {
        let mut missing = self.positionals.clone();
        let mut start = 0;
        while let Some(offset) = self.pattern[start..].iter().position(|&c| c == b'O') {
            let next_option = start + offset;
            if start != next_option {
                let end = self.consume_positionals(start)?;
                if end > start {
                    start = end;
                    continue;
                }
                self.extras.extend_from_slice(&self.strings[start..next_option]);
            }
            start = self.consume_option(next_option)?;
        }
        let stop = self.consume_positionals(start)?;
        self.extras.extend_from_slice(&self.strings[stop..]);

        missing.retain(|i| self.positionals.contains(i) && self.parser.args[*i].is_required());
        if missing.is_empty() {
            return Ok(());
        }
        let names: Vec<_> = missing.iter().map(|&i| self.parser.args[i].name()).collect();
        Err(Stop::Error(format!("the following arguments are required: {}", names.join(", "))))
    }

    fn consume_positionals(&mut self, mut start: usize) -> Result<usize, Stop> {
        let parser = self.parser;
        let args: Vec<&Arg> = self.positionals.iter().map(|&i| &parser.args[i]).collect();
        let counts = match_positionals(&args, &self.pattern[start..]);
        let matched: Vec<usize> = self.positionals.drain(..counts.len()).collect();
        for (action, count) in matched.into_iter().zip(counts) {
            let mut values = self.strings[start..start + count].to_vec();
            let pattern = &self.pattern[start..start + count];
            let separator = pattern.iter().position(|&c| c == b'-');
            if let Some(i) = separator
                && (parser.args[action].nargs != Nargs::Parser || i == 0)
            {
                values.remove(i);
            }
            start += count;
            self.take(action, values)?;
        }
        Ok(start)
    }

    fn consume_option(&mut self, index: usize) -> Result<usize, Stop> {
        let mut candidates = self.options[index].take().expect("pattern marks an option here");
        if candidates.len() > 1 {
            let matches: Vec<_> = candidates.iter().map(|c| c.flag.as_str()).collect();
            let text = &self.strings[index];
            return Err(Stop::Error(format!("ambiguous option: {text} could match {}", matches.join(", "))));
        }
        let Candidate { action, mut flag, mut has_equals, mut explicit } = candidates.remove(0);
        let Some(mut action) = action else {
            self.extras.push(self.strings[index].clone());
            return Ok(index + 1);
        };
        let mut taken = Vec::new();
        let mut stop = index + 1;
        loop {
            let arg = &self.parser.args[action];
            let Some(value) = explicit.take() else {
                let count = match_option(arg, &self.pattern[stop..]).map_err(|m| Stop::argument(arg, m))?;
                taken.push((action, self.strings[stop..stop + count].to_vec()));
                stop += count;
                break;
            };
            let count = match_option(arg, b"A").map_err(|m| Stop::argument(arg, m))?;
            if count == 1 {
                taken.push((action, vec![value]));
                break;
            }
            if flag.starts_with("--") || value.is_empty() || has_equals || value.starts_with('-') {
                return Err(Stop::argument(arg, format!("ignored explicit argument {}", repr(&value))));
            }
            // `-vC x`: a flag without arguments, followed by more single-dash options.
            taken.push((action, Vec::new()));
            let rest = &value[value.chars().next().map_or(0, char::len_utf8)..];
            flag = format!("-{}", &value[..value.len() - rest.len()]);
            let Some(next) = self.parser.find_flag(&flag) else {
                self.extras.push(format!("-{value}"));
                break;
            };
            action = next;
            has_equals = rest.starts_with('=');
            explicit = (!rest.is_empty()).then(|| rest.strip_prefix('=').unwrap_or(rest).to_owned());
        }
        for (action, values) in taken {
            self.take(action, values)?;
        }
        Ok(stop)
    }

    fn take(&mut self, index: usize, strings: Vec<String>) -> Result<(), Stop> {
        let parser = self.parser;
        let arg = &parser.args[index];
        let is_given = arg.is_option() || !strings.is_empty();
        let value = convert_all(arg, &strings)?;
        if is_given {
            self.used[index] = true;
            for mutex in parser.mutexes.iter().filter(|m| m.contains(&index)) {
                if let Some(&other) = mutex.iter().find(|&&other| other != index && self.used[other]) {
                    let name = parser.args[other].name();
                    return Err(Stop::argument(arg, format!("not allowed with argument {name}")));
                }
            }
        }
        let slot = self.namespace.entry(arg.dest_key);
        match &arg.kind {
            Kind::Store => *slot.or_insert(Value::None) = value,
            Kind::StoreTrue => *slot.or_insert(Value::None) = Value::Bool(true),
            Kind::Append => match slot.or_insert(Value::None) {
                Value::List(items) => items.push(value),
                other => *other = Value::List(vec![value]),
            },
            Kind::Count => match slot.or_insert(Value::None) {
                Value::Int(n) => *n += 1,
                other => *other = Value::Int(1),
            },
            Kind::Help => return Err(Stop::print(parser.format_help())),
            Kind::Version(text) => return Err(Stop::print(Parser::format_version(text))),
            Kind::Subparsers(entries) => {
                let name = &strings[0];
                let Some(entry) = entries.iter().find(|e| e.name == name) else {
                    let names: Vec<_> = entries.iter().map(|e| e.name).collect();
                    let text = format!("invalid choice: {} (choose from {})", repr(name), names.join(", "));
                    return Err(Stop::argument(arg, text));
                };
                slot.insert_entry(Value::Str(name.clone()));
                let (nested, extras) = entry.parser.parse_known(&strings[1..]).map_err(Stop::Exit)?;
                self.namespace.extend(nested);
                self.nested_extras.extend(extras);
            }
        }
        Ok(())
    }
}

/// `_get_values`.
fn convert_all(arg: &Arg, strings: &[String]) -> Result<Value, Stop> {
    if strings.is_empty() {
        match arg.nargs {
            Nargs::Optional => return Ok(if arg.is_option() { &arg.constant } else { &arg.default }.clone()),
            Nargs::ZeroOrMore if !arg.is_option() && arg.default != Value::None => return Ok(arg.default.clone()),
            _ => {}
        }
    }
    let mut values = strings.iter().map(|s| convert(arg, s)).collect::<Result<Vec<_>, _>>()?;
    match arg.nargs {
        Nargs::One | Nargs::Optional => Ok(values.pop().expect("one string was matched")),
        _ => Ok(Value::List(values)),
    }
}

fn convert(arg: &Arg, text: &str) -> Result<Value, Stop> {
    let Some((name, function)) = arg.convert else {
        return Ok(Value::Str(text.to_owned()));
    };
    function(text).map_err(|e| match e {
        ConvertError::Message(message) => Stop::argument(arg, message),
        ConvertError::Invalid => Stop::argument(arg, format!("invalid {name} value: {}", repr(text))),
    })
}
