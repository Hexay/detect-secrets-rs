//! `audit.report`: every occurrence of each secret in a baseline.

use std::borrow::Cow;
use std::collections::BTreeMap;

use pycompat::json::{Object, Value, dumps};

use super::lines::{LineCache, PluginCache};
use crate::crash::Result;
use crate::secret::Secret;
use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    RealSecret,
    FalsePositive,
}

impl Class {
    pub fn from_flags(only_real: bool, only_false: bool) -> Option<Self> {
        match (only_real, only_false) {
            (true, _) => Some(Class::RealSecret),
            (_, true) => Some(Class::FalsePositive),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Category {
    VerifiedFalse,
    Unverified,
    VerifiedTrue,
}

impl Category {
    fn of(secret: &Secret) -> Self {
        match &secret.is_secret {
            Value::Null => Category::Unverified,
            label if label.is_truthy() => Category::VerifiedTrue,
            _ => Category::VerifiedFalse,
        }
    }

    fn class(self) -> Class {
        if self == Category::VerifiedFalse { Class::FalsePositive } else { Class::RealSecret }
    }

    fn name(self) -> &'static str {
        match self {
            Category::VerifiedFalse => "VERIFIED_FALSE",
            Category::Unverified => "UNVERIFIED",
            Category::VerifiedTrue => "VERIFIED_TRUE",
        }
    }
}

struct Occurrences {
    filename: String,
    value: String,
    lines: BTreeMap<usize, String>,
    types: Vec<Cow<'static, str>>,
    category: Category,
}

impl Occurrences {
    /// Keys in sorted order. Line numbers sort as numbers, which `dumps` could no longer do.
    fn json(self) -> Value {
        let mut lines = Object::new();
        for (number, line) in self.lines {
            lines.insert(number.to_string(), line);
        }
        let mut out = Object::new();
        out.insert("category", self.category.name());
        out.insert("filename", self.filename);
        out.insert("lines", lines);
        out.insert("secrets", self.value);
        out.insert("types", self.types.into_iter().map(|kind| Value::Str(kind.into_owned())).collect::<Vec<_>>());
        Value::Object(out)
    }
}

pub fn run(baseline: &str, only: Option<Class>, settings: &mut Settings) -> Result<()> {
    let Some(secrets) = super::load(baseline, settings)? else { return Ok(()) };
    let mut plugins = PluginCache::new(settings.plugins.clone());
    let mut files = LineCache::default();
    let mut results: Vec<Occurrences> = Vec::new();
    let mut positions = std::collections::HashMap::new();
    for (filename, secret) in secrets.iter() {
        let category = Category::of(secret);
        if only.is_some_and(|class| class != category.class()) {
            continue;
        }
        let secret = Secret { line_number: 0, ..secret.clone() };
        let detections = files.open(&secret.filename).find_all(&secret, plugins.get(&secret.kind)?)?;
        for (number, value) in detections.unwrap_or_default() {
            let line = files.open(filename).line(number)?.to_owned();
            let key = (secret.hash.clone(), filename);
            let position = *positions.entry(key).or_insert(results.len());
            if position == results.len() {
                results.push(Occurrences {
                    filename: filename.to_owned(),
                    value,
                    lines: BTreeMap::new(),
                    types: Vec::new(),
                    category,
                });
            }
            let entry = &mut results[position];
            entry.lines.insert(number, line);
            if !entry.types.contains(&secret.kind) {
                entry.types.push(secret.kind.clone());
            }
            entry.category = entry.category.max(category);
        }
    }
    let mut out = Object::new();
    out.insert("results", results.into_iter().map(Occurrences::json).collect::<Vec<_>>());
    pycompat::outln!("{}", dumps(&Value::Object(out), 4, false));
    Ok(())
}
