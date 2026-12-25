//! Command line: argument parsing, upstream's post-processors, and the hand-over to Python for custom code.

pub mod args;
mod custom;
mod post;
pub mod spec;
mod types;

use std::io::Write;

use args::{Args, Outcome, Program};
pub use post::Session;
use spec::Extras;

use pycompat::output::native_newlines;

use crate::crash::{Result, Stop};
use crate::log;

/// Upstream adds these options when the matching Python packages are installed.
const EXTRAS_VARIABLE: &str = "DETECT_SECRETS_EXTRAS";
const PYTHON_VARIABLE: &str = "DETECT_SECRETS_PYTHON";

fn extras() -> Extras {
    let enabled = std::env::var(EXTRAS_VARIABLE).unwrap_or_default();
    let has = |name: &str| enabled.split(',').any(|e| e.trim() == name);
    Extras { word_list: has("word_list"), gibberish: has("gibberish") }
}

/// Parses the process arguments, runs `body`, and returns the exit code.
pub fn run(program: Program, body: fn(Args, Session) -> Result<i32>) -> i32 {
    let mut argv = std::env::args_os().map(|a| a.to_string_lossy().into_owned());
    let argv0 = argv.next().unwrap_or_default();
    let argv0 = if cfg!(windows) { argv0.trim_end_matches(".exe").to_owned() } else { argv0 };
    let argv: Vec<String> = argv.collect();
    let extras = extras();
    let outcome = match program {
        Program::Console => args::parse_console(&argv0, &argv, extras),
        Program::Hook => args::parse_hook(&argv0, &argv, extras),
    };
    let mut args = match outcome {
        Outcome::Args(args) => *args,
        Outcome::Exit(exit) => return print_exit(&exit),
    };
    let result = post::process(program, extras, &mut args).and_then(|session| {
        log::set_verbosity(args.verbose.clamp(0, 2) as u8);
        body(args, session)
    });
    match result {
        Ok(code) => code,
        Err(Stop::Argument(message)) => print_exit(&args::post_process_error(program, &argv0, extras, &message)),
        Err(Stop::NeedsPython(reason)) => run_upstream(program, &argv, &reason),
        Err(stop) => stop.report(),
    }
}

fn print_exit(exit: &pyargparse::Exit) -> i32 {
    let _ = std::io::stdout().write_all(native_newlines(&exit.stdout).as_bytes());
    let _ = std::io::stderr().write_all(exit.stderr.as_bytes());
    exit.code
}

/// Custom plugins and filters are Python code, so the original program runs instead.
fn run_upstream(program: Program, argv: &[String], reason: &str) -> i32 {
    let python = std::env::var(PYTHON_VARIABLE).unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.into());
    let (module, name) = match program {
        Program::Console => ("detect_secrets.main", "detect-secrets"),
        Program::Hook => ("detect_secrets.pre_commit_hook", "detect-secrets-hook"),
    };
    let available = std::process::Command::new(&python).args(["-c", "import detect_secrets"]).output();
    if !available.is_ok_and(|o| o.status.success()) {
        eprintln!(
            "error: {reason} needs Python, and `{python}` cannot import detect_secrets. Install \
             detect-secrets==1.5.0 or point {PYTHON_VARIABLE} at an interpreter that has it."
        );
        return 1;
    }
    let script = format!("import sys; from {module} import main; sys.argv[0] = '{name}'; sys.exit(main())");
    match std::process::Command::new(&python).args(["-c", &script]).args(argv).status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("error: cannot run `{python}`: {error}");
            1
        }
    }
}
