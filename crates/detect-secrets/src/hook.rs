//! `detect_secrets.pre_commit_hook`: the `detect-secrets-hook` program.

use pyargparse::textwrap::fill;
use pycompat::json::Value;

use crate::cli::Session;
use crate::cli::args::Args;
use crate::collection::Collection;
use crate::color::{BOLD, RED, colorize};
use crate::console::print_baseline;
use crate::crash::{Result, crash};
use crate::driver::scan_one;
use crate::scan::Engine;
use crate::upgrade::upgrade;
use crate::{baseline, files};

const WIDTH: i64 = 80;

pub fn main(args: Args, session: Session) -> Result<i32> {
    let Session { settings, baseline } = session;
    // Upstream tests the baseline's truth value, so one without secrets counts as no baseline.
    let known = baseline.filter(|known| !known.secrets.is_empty());
    if let Some(known) = &known {
        let Some(changed) = files::changed_but_unstaged()? else { return Ok(1) };
        if changed.contains(&known.filename) {
            pycompat::outln!("Your baseline file ({0}) is unstaged.\n`git add {0}` to fix this.", known.filename);
            return Ok(1);
        }
    }

    let mut scanned = Collection::default();
    let mut engine = None;
    for filename in &args.filenames {
        if engine.is_none() {
            engine = Some(Engine::new(&settings)?);
        }
        if let Some(engine) = &engine {
            scan_one(engine, "", filename, &mut scanned)?;
        }
    }

    let new_secrets = match &known {
        Some(known) => scanned.subtract(&known.secrets),
        None => scanned.clone(),
    };
    if !new_secrets.is_empty() {
        match &engine {
            Some(engine) if args.json => print_baseline(&new_secrets, &settings, &engine.plugins, false),
            _ => print_diagnostics(&new_secrets),
        }
        return Ok(1);
    }
    let Some(mut known) = known else { return Ok(0) };

    let original = known.secrets.clone();
    known.secrets.trim(&scanned, &args.filenames);
    let is_outdated = known.version != baseline::VERSION;
    if !is_outdated && known.secrets.exactly_equals(&original) {
        return Ok(0);
    }
    if is_outdated {
        let Some(mut old) = baseline::read(&known.filename)? else { return crash("JSONDecodeError") };
        old.insert("results", known.secrets.json(true));
        baseline::write(&Value::Object(upgrade(&old)?), &known.filename)?;
    } else {
        let plugins = crate::plugins::build(&settings.plugins)?;
        baseline::save(&known.secrets, &settings, &plugins, &known.filename)?;
    }
    pycompat::outln!(
        "The baseline file was updated.\nProbably to keep line numbers of secrets up-to-date.\nPlease `git add {}`, \
         thank you.\n\n",
        known.filename
    );
    Ok(3)
}

fn print_diagnostics(secrets: &Collection) {
    let title = colorize("ERROR: Potential secrets about to be committed to git repo!", RED);
    pycompat::outln!("{}\n", fill(&title, WIDTH, "", ""));
    for (_, secret) in secrets.iter() {
        pycompat::outln!(
            "Secret Type: {}\nLocation:    {}:{}\n",
            colorize(&secret.kind, BOLD),
            secret.filename,
            secret.line_number
        );
    }
    pycompat::outln!("Possible mitigations:");
    let team = std::env::var("DETECT_SECRETS_SECURITY_TEAM").unwrap_or_else(|_| "in #security".into());
    for suggestion in [
        format!("For information about putting your secrets in a safer place, please ask {team}"),
        format!("Mark false positives with an inline `{}` comment", colorize("pragma: allowlist secret", BOLD)),
    ] {
        pycompat::outln!("{}", fill(&suggestion, WIDTH, "  - ", "    "));
    }
    let advice = "If a secret has already been committed, visit \
                  https://help.github.com/articles/removing-sensitive-data-from-a-repository";
    pycompat::outln!("\n{}", fill(advice, WIDTH, "", ""));
}
