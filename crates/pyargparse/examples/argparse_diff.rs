//! Batch driver for `tools/argparse_diff.py`: one JSON case per input line, one NUL-terminated JSON result each.

#[path = "../../detect-secrets/src/cli/args.rs"]
#[allow(dead_code)]
mod args;
#[path = "../../detect-secrets/src/cli/spec.rs"]
#[allow(dead_code)]
mod spec;
#[path = "../../detect-secrets/src/cli/types.rs"]
mod types;

use args::{Action, Args, Outcome, Program, StringArg};
use pycompat::json::{Object, Value, dumps, loads};
use std::io::Write;

fn strings(items: Vec<String>) -> Value {
    Value::Array(items.into_iter().map(Value::Str).collect())
}

fn option<T: Into<Value>>(item: Option<T>) -> Value {
    item.map_or(Value::Null, Into::into)
}

fn namespace(a: Args) -> Object {
    let mut out = Object::new();
    out.insert("verbose", a.verbose);
    out.insert("custom_root", a.custom_root);
    out.insert("num_cores", option(a.num_cores));
    out.insert("action", option(a.action.map(|x| if x == Action::Scan { "scan" } else { "audit" })));
    out.insert(
        "string",
        match a.string {
            StringArg::None => Value::Null,
            StringArg::Stdin => Value::Bool(true),
            StringArg::Value(text) => Value::Str(text),
        },
    );
    for (name, flag) in [
        ("only_allowlisted", a.only_allowlisted),
        ("all_files", a.all_files),
        ("force_use_all_plugins", a.force_use_all_plugins),
        ("slim", a.slim),
        ("list_all_plugins", a.list_all_plugins),
        ("no_verify", a.no_verify),
        ("only_verified", a.only_verified),
        ("diff", a.diff),
        ("stats", a.stats),
        ("report", a.report),
        ("only_real", a.only_real),
        ("only_false", a.only_false),
        ("json", a.json),
    ] {
        out.insert(name, flag);
    }
    for (name, items) in [
        ("path", a.path),
        ("plugin", a.plugin),
        ("disable_plugin", a.disable_plugin),
        ("exclude_lines", a.exclude_lines),
        ("exclude_files", a.exclude_files),
        ("exclude_secrets", a.exclude_secrets),
        ("filter", a.filter),
        ("disable_filter", a.disable_filter),
        ("filename", a.filename),
        ("filenames", a.filenames),
    ] {
        out.insert(name, strings(items));
    }
    out.insert("baseline", option(a.baseline));
    out.insert("word_list_file", option(a.word_list_file));
    out.insert("gibberish_model_file", option(a.gibberish_model_file));
    for (name, x) in
        [("base64_limit", a.base64_limit), ("hex_limit", a.hex_limit), ("gibberish_limit", a.gibberish_limit)]
    {
        out.insert(name, option(x.map(pycompat::float::repr)));
    }
    out
}

fn run(case: &Object) -> Value {
    let text = |key: &str| case.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    for (name, value) in &case.get("env").and_then(Value::as_object).expect("env").0 {
        // SAFETY: this example is single-threaded.
        unsafe {
            match value.as_str() {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
    }
    let argv: Vec<String> = case.get("argv").and_then(Value::as_array).expect("argv").iter()
        .map(|v| v.as_str().expect("string").to_owned())
        .collect();
    let has_extras = case.get("extras") == Some(&Value::Bool(true));
    let extras = spec::Extras { word_list: has_extras, gibberish: has_extras };
    let argv0 = text("argv0");
    let is_hook = text("program") == "hook";
    let mut out = Object::new();
    if let Some(message) = case.get("post_error").and_then(Value::as_str) {
        let program = if is_hook { Program::Hook } else { Program::Console };
        return exit_value(args::post_process_error(program, &argv0, extras, message));
    }
    let outcome =
        if is_hook { args::parse_hook(&argv0, &argv, extras) } else { args::parse_console(&argv0, &argv, extras) };
    match outcome {
        Outcome::Exit(exit) => exit_value(exit),
        Outcome::Args(parsed) => {
            out.insert("args", namespace(*parsed));
            Value::Object(out)
        }
    }
}

fn exit_value(exit: pyargparse::Exit) -> Value {
    let mut out = Object::new();
    out.insert("code", i64::from(exit.code));
    out.insert("stdout", exit.stdout);
    out.insert("stderr", exit.stderr);
    Value::Object(out)
}

fn main() {
    let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
    for line in std::io::stdin().lines() {
        let case = loads(&line.expect("stdin is UTF-8")).expect("valid JSON");
        let result = run(case.as_object().expect("object"));
        write!(stdout, "{}\0", dumps(&result, 0, false)).expect("stdout is open");
    }
}
