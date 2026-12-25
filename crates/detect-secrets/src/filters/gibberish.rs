//! `filters.gibberish` (upstream's `gibberish` extra): bigram model of readable text.

use std::collections::HashMap;

use pycompat::json::{Object, Value, loads};
use pycompat::text::decode_text;

use super::wordlist::{file_hash, read};
use crate::crash::{Result, Stop, crash, key_error};
use crate::settings::string;

const DEFAULT_MODEL: &str = include_str!("rfc.model");

pub struct Gibberish {
    /// Negative log probability per character pair.
    costs: HashMap<(char, char), f64>,
    charset: Vec<char>,
    limit: f64,
}

/// `initialize`: the filter configuration that ends up in the baseline.
pub fn describe(model: Option<&str>, limit: Value) -> Result<Object> {
    let mut config = Object::new();
    config.insert("limit", limit);
    if let Some(model) = model.filter(|m| !m.is_empty()) {
        config.insert("model", model);
        config.insert("file_hash", file_hash(model)?);
    }
    Ok(config)
}

impl Gibberish {
    pub fn from_config(config: &Object) -> Result<Self> {
        let limit = config.get("limit").ok_or_else(|| key_error("limit"))?;
        let limit = limit.as_f64().ok_or_else(|| Stop::Crash("TypeError: limit is not a number".into()))?;
        let text = match config.get("model").map(string).transpose()?.filter(|m| !m.is_empty()) {
            Some(path) => decode_text(read(path)?).unwrap_or_default(),
            None => DEFAULT_MODEL.to_owned(),
        };
        let Ok(Value::Object(model)) = loads(&text) else { return crash("ValueError: Invalid model.") };
        let charset = string(model.get("charset").ok_or_else(|| key_error("charset"))?)?.chars().collect();
        let counts = model.get("counts").and_then(Value::as_object).ok_or_else(|| key_error("counts"))?;
        let mut costs = HashMap::new();
        for (first, row) in &counts.0 {
            let row: Vec<(&String, f64)> = row
                .as_object()
                .into_iter()
                .flat_map(|o| &o.0)
                .filter_map(|(second, count)| Some((second, count.as_f64()?)))
                .collect();
            let total: f64 = row.iter().map(|(_, count)| count).sum();
            for (second, count) in row {
                if let (Some(a), Some(b)) = (first.chars().next(), second.chars().next()) {
                    costs.insert((a, b), -(count / total).ln());
                }
            }
        }
        Ok(Gibberish { costs, charset, limit })
    }

    /// Whether the filter drops `secret`, i.e. it does not look random. Hex-like strings are never judged.
    pub fn is_readable(&self, secret: &str) -> bool {
        if secret.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return false;
        }
        let lower = secret.to_lowercase();
        let letters: Vec<char> = lower.chars().filter(|c| self.charset.contains(c)).collect();
        let costs = letters.windows(2).map(|w| self.costs.get(&(w[0], w[1])).copied().unwrap_or(f64::INFINITY));
        let average = if letters.len() < 2 { 0.0 } else { python_sum(costs) / (letters.len() - 1) as f64 };
        average <= self.limit
    }
}

/// `sum()` of floats: compensated (Neumaier) since Python 3.12.
fn python_sum(values: impl Iterator<Item = f64>) -> f64 {
    let (mut total, mut compensation) = (0.0f64, 0.0f64);
    for x in values {
        let next = total + x;
        compensation += if total.abs() >= x.abs() { (total - next) + x } else { (x - next) + total };
        total = next;
    }
    if compensation != 0.0 && compensation.is_finite() { total + compensation } else { total }
}
