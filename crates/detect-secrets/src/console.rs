//! `detect_secrets.main`: the `detect-secrets` program.

use pycompat::output::native_newlines;
use pycompat::path::join;
use pycompat::text::splitlines;

use crate::cli::Session;
use crate::cli::args::{Action, Args, StringArg};
use crate::collection::Collection;
use crate::crash::{Result, Stop, crash};
use crate::driver::scan_many;
use crate::filters::allowlist::Allowlist;
use crate::plugins::{self, Plugin};
use crate::scan::Engine;
use crate::settings::{ALLOWLIST_FILTER, DEFAULT_FILTERS, Settings};
use crate::verify::{Verdict, verify};
use crate::{audit, baseline, files};

pub fn main(args: Args, session: Session) -> Result<i32> {
    match args.action {
        Some(Action::Audit) => audit::run(&args, session)?,
        _ => scan(&args, session)?,
    }
    Ok(0)
}

fn scan(args: &Args, mut session: Session) -> Result<()> {
    if args.list_all_plugins {
        let names: Vec<&str> = session.settings.plugins.0.iter().map(|(name, _)| name.as_str()).collect();
        pycompat::outln!("{}", names.join("\n"));
        return Ok(());
    }
    match &args.string {
        StringArg::Value(text) if !text.is_empty() => return scan_string(text, &mut session.settings),
        StringArg::Stdin => {
            let input = std::io::read_to_string(std::io::stdin())
                .map_err(|_| Stop::Crash("UnicodeDecodeError: stdin is not UTF-8".into()))?;
            let Some(line) = splitlines(&input).first().copied() else {
                return crash("IndexError: list index out of range");
            };
            return scan_string(line, &mut session.settings);
        }
        _ => {}
    }
    let files = files::to_scan(&args.path, args.all_files, &args.custom_root)?;
    if args.only_allowlisted {
        return scan_only_allowlisted(&files, &mut session.settings);
    }

    let mut secrets = scan_many(&session.settings, &args.custom_root, &files, args.num_cores)?;
    let plugins = plugins::build(&session.settings.plugins)?;
    match &session.baseline {
        Some(old) => {
            secrets.merge(&old.secrets);
            baseline::save(&secrets, &session.settings, &plugins, &old.filename)
        }
        None => {
            print_baseline(&secrets, &session.settings, &plugins, args.slim);
            Ok(())
        }
    }
}

pub fn print_baseline(secrets: &Collection, settings: &Settings, plugins: &[Plugin], slim: bool) {
    let print = |piece: &str| {
        print!("{}", native_newlines(piece));
        Ok(())
    };
    baseline::format(secrets, settings, plugins, slim, print).expect("printing reports its own errors");
}

/// `scan --only-allowlisted`. Upstream opens files relative to the current directory even with `-C`.
fn scan_only_allowlisted(files: &[String], settings: &mut Settings) -> Result<()> {
    let mut secrets = Collection::default();
    let mut engine = Engine::new(settings)?;
    let allowlist = Allowlist::new();
    for file in files {
        if engine.rejects_file(file) {
            continue;
        }
        // Upstream drops the filter from its global settings here, so it is missing from the output too.
        if settings.filters.contains(ALLOWLIST_FILTER) && std::fs::File::open(file).is_ok() {
            settings.filters.remove(ALLOWLIST_FILTER);
            engine = Engine::new(settings)?;
        }
        secrets.extend(file, engine.scan_allowlisted(&join("", file), &allowlist)?);
    }
    print_baseline(&secrets, settings, &engine.plugins, false);
    Ok(())
}

/// `scan_adhoc_string`.
fn scan_string(text: &str, settings: &mut Settings) -> Result<()> {
    settings.filters.remove(DEFAULT_FILTERS[0]);
    let engine = Engine::new(settings)?;
    let mut results: Vec<(&Plugin, String)> = engine.plugins.iter().map(|p| (p, "False".to_owned())).collect();
    for (plugin, value, is_verified) in engine.scan_string(text) {
        let verdict = match plugin.entropy() {
            Some(entropy) => entropy.verdict(value),
            None => verification_label(plugin, value, is_verified, engine.filters.min_verification).to_owned(),
        };
        if let Some(entry) = results.iter_mut().find(|(p, _)| p.name() == plugin.name()) {
            entry.1 = verdict;
        }
    }
    let Some(width) = results.iter().map(|(p, _)| p.name().len()).max() else {
        return crash("ValueError: max() iterable argument is empty");
    };
    results.sort_by_key(|(p, _)| p.name());
    let lines: Vec<String> = results.iter().map(|(p, result)| format!("{:width$}: {result}", p.name())).collect();
    pycompat::outln!("{}", lines.join("\n"));
    Ok(())
}

/// `BasePlugin.format_scan_result`.
fn verification_label(plugin: &Plugin, value: &str, is_verified: bool, min_level: Option<i64>) -> &'static str {
    if min_level.is_none_or(|level| level == Verdict::VerifiedFalse as i64) {
        return "True";
    }
    let verdict = if is_verified { Verdict::VerifiedTrue } else { verify(plugin.name(), value, None) };
    match verdict {
        Verdict::VerifiedFalse => "False (verified)",
        Verdict::Unverified => "True  (unverified)",
        Verdict::VerifiedTrue => "True  (verified)",
    }
}
