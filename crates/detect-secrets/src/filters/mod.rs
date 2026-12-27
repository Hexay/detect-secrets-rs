//! False-positive filters, grouped by the point in the scan where upstream can call them.

pub mod allowlist;
pub mod gibberish;
mod heuristic;
pub mod wordlist;

use std::cell::OnceCell;

use pycompat::json::{Object, Value};
use pycompat::path::basename;
use pyre::Regex;

use crate::crash::{Result, Stop, crash, key_error};
use crate::lazy_regex::LazyRegex;
use crate::log;
use crate::plugins::Plugin;
use crate::settings::{ALLOWLIST_FILTER, BASELINE_FILTER, GIBBERISH_FILTER, VERIFY_FILTER, WORDLIST_FILTER, string};
use allowlist::Allowlist;
use gibberish::Gibberish;
pub use heuristic::IdMatch;
use wordlist::WordList;

enum FileFilter {
    InvalidFile,
    NonTextFile,
    BaselineFile(String),
    LockFile,
    SwaggerFile,
    Exclude(Patterns),
}

enum LineFilter {
    IndirectReference,
    Exclude(Patterns),
}

enum SecretFilter {
    Sequential,
    Uuid,
    LikelyId(LazyRegex),
    Templated,
    DollarSign,
    NotAlphanumeric,
    Exclude(Patterns),
    WordList(WordList),
    Gibberish(Gibberish),
}

/// A filter and the path it is logged under.
type Named<T> = (String, T);

#[derive(Default)]
pub struct Filters {
    file: Vec<Named<FileFilter>>,
    line: Vec<Named<LineFilter>>,
    secret: Vec<Named<SecretFilter>>,
    pub allowlist: Option<Allowlist>,
    /// `min_level` of the verification policy; `None` means `--no-verify`.
    pub min_verification: Option<i64>,
}

const HEURISTIC: &str = "detect_secrets.filters.heuristic.";
const COMMON: &str = "detect_secrets.filters.common.";
const REGEX: &str = "detect_secrets.filters.regex.";

impl Filters {
    pub fn build(config: &Object) -> Result<Self> {
        let mut out = Filters::default();
        for (path, options) in &config.0 {
            let empty = Object::new();
            out.add(path, options.as_object().unwrap_or(&empty))?;
        }
        Ok(out)
    }

    fn add(&mut self, path: &str, options: &Object) -> Result<()> {
        let required = |key: &str| options.get(key).ok_or_else(|| key_error(key));
        let name = path.to_owned();
        if let Some(function) = path.strip_prefix(HEURISTIC) {
            match function {
                "is_non_text_file" => self.file.push((name, FileFilter::NonTextFile)),
                "is_lock_file" => self.file.push((name, FileFilter::LockFile)),
                "is_swagger_file" => self.file.push((name, FileFilter::SwaggerFile)),
                "is_indirect_reference" => self.line.push((name, LineFilter::IndirectReference)),
                "is_sequential_string" => self.secret.push((name, SecretFilter::Sequential)),
                "is_potential_uuid" => self.secret.push((name, SecretFilter::Uuid)),
                "is_likely_id_string" => {
                    self.secret.push((name, SecretFilter::LikelyId(heuristic::id_regex())));
                }
                "is_templated_secret" => self.secret.push((name, SecretFilter::Templated)),
                "is_prefixed_with_dollar_sign" => self.secret.push((name, SecretFilter::DollarSign)),
                "is_not_alphanumeric_string" => self.secret.push((name, SecretFilter::NotAlphanumeric)),
                _ => return unknown(path),
            }
        } else if let Some(function) = path.strip_prefix(REGEX) {
            match function {
                "should_exclude_file" => {
                    self.file.push((name, FileFilter::Exclude(Patterns::new(required("pattern")?)?)));
                }
                "should_exclude_line" => {
                    self.line.push((name, LineFilter::Exclude(Patterns::new(required("pattern")?)?)));
                }
                "should_exclude_secret" => {
                    self.secret.push((name, SecretFilter::Exclude(Patterns::new(required("pattern")?)?)));
                }
                _ => return unknown(path),
            }
        } else if path == ALLOWLIST_FILTER {
            self.allowlist = Some(Allowlist::new());
        } else if path == BASELINE_FILTER {
            let filename = string(required("filename")?)?.to_owned();
            self.file.push((name, FileFilter::BaselineFile(filename)));
        } else if path == VERIFY_FILTER {
            self.min_verification = match required("min_level")? {
                Value::Int(level @ 1..=3) => Some(*level),
                _ => return crash("ValueError: not a valid VerifiedResult"),
            };
        } else if path == WORDLIST_FILTER {
            self.secret.push((name, SecretFilter::WordList(WordList::from_config(options)?)));
        } else if path == GIBBERISH_FILTER {
            self.secret.push((name, SecretFilter::Gibberish(Gibberish::from_config(options)?)));
        } else if path.strip_prefix(COMMON) == Some("is_invalid_file") {
            self.file.push((name, FileFilter::InvalidFile));
        } else {
            return unknown(path);
        }
        Ok(())
    }

    /// The filter that rejects this file, if any.
    pub fn rejects_file(&self, filename: &str) -> Option<&str> {
        let hit = |filter: &FileFilter| match filter {
            FileFilter::InvalidFile => !std::path::Path::new(filename).is_file(),
            FileFilter::NonTextFile => heuristic::is_non_text_file(filename),
            FileFilter::BaselineFile(baseline) => basename(filename) == baseline,
            FileFilter::LockFile => heuristic::is_lock_file(filename),
            FileFilter::SwaggerFile => filename.contains("swagger"),
            FileFilter::Exclude(patterns) => patterns.is_match(filename),
        };
        self.file.iter().find(|(_, f)| hit(f)).map(|(name, _)| name.as_str())
    }

    /// Line filters other than the allowlist.
    pub fn rejects_line(&self, line: &str) -> Option<&str> {
        let hit = |filter: &LineFilter| match filter {
            LineFilter::IndirectReference => heuristic::is_indirect_reference(line),
            LineFilter::Exclude(patterns) => patterns.is_match(line),
        };
        self.line.iter().find(|(_, f)| hit(f)).map(|(name, _)| name.as_str())
    }

    /// `id` belongs to `line` and is filled in when first needed.
    pub fn rejects_secret(&self, secret: &str, line: &str, id: &OnceCell<IdMatch>, plugin: &Plugin) -> Option<&str> {
        let hit = |filter: &SecretFilter| match filter {
            SecretFilter::Sequential => heuristic::is_sequential_string(secret),
            SecretFilter::Uuid => heuristic::is_potential_uuid(secret),
            SecretFilter::LikelyId(regex) => {
                !plugin.is_regex_based() && id.get_or_init(|| IdMatch::find(regex, line)).is_before(regex, line, secret)
            }
            SecretFilter::Templated => heuristic::is_templated_secret(secret),
            SecretFilter::DollarSign => secret.starts_with('$'),
            SecretFilter::NotAlphanumeric => !secret.bytes().any(|b| b.is_ascii_alphabetic()),
            SecretFilter::Exclude(patterns) => patterns.is_match(secret),
            SecretFilter::WordList(words) => words.matches(secret),
            SecretFilter::Gibberish(model) => plugin.name() != "PrivateKeyDetector" && model.is_readable(secret),
        };
        self.secret.iter().find(|(_, f)| hit(f)).map(|(name, _)| name.as_str())
    }
}

/// Upstream ignores its own missing functions with a warning; anything else is Python code to import.
fn unknown(path: &str) -> Result<()> {
    if path.starts_with("detect_secrets.") {
        log::warning("settings", &format!("Invalid filter: {path}"));
        return Ok(());
    }
    Err(Stop::NeedsPython(format!("custom filter `{path}`")))
}

struct Patterns(Vec<Regex>);

impl Patterns {
    fn new(config: &Value) -> Result<Self> {
        // Upstream iterates over whatever `pattern` holds, so a plain string means one regex per character.
        let sources: Vec<String> = match config {
            Value::Str(s) => s.chars().map(String::from).collect(),
            Value::Array(items) => items.iter().map(|v| string(v).map(str::to_owned)).collect::<Result<_>>()?,
            _ => return crash("TypeError: pattern is not iterable"),
        };
        let compile = |s: &String| Regex::new(s, 0).map_err(|e| Stop::Crash(format!("re.PatternError: {e}")));
        Ok(Patterns(sources.iter().map(compile).collect::<Result<_>>()?))
    }

    fn is_match(&self, text: &str) -> bool {
        self.0.iter().any(|regex| regex.is_match(text))
    }
}
