//! Parser and argument definitions.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Value>),
}

pub type Namespace = BTreeMap<&'static str, Value>;

/// What `sys.exit` would do, with the text already printed by then.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exit {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub enum ConvertError {
    /// `ArgumentTypeError(message)`.
    Message(String),
    /// `ValueError` or `TypeError`: reported as `invalid <type> value`.
    Invalid,
}

pub(crate) type Convert = fn(&str) -> Result<Value, ConvertError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Nargs {
    One,
    Exact(usize),
    Optional,
    ZeroOrMore,
    OneOrMore,
    Parser,
}

pub(crate) struct Subparser {
    pub name: &'static str,
    pub pseudo: Arg,
    pub parser: Parser,
}

pub(crate) enum Kind {
    Store,
    StoreTrue,
    Append,
    Count,
    Help,
    Version(&'static str),
    Subparsers(Vec<Subparser>),
}

pub struct Arg {
    pub(crate) flags: &'static [&'static str],
    pub(crate) dest: String,
    pub(crate) dest_key: &'static str,
    pub(crate) kind: Kind,
    pub(crate) nargs: Nargs,
    pub(crate) constant: Value,
    pub(crate) default: Value,
    pub(crate) convert: Option<(&'static str, Convert)>,
    pub(crate) help: Option<&'static str>,
    pub(crate) metavar: Option<&'static str>,
}

impl Arg {
    fn new(flags: &'static [&'static str], dest: &'static str) -> Self {
        Arg {
            flags,
            dest: dest.to_owned(),
            dest_key: dest,
            kind: Kind::Store,
            nargs: Nargs::One,
            constant: Value::None,
            default: Value::None,
            convert: None,
            help: None,
            metavar: None,
        }
    }

    pub fn option(flags: &'static [&'static str], dest: &'static str) -> Self {
        Self::new(flags, dest)
    }

    pub fn positional(dest: &'static str) -> Self {
        Self::new(&[], dest)
    }

    fn flag(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self.nargs = Nargs::Exact(0);
        self
    }

    pub fn store_true(mut self) -> Self {
        self.default = Value::Bool(false);
        self.flag(Kind::StoreTrue)
    }

    pub fn count(self) -> Self {
        self.flag(Kind::Count)
    }

    pub fn version(self, text: &'static str) -> Self {
        self.flag(Kind::Version(text))
    }

    pub fn append(mut self) -> Self {
        self.kind = Kind::Append;
        self
    }

    /// `nargs=n`, which yields a list even for 1.
    pub fn exactly(mut self, n: usize) -> Self {
        self.nargs = Nargs::Exact(n);
        self
    }

    /// `nargs='?'`; `constant` is the value of a bare option.
    pub fn optional(mut self, constant: Value) -> Self {
        self.nargs = Nargs::Optional;
        self.constant = constant;
        self
    }

    pub fn zero_or_more(mut self) -> Self {
        self.nargs = Nargs::ZeroOrMore;
        self
    }

    pub fn one_or_more(mut self) -> Self {
        self.nargs = Nargs::OneOrMore;
        self
    }

    /// `name` is the callable's `__name__`, shown in `invalid <name> value`.
    pub fn convert(mut self, name: &'static str, convert: Convert) -> Self {
        self.convert = Some((name, convert));
        self
    }

    pub fn default(mut self, value: Value) -> Self {
        self.default = value;
        self
    }

    pub fn help(mut self, help: &'static str) -> Self {
        self.help = Some(help);
        self
    }

    pub fn metavar(mut self, metavar: &'static str) -> Self {
        self.metavar = Some(metavar);
        self
    }

    pub(crate) fn is_option(&self) -> bool {
        !self.flags.is_empty()
    }

    pub(crate) fn is_required(&self) -> bool {
        !self.is_option() && matches!(self.nargs, Nargs::One | Nargs::Exact(_) | Nargs::OneOrMore)
    }

    /// `_get_action_name`.
    pub(crate) fn name(&self) -> String {
        if self.is_option() {
            return self.flags.join("/");
        }
        self.metavar.unwrap_or(&self.dest).to_owned()
    }
}

#[derive(Clone, Copy)]
pub struct GroupId(usize);

#[derive(Clone, Copy)]
pub struct MutexId(usize);

pub(crate) struct Group {
    pub title: &'static str,
    pub description: Option<&'static str>,
    pub members: Vec<usize>,
}

pub struct Parser {
    pub(crate) prog: String,
    pub(crate) description: Option<&'static str>,
    pub(crate) args: Vec<Arg>,
    pub(crate) groups: Vec<Group>,
    pub(crate) mutexes: Vec<Vec<usize>>,
}

impl Parser {
    pub const POSITIONALS: GroupId = GroupId(0);
    pub const OPTIONS: GroupId = GroupId(1);

    pub fn new(prog: impl Into<String>, description: Option<&'static str>) -> Self {
        let mut parser =
            Parser { prog: prog.into(), description, args: Vec::new(), groups: Vec::new(), mutexes: Vec::new() };
        parser.group("positional arguments", None);
        parser.group("options", None);
        let help = Arg::option(&["-h", "--help"], "help").flag(Kind::Help);
        parser.add(help.help("show this help message and exit"));
        parser
    }

    pub fn group(&mut self, title: &'static str, description: Option<&'static str>) -> GroupId {
        self.groups.push(Group { title, description, members: Vec::new() });
        GroupId(self.groups.len() - 1)
    }

    /// `add_mutually_exclusive_group()`, not required.
    pub fn mutex(&mut self) -> MutexId {
        self.mutexes.push(Vec::new());
        MutexId(self.mutexes.len() - 1)
    }

    pub fn add(&mut self, arg: Arg) {
        let group = if arg.is_option() { Self::OPTIONS } else { Self::POSITIONALS };
        self.add_to(group, arg);
    }

    pub fn add_to(&mut self, group: GroupId, arg: Arg) {
        self.groups[group.0].members.push(self.args.len());
        self.args.push(arg);
    }

    pub fn add_exclusive(&mut self, group: GroupId, mutex: MutexId, arg: Arg) {
        self.mutexes[mutex.0].push(self.args.len());
        self.add_to(group, arg);
    }

    /// `add_subparsers(dest=dest)` with one `add_parser(name, help=help)` per entry.
    pub fn subparsers(&mut self, dest: &'static str, entries: Vec<(&'static str, &'static str, Parser)>) {
        let mut arg = Arg::positional(dest);
        arg.nargs = Nargs::Parser;
        let entries = entries.into_iter().map(|(name, help, parser)| Subparser {
            name,
            pseudo: Arg::positional(name).help(help),
            parser,
        });
        arg.kind = Kind::Subparsers(entries.collect());
        self.add(arg);
    }
}

impl Arg {
    /// Whether the destination is stored at all (`help` and `version` suppress theirs).
    pub(crate) fn stores(&self) -> bool {
        !matches!(self.kind, Kind::Help | Kind::Version(_))
    }

    /// Metavar shown in usage and help.
    pub(crate) fn label(&self) -> String {
        if let Some(metavar) = self.metavar {
            return metavar.to_owned();
        }
        match &self.kind {
            Kind::Subparsers(entries) => {
                format!("{{{}}}", entries.iter().map(|e| e.name).collect::<Vec<_>>().join(","))
            }
            _ if self.is_option() => self.dest.to_uppercase(),
            _ => self.dest.clone(),
        }
    }
}
