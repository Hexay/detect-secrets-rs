//! `detect_secrets.settings.Settings`: which plugins and filters run, and how they are serialised.

use pycompat::json::{Object, Value};

use crate::crash::{Result, Stop, crash, key_error};
use crate::filters::{gibberish, wordlist};
use crate::plugins::{self, Plugin};

pub const DEFAULT_FILTERS: [&str; 2] =
    ["detect_secrets.filters.common.is_invalid_file", "detect_secrets.filters.heuristic.is_non_text_file"];
pub const BASELINE_FILTER: &str = "detect_secrets.filters.common.is_baseline_file";
pub const VERIFY_FILTER: &str = "detect_secrets.filters.common.is_ignored_due_to_verification_policies";
pub const ALLOWLIST_FILTER: &str = "detect_secrets.filters.allowlist.is_line_allowlisted";
pub const WORDLIST_FILTER: &str = "detect_secrets.filters.wordlist.should_exclude_secret";
pub const GIBBERISH_FILTER: &str = "detect_secrets.filters.gibberish.should_exclude_secret";

const INITIAL_FILTERS: [&str; 10] = [
    ALLOWLIST_FILTER,
    "detect_secrets.filters.heuristic.is_sequential_string",
    "detect_secrets.filters.heuristic.is_potential_uuid",
    "detect_secrets.filters.heuristic.is_likely_id_string",
    "detect_secrets.filters.heuristic.is_templated_secret",
    "detect_secrets.filters.heuristic.is_prefixed_with_dollar_sign",
    "detect_secrets.filters.heuristic.is_indirect_reference",
    "detect_secrets.filters.heuristic.is_lock_file",
    "detect_secrets.filters.heuristic.is_not_alphanumeric_string",
    "detect_secrets.filters.heuristic.is_swagger_file",
];

/// Both maps go from name or path to its configuration object.
#[derive(Debug, Clone)]
pub struct Settings {
    pub plugins: Object,
    pub filters: Object,
}

impl Default for Settings {
    fn default() -> Self {
        let mut filters = Object::new();
        for path in DEFAULT_FILTERS.iter().chain(&INITIAL_FILTERS) {
            filters.insert(*path, Object::new());
        }
        Settings { plugins: Object::new(), filters }
    }
}

impl Settings {
    /// `initialize_plugin_settings`: every built-in plugin unless some are already configured.
    pub fn use_all_plugins_if_empty(&mut self) {
        if self.plugins.0.is_empty() {
            for spec in plugins::BUILTIN {
                self.plugins.insert(spec.name, Object::new());
            }
        }
    }

    /// `configure_settings_from_baseline`.
    pub fn configure(&mut self, baseline: &Object, filename: &str) -> Result<()> {
        if let Some(config) = baseline.get("plugins_used") {
            for plugin in objects(config)? {
                let mut plugin = plugin.clone();
                let name = plugin.remove("name").ok_or_else(|| key_error("name"))?;
                if plugin.contains("path") {
                    return Err(Stop::NeedsPython(format!("custom plugin `{}`", string(&name)?)));
                }
                self.plugins.insert(string(&name)?, plugin);
            }
        }
        if let Some(config) = baseline.get("filters_used") {
            self.filters = Object::new();
            for path in DEFAULT_FILTERS {
                self.filters.insert(path, Object::new());
            }
            for filter in objects(config)? {
                let path = filter.get("path").ok_or_else(|| key_error("path"))?;
                self.filters.insert(string(path)?, filter.clone());
            }
        }
        if let Some(Value::Object(config)) = self.filters.get(WORDLIST_FILTER) {
            let required = |key: &str| config.get(key).ok_or_else(|| key_error(key));
            let config = wordlist::describe(string(required("file_name")?)?, required("min_length")?.clone())?;
            self.filters.insert(WORDLIST_FILTER, config);
        }
        if let Some(Value::Object(config)) = self.filters.get(GIBBERISH_FILTER) {
            let limit = config.get("limit").ok_or_else(|| key_error("limit"))?;
            let config = gibberish::describe(config.get("model").and_then(Value::as_str), limit.clone())?;
            self.filters.insert(GIBBERISH_FILTER, config);
        }
        if !filename.is_empty() {
            let mut config = Object::new();
            config.insert("filename", filename);
            self.filters.insert(BASELINE_FILTER, config);
        }
        Ok(())
    }

    /// What a multiprocessing worker sees: the default filters come back even if they were disabled.
    pub fn for_worker(&self) -> Settings {
        let mut filters = Object::new();
        for path in DEFAULT_FILTERS {
            filters.insert(path, Object::new());
        }
        for (path, config) in &self.filters.0 {
            filters.insert(path.as_str(), config.clone());
        }
        Settings { plugins: self.plugins.clone(), filters }
    }

    /// `Settings.json()`: the `plugins_used` and `filters_used` entries.
    pub fn json(&self, plugins: &[Plugin]) -> (Value, Value) {
        let mut plugins_used: Vec<Object> = plugins.iter().map(|p| self.plugin_json(p)).collect();
        sort_by_lowercase(&mut plugins_used, "name");

        let mut filters_used = Vec::new();
        for (path, config) in &self.filters.0 {
            if DEFAULT_FILTERS.contains(&path.as_str()) {
                continue;
            }
            let mut entry = Object::new();
            entry.insert("path", path.as_str());
            extend(&mut entry, config.as_object());
            filters_used.push(entry);
        }
        sort_by_lowercase(&mut filters_used, "path");
        (into_array(plugins_used), into_array(filters_used))
    }

    fn plugin_json(&self, plugin: &Plugin) -> Object {
        let mut entry = Object::new();
        entry.insert("name", plugin.name());
        extend(&mut entry, self.plugins.get(plugin.name()).and_then(Value::as_object));
        extend(&mut entry, Some(&plugin.serialized));
        entry
    }
}

fn into_array(items: Vec<Object>) -> Value {
    Value::Array(items.into_iter().map(Value::Object).collect())
}

fn extend(target: &mut Object, source: Option<&Object>) {
    for (key, value) in source.into_iter().flat_map(|o| &o.0) {
        target.insert(key.as_str(), value.clone());
    }
}

fn sort_by_lowercase(items: &mut [Object], key: &str) {
    items.sort_by_cached_key(|o| o.get(key).and_then(Value::as_str).map(str::to_lowercase));
}

pub fn objects(value: &Value) -> Result<Vec<&Object>> {
    let Value::Array(items) = value else {
        return crash("TypeError: baseline entry is not a list");
    };
    items
        .iter()
        .map(|v| v.as_object().ok_or_else(|| Stop::Crash("TypeError: baseline entry is not a mapping".into())))
        .collect()
}

pub fn string(value: &Value) -> Result<&str> {
    value.as_str().ok_or_else(|| Stop::Crash("TypeError: baseline entry is not a string".into()))
}
