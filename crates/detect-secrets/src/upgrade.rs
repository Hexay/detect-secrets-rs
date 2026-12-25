//! `core.upgrades`: bringing older baseline formats up to 1.5.0.

use pycompat::json::{Object, Value};
use pycompat::text::strip;

use crate::baseline::VERSION;
use crate::crash::{Result, Stop, crash, key_error};
use crate::settings::{ALLOWLIST_FILTER, VERIFY_FILTER, WORDLIST_FILTER, string};

type Version = (i64, i64, i64);

fn parse_version(text: &str) -> Result<Version> {
    let parts: Vec<i64> = text
        .split('.')
        .map(|p| strip(p).parse())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| Stop::Crash("ValueError: invalid literal for int() with base 10".into()))?;
    match parts[..] {
        [major, minor, patch] => Ok((major, minor, patch)),
        _ => crash("ValueError: a version needs exactly three parts"),
    }
}

pub fn upgrade(baseline: &Object) -> Result<Object> {
    let version = parse_version(string(baseline.get("version").ok_or_else(|| key_error("version"))?)?)?;
    let mut out = baseline.clone();
    if version >= parse_version(VERSION)? {
        return Ok(out);
    }
    if version < (0, 12, 0) {
        to_v0_12(&mut out);
    }
    if version < (1, 0, 0) {
        to_v1_0(&mut out)?;
    }
    if version < (1, 1, 0) {
        to_v1_1(&mut out)?;
    }
    out.insert("version", VERSION);
    Ok(out)
}

fn object<const N: usize>(entries: [(&str, Value); N]) -> Object {
    let mut out = Object::new();
    for (key, value) in entries {
        out.insert(key, value);
    }
    out
}

fn filter(path: &str) -> Value {
    Value::Object(object([("path", path.into())]))
}

fn heuristic(name: &str) -> Value {
    filter(&format!("detect_secrets.filters.heuristic.{name}"))
}

fn to_v0_12(baseline: &mut Object) {
    if let Some(files) = baseline.remove("exclude_regex") {
        baseline.insert("exclude", object([("files", files), ("lines", Value::Null)]));
    }
    baseline.insert("word_list", object([("file", Value::Null), ("hash", Value::Null)]));
}

fn to_v1_0(baseline: &mut Object) -> Result<()> {
    let mut filters = vec![
        filter(ALLOWLIST_FILTER),
        heuristic("is_sequential_string"),
        heuristic("is_potential_uuid"),
        heuristic("is_likely_id_string"),
        heuristic("is_templated_secret"),
        heuristic("is_prefixed_with_dollar_sign"),
        heuristic("is_indirect_reference"),
        Value::Object(object([("path", VERIFY_FILTER.into()), ("min_level", Value::Int(2))])),
    ];
    if let Some(exclude) = truthy_object(baseline, "exclude")? {
        for (key, function) in [("files", "should_exclude_file"), ("lines", "should_exclude_line")] {
            if let Some(pattern) = exclude.get(key).filter(|v| v.is_truthy()) {
                let path = format!("detect_secrets.filters.regex.{function}");
                let pattern = Value::Array(vec![pattern.clone()]);
                filters.push(Value::Object(object([("path", path.into()), ("pattern", pattern)])));
            }
        }
        baseline.remove("exclude");
    }
    if let Some(words) = truthy_object(baseline, "word_list")? {
        let file = words.get("file").ok_or_else(|| key_error("file"))?;
        if file.is_truthy() {
            let hash = words.get("hash").ok_or_else(|| key_error("hash"))?;
            filters.push(Value::Object(object([
                ("path", WORDLIST_FILTER.into()),
                ("min_length", Value::Int(3)),
                ("file_name", file.clone()),
                ("file_hash", hash.clone()),
            ])));
        }
        baseline.remove("word_list");
    }
    baseline.insert("filters_used", filters);
    rename_limits(baseline)?;
    match baseline.get("custom_plugin_paths") {
        Some(Value::Array(paths)) if !paths.is_empty() => {
            Err(Stop::NeedsPython("custom plugins of a baseline older than 1.0".into()))
        }
        _ => {
            baseline.remove("custom_plugin_paths");
            Ok(())
        }
    }
}

fn truthy_object(baseline: &Object, key: &str) -> Result<Option<Object>> {
    match baseline.get(key).filter(|v| v.is_truthy()) {
        None => Ok(None),
        Some(Value::Object(o)) => Ok(Some(o.clone())),
        Some(_) => crash(format!("AttributeError: `{key}` is not a mapping")),
    }
}

fn rename_limits(baseline: &mut Object) -> Result<()> {
    let Some(Value::Array(plugins)) = baseline.get_mut("plugins_used") else { return Err(key_error("plugins_used")) };
    for plugin in plugins {
        let Value::Object(plugin) = plugin else { return crash("TypeError: plugin is not a mapping") };
        let old_key = match plugin.get("name").ok_or_else(|| key_error("name"))?.as_str() {
            Some("Base64HighEntropyString") => "base64_limit",
            Some("HexHighEntropyString") => "hex_limit",
            _ => continue,
        };
        let limit = plugin.remove(old_key).ok_or_else(|| key_error(old_key))?;
        plugin.insert("limit", limit);
    }
    Ok(())
}

fn to_v1_1(baseline: &mut Object) -> Result<()> {
    let Some(Value::Array(filters)) = baseline.get_mut("filters_used") else { return Err(key_error("filters_used")) };
    filters.extend(["is_lock_file", "is_not_alphanumeric_string", "is_swagger_file"].map(heuristic));
    Ok(())
}
