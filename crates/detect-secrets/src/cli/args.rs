//! Typed command-line arguments, before upstream's post-processors run.

use super::spec::{self, Extras};
use pyargparse::{Exit, Namespace, Parser, Value};
use pycompat::path::basename;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Console,
    Hook,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Scan,
    Audit,
}

/// `scan --string [STRING]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum StringArg {
    #[default]
    None,
    Stdin,
    Value(String),
}

/// Fields carry the names of the Python namespace. Ones the chosen program or action lacks stay at their default.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args {
    pub verbose: i64,
    /// Empty when `-C` was not given.
    pub custom_root: String,
    pub num_cores: Option<i64>,
    pub action: Option<Action>,

    pub string: StringArg,
    pub only_allowlisted: bool,
    pub path: Vec<String>,
    pub all_files: bool,
    pub baseline: Option<String>,
    pub force_use_all_plugins: bool,
    pub slim: bool,

    pub list_all_plugins: bool,
    pub plugin: Vec<String>,
    pub base64_limit: Option<f64>,
    pub hex_limit: Option<f64>,
    pub disable_plugin: Vec<String>,

    pub no_verify: bool,
    pub only_verified: bool,
    pub exclude_lines: Vec<String>,
    pub exclude_files: Vec<String>,
    pub exclude_secrets: Vec<String>,
    pub word_list_file: Option<String>,
    pub gibberish_model_file: Option<String>,
    pub gibberish_limit: Option<f64>,
    pub filter: Vec<String>,
    pub disable_filter: Vec<String>,

    /// `audit` positionals.
    pub filename: Vec<String>,
    pub diff: bool,
    pub stats: bool,
    pub report: bool,
    pub only_real: bool,
    pub only_false: bool,
    /// `audit --json` or `detect-secrets-hook --json`.
    pub json: bool,

    /// Hook positionals.
    pub filenames: Vec<String>,
}

pub enum Outcome {
    Args(Box<Args>),
    Exit(Exit),
}

fn parser(program: Program, argv0: &str, extras: Extras) -> Parser {
    match program {
        Program::Console => spec::console_parser(basename(argv0), extras),
        Program::Hook => spec::hook_parser(basename(argv0), extras),
    }
}

/// `argv` excludes the program name; upstream's `main` shows the help when it is empty.
pub fn parse_console(argv0: &str, argv: &[String], extras: Extras) -> Outcome {
    if argv.is_empty() {
        return parse(Program::Console, argv0, &["--help".to_owned()], extras);
    }
    parse(Program::Console, argv0, argv, extras)
}

pub fn parse_hook(argv0: &str, argv: &[String], extras: Extras) -> Outcome {
    parse(Program::Hook, argv0, argv, extras)
}

fn parse(program: Program, argv0: &str, argv: &[String], extras: Extras) -> Outcome {
    match parser(program, argv0, extras).parse_args(argv) {
        Ok(namespace) => Outcome::Args(Box::new(Args::from_namespace(namespace))),
        Err(exit) => Outcome::Exit(exit),
    }
}

/// How `ParserBuilder.parse_args` reports an `ArgumentTypeError` raised by a post-processor.
pub fn post_process_error(program: Program, argv0: &str, extras: Extras, message: &str) -> Exit {
    let stderr = format!("{}error: {message}\n", parser(program, argv0, extras).format_usage());
    Exit { code: 1, stdout: String::new(), stderr }
}

struct Taker(Namespace);

impl Taker {
    fn take(&mut self, name: &str) -> Value {
        self.0.remove(name).unwrap_or(Value::None)
    }

    fn flag(&mut self, name: &str) -> bool {
        self.take(name) == Value::Bool(true)
    }

    fn float(&mut self, name: &str) -> Option<f64> {
        match self.take(name) {
            Value::Float(x) => Some(x),
            _ => None,
        }
    }

    /// Flattens the nested lists that `append` with `nargs=1` builds.
    fn strings(&mut self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        flatten(self.take(name), &mut out);
        out
    }

    fn string(&mut self, name: &str) -> Option<String> {
        self.strings(name).pop()
    }

    fn first_int(&mut self, name: &str) -> Option<i64> {
        match self.take(name) {
            Value::Int(n) => Some(n),
            Value::List(items) => match items.first() {
                Some(Value::Int(n)) => Some(*n),
                _ => None,
            },
            _ => None,
        }
    }
}

fn flatten(value: Value, out: &mut Vec<String>) {
    match value {
        Value::Str(text) => out.push(text),
        Value::List(items) => items.into_iter().for_each(|item| flatten(item, out)),
        _ => {}
    }
}

impl Args {
    fn from_namespace(namespace: Namespace) -> Self {
        let mut ns = Taker(namespace);
        Args {
            verbose: ns.first_int("verbose").unwrap_or(0),
            custom_root: ns.string("custom_root").unwrap_or_default(),
            num_cores: ns.first_int("num_cores"),
            action: match ns.string("action").as_deref() {
                Some("scan") => Some(Action::Scan),
                Some("audit") => Some(Action::Audit),
                _ => None,
            },
            string: match ns.take("string") {
                Value::Str(text) => StringArg::Value(text),
                Value::Bool(true) => StringArg::Stdin,
                _ => StringArg::None,
            },
            only_allowlisted: ns.flag("only_allowlisted"),
            path: ns.strings("path"),
            all_files: ns.flag("all_files"),
            baseline: ns.string("baseline"),
            force_use_all_plugins: ns.flag("force_use_all_plugins"),
            slim: ns.flag("slim"),
            list_all_plugins: ns.flag("list_all_plugins"),
            plugin: ns.strings("plugin"),
            base64_limit: ns.float("base64_limit"),
            hex_limit: ns.float("hex_limit"),
            disable_plugin: ns.strings("disable_plugin"),
            no_verify: ns.flag("no_verify"),
            only_verified: ns.flag("only_verified"),
            exclude_lines: ns.strings("exclude_lines"),
            exclude_files: ns.strings("exclude_files"),
            exclude_secrets: ns.strings("exclude_secrets"),
            word_list_file: ns.string("word_list_file"),
            gibberish_model_file: ns.string("gibberish_model_file"),
            gibberish_limit: ns.float("gibberish_limit"),
            filter: ns.strings("filter"),
            disable_filter: ns.strings("disable_filter"),
            filename: ns.strings("filename"),
            diff: ns.flag("diff"),
            stats: ns.flag("stats"),
            report: ns.flag("report"),
            only_real: ns.flag("only_real"),
            only_false: ns.flag("only_false"),
            json: ns.flag("json"),
            filenames: ns.strings("filenames"),
        }
    }
}
