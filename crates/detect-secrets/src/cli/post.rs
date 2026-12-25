//! `ParserBuilder.parse_args` after argparse: turning options and baselines into settings.

use pycompat::json::{Object, Value};

use super::args::{Action, Args, Program};
use super::spec::Extras;
use crate::baseline;
use crate::collection::Collection;
use crate::crash::{Result, Stop, crash, key_error};
use crate::filters::{gibberish, wordlist};
use crate::log;
use crate::settings::{DEFAULT_FILTERS, GIBBERISH_FILTER, Settings, VERIFY_FILTER, WORDLIST_FILTER, string};

/// The state upstream spreads over its settings singleton and the argparse namespace.
#[derive(Default)]
pub struct Session {
    pub settings: Settings,
    pub baseline: Option<LoadedBaseline>,
}

pub struct LoadedBaseline {
    pub filename: String,
    /// Version found in the file, before upgrading.
    pub version: String,
    pub secrets: Collection,
}

fn argument_error<T>(message: impl Into<String>) -> Result<T> {
    Err(Stop::Argument(message.into()))
}

pub fn process(program: Program, extras: Extras, args: &mut Args) -> Result<Session> {
    if program == Program::Console && args.action.is_none() {
        return argument_error("Unspecified action.");
    }
    let mut session = Session::default();
    match args.baseline.as_deref() {
        Some(filename) => session.baseline = Some(load_baseline(filename, &mut session.settings)?),
        None => session.settings.use_all_plugins_if_empty(),
    }
    let scans = program == Program::Hook || args.action == Some(Action::Scan);
    if scans {
        if args.force_use_all_plugins && session.baseline.is_some() {
            session.settings.plugins = Object::new();
            session.settings.use_all_plugins_if_empty();
        }
        plugin_options(args, &mut session.settings)?;
        filter_options(args, extras, &mut session.settings)?;
    } else if args.diff && args.filename.len() != 2 {
        return argument_error("--diff mode requires two files to compare with each other.");
    } else if !args.diff && args.filename.len() != 1 {
        return argument_error("Can only specify one baseline at a time.");
    }
    if !args.custom_root.is_empty() {
        session.settings.filters.remove(DEFAULT_FILTERS[0]);
        if args.action != Some(Action::Scan) {
            return crash("AttributeError: 'Namespace' object has no attribute 'path'");
        }
        if args.path == ["."] {
            args.path = vec![args.custom_root.clone()];
        }
    }
    Ok(session)
}

fn load_baseline(filename: &str, settings: &mut Settings) -> Result<LoadedBaseline> {
    let Some(data) = baseline::read(filename)? else { return argument_error("Unable to read baseline.") };
    let mut load = || -> Result<LoadedBaseline> {
        let version = string(data.get("version").ok_or_else(|| key_error("version"))?)?.to_owned();
        let secrets = baseline::load(&data, filename, settings)?;
        Ok(LoadedBaseline { filename: filename.to_owned(), version, secrets })
    };
    load().map_err(|stop| match stop {
        Stop::KeyError(_) => Stop::Argument("Invalid baseline.".into()),
        other => other,
    })
}

fn plugin_options(args: &Args, settings: &mut Settings) -> Result<()> {
    for name in &args.disable_plugin {
        settings.plugins.remove(name);
    }
    for (name, limit) in [("Base64HighEntropyString", args.base64_limit), ("HexHighEntropyString", args.hex_limit)] {
        if let Some(limit) = limit.filter(|&l| l != 0.0) {
            let Some(Value::Object(config)) = settings.plugins.get_mut(name) else { return Err(key_error(name)) };
            config.insert("limit", limit);
        }
    }
    if !args.plugin.is_empty() {
        return Err(Stop::NeedsPython("--plugin".into()));
    }
    Ok(())
}

fn filter_options(args: &Args, extras: Extras, settings: &mut Settings) -> Result<()> {
    let filters = &mut settings.filters;
    for (function, patterns) in [
        ("should_exclude_line", &args.exclude_lines),
        ("should_exclude_file", &args.exclude_files),
        ("should_exclude_secret", &args.exclude_secrets),
    ] {
        if !patterns.is_empty() {
            let mut config = Object::new();
            config.insert("pattern", patterns.iter().map(|p| Value::from(p.as_str())).collect::<Vec<_>>());
            filters.insert(format!("detect_secrets.filters.regex.{function}"), config);
        }
    }
    if let Some(filename) = args.word_list_file.as_deref().filter(|f| !f.is_empty()) {
        filters.insert(WORDLIST_FILTER, wordlist::describe(filename, Value::Int(3))?);
    }
    if extras.gibberish {
        let limit = args.gibberish_limit.filter(|&l| l != 0.0).unwrap_or(3.7);
        filters.insert(GIBBERISH_FILTER, gibberish::describe(args.gibberish_model_file.as_deref(), limit.into())?);
    }
    if args.no_verify {
        filters.remove(VERIFY_FILTER);
    } else {
        let mut config = Object::new();
        config.insert("min_level", if args.only_verified { 3i64 } else { 2 });
        filters.insert(VERIFY_FILTER, config);
    }
    for name in &args.disable_filter {
        if filters.remove(name).is_none() {
            log::warning("filters", &format!("Redundant --disable-filter \"{name}\""));
        }
    }
    for path in &args.filter {
        check_custom_filter(path)?;
        filters.insert(path.as_str(), Object::new());
    }
    Ok(())
}

/// `_raise_if_custom_filter_path_is_invalid` for paths that can be judged without importing anything.
fn check_custom_filter(path: &str) -> Result<()> {
    if path.starts_with("file://") {
        return Err(Stop::NeedsPython(format!("custom filter `{path}`")));
    }
    let Some((module, function)) = path.rsplit_once('.') else {
        return argument_error("Invalid Python module path for custom filter.");
    };
    let functions: &[&str] = match module {
        "detect_secrets.filters.allowlist" => &["is_line_allowlisted"],
        "detect_secrets.filters.common" => {
            &["is_invalid_file", "is_baseline_file", "is_ignored_due_to_verification_policies"]
        }
        "detect_secrets.filters.regex" => &["should_exclude_line", "should_exclude_file", "should_exclude_secret"],
        "detect_secrets.filters.heuristic" => &[
            "is_sequential_string",
            "is_potential_uuid",
            "is_likely_id_string",
            "is_non_text_file",
            "is_templated_secret",
            "is_prefixed_with_dollar_sign",
            "is_indirect_reference",
            "is_lock_file",
            "is_not_alphanumeric_string",
            "is_swagger_file",
        ],
        _ => return Err(Stop::NeedsPython(format!("custom filter `{path}`"))),
    };
    if functions.contains(&function) {
        return Ok(());
    }
    Err(Stop::NeedsPython(format!("custom filter `{path}`")))
}
