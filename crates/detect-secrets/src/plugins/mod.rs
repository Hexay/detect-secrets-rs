//! Secret detectors, in the order upstream discovers them.

pub mod entropy;
mod jwt;
mod keyword;
mod patterns;
pub mod prefilter;

use pycompat::json::{Object, Value};
use pyre::Regex;

use crate::crash::{Result, Stop, crash};
use crate::filetype::FileType;
use crate::log;
use entropy::Entropy;
use keyword::Keyword;
pub use patterns::BUILTIN;

pub struct Spec {
    pub name: &'static str,
    pub secret_type: &'static str,
    kind: SpecKind,
}

enum SpecKind {
    Regex(&'static [(&'static str, u32)]),
    Jwt,
    Base64,
    Hex,
    Keyword,
}

pub struct Plugin {
    pub spec: &'static Spec,
    /// Constructor state that `plugin.json()` reports besides the name.
    pub serialized: Object,
    detector: Detector,
}

enum Detector {
    Regex(Vec<Regex>),
    Jwt(Regex),
    Entropy(Entropy),
    Keyword(Keyword),
}

impl Plugin {
    pub fn name(&self) -> &'static str {
        self.spec.name
    }

    pub fn secret_type(&self) -> &'static str {
        self.spec.secret_type
    }

    /// `isinstance(plugin, RegexBasedDetector)`.
    pub fn is_regex_based(&self) -> bool {
        matches!(self.detector, Detector::Regex(_) | Detector::Jwt(_))
    }

    pub fn entropy(&self) -> Option<&Entropy> {
        match &self.detector {
            Detector::Entropy(e) => Some(e),
            _ => None,
        }
    }

    /// Distinct secret values in `line`, in the order upstream would first yield them.
    pub fn analyze_line<'l>(&self, filetype: FileType, line: &'l str, eager: bool) -> Vec<&'l str> {
        let mut found = Vec::new();
        match &self.detector {
            Detector::Regex(denylist) => denylist.iter().for_each(|regex| find_all(regex, line, &mut found)),
            Detector::Jwt(regex) => {
                find_all(regex, line, &mut found);
                found.retain(|token| jwt::is_formally_valid(token));
            }
            Detector::Entropy(entropy) => entropy.analyze(line, eager, &mut found),
            Detector::Keyword(keyword) => keyword.analyze(filetype, line, &mut found),
        }
        dedup(&mut found);
        found
    }
}

/// Which results are kept only depends on the first occurrence, as with a Python `set`.
fn dedup(found: &mut Vec<&str>) {
    if found.len() > 1 {
        let mut seen = std::collections::HashSet::new();
        found.retain(|s| seen.insert(*s));
    }
}

/// `RegexBasedDetector.analyze_string` for one regex, following `re.findall`'s return shapes.
fn find_all<'l>(regex: &Regex, line: &'l str, out: &mut Vec<&'l str>) {
    for m in regex.find_iter(line) {
        match regex.groups() {
            0 => out.push(m.text(line, 0)),
            1 => out.push(m.text(line, 1)),
            n => out.extend((1..=n).map(|g| m.text(line, g)).filter(|s| !s.is_empty())),
        }
    }
}

/// `get_plugins()`: instantiates every configured plugin.
pub fn build(config: &Object) -> Result<Vec<Plugin>> {
    config.0.iter().map(|(name, options)| build_one(name, options)).collect()
}

/// `initialize.from_secret_type`: works for plugins missing from `config` too, with default options.
pub fn from_secret_type(secret_type: &str, config: &Object) -> Result<Plugin> {
    let Some(spec) = BUILTIN.iter().find(|spec| spec.secret_type == secret_type) else {
        return crash("TypeError");
    };
    build_one(spec.name, config.get(spec.name).unwrap_or(&Value::Null))
}

fn build_one(name: &str, options: &Value) -> Result<Plugin> {
    if options.as_object().is_some_and(|o| o.contains("path")) {
        return Err(Stop::NeedsPython(format!("custom plugin `{name}`")));
    }
    let Some(spec) = BUILTIN.iter().find(|spec| spec.name == name) else {
        log::error("initialize", &format!("Error: No such `{name}` plugin to initialize."));
        log::error("initialize", "Chances are you should run `pre-commit autoupdate`.");
        log::error(
            "initialize",
            "This error can occur when using a baseline that was made by a newer detect-secrets version than the \
             one running.",
        );
        return crash("TypeError");
    };
    let accepted = match spec.kind {
        SpecKind::Base64 | SpecKind::Hex => "limit",
        SpecKind::Keyword => "keyword_exclude",
        _ => "",
    };
    let options = options.as_object().cloned().unwrap_or_default();
    if let Some((key, _)) = options.0.iter().find(|(key, _)| key != accepted) {
        log::error("initialize", "Unable to initialize plugin!");
        return crash(format!("TypeError: {name}.__init__() got an unexpected keyword argument '{key}'"));
    }
    let option = options.get(accepted);
    let mut serialized = Object::new();
    let detector = match spec.kind {
        SpecKind::Regex(patterns) => {
            let compile = |(pattern, flags): &(&str, u32)| Regex::new(pattern, *flags).expect("built-in regex");
            Detector::Regex(patterns.iter().map(compile).collect())
        }
        SpecKind::Jwt => Detector::Jwt(Regex::new(jwt::PATTERN, 0).expect("built-in regex")),
        SpecKind::Base64 | SpecKind::Hex => {
            let is_hex = matches!(spec.kind, SpecKind::Hex);
            let limit = option.cloned().unwrap_or(Value::Float(if is_hex { 3.0 } else { 4.5 }));
            let entropy = Entropy::new(is_hex, &limit)?;
            serialized.insert("limit", limit);
            Detector::Entropy(entropy)
        }
        SpecKind::Keyword => {
            let keyword = Keyword::new(option)?;
            serialized.insert("keyword_exclude", keyword.exclude_pattern());
            Detector::Keyword(keyword)
        }
    };
    Ok(Plugin { spec, serialized, detector })
}
