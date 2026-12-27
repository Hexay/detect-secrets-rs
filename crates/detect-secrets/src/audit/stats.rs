//! `audit.analytics`: precision and recall per plugin.

use pycompat::float;
use pycompat::json::{Object, Value, dumps};
use std::borrow::Cow;

use crate::crash::{Result, crash, key_error};
use crate::plugins::BUILTIN;
use crate::settings::Settings;

#[derive(Default)]
struct Counter {
    correct: i64,
    incorrect: i64,
    unknown: i64,
}

fn ratio(part: i64, total: i64) -> f64 {
    float::round(part as f64 / total as f64, 4)
}

impl Counter {
    fn precision(&self) -> f64 {
        if self.correct != 0 && self.incorrect != 0 { ratio(self.correct, self.correct + self.incorrect) } else { 0.0 }
    }

    /// Upstream's own definition: the labelled share of everything not known to be false.
    fn recall(&self) -> f64 {
        let total = self.correct + self.unknown;
        if total != 0 { ratio(self.correct, total) } else { 0.0 }
    }

    fn json(&self) -> Value {
        let mut raw = Object::new();
        raw.insert("true-positives", self.correct);
        raw.insert("false-positives", self.incorrect);
        raw.insert("unknown", self.unknown);
        let mut score = Object::new();
        score.insert("precision", self.precision());
        score.insert("recall", self.recall());
        let mut stats = Object::new();
        stats.insert("raw", raw);
        stats.insert("score", score);
        let mut out = Object::new();
        out.insert("stats", stats);
        Value::Object(out)
    }

    fn text(&self) -> String {
        format!(
            "True Positives: {}, False Positives: {}, Unknown: {}, Precision: {}, Recall: {}",
            self.correct,
            self.incorrect,
            self.unknown,
            float::repr(self.precision()),
            float::repr(self.recall())
        )
    }
}

pub fn run(filename: &str, is_diff: bool, as_json: bool, settings: &mut Settings) -> Result<()> {
    let Some(secrets) = super::load(filename, settings)? else { return Ok(()) };
    let mut counters: Vec<(Cow<'static, str>, Counter)> = Vec::new();
    for (_, secret) in secrets.iter() {
        let index = counters.iter().position(|(kind, _)| *kind == secret.kind).unwrap_or_else(|| {
            counters.push((secret.kind.clone(), Counter::default()));
            counters.len() - 1
        });
        let counter = &mut counters[index].1;
        match secret.is_secret {
            Value::Bool(true) => counter.correct += 1,
            Value::Bool(false) => counter.incorrect += 1,
            _ => counter.unknown += 1,
        }
    }
    if is_diff {
        return crash("NotImplementedError");
    }
    let mut json = Object::new();
    let mut text = String::new();
    for (kind, counter) in &counters {
        let name = BUILTIN.iter().find(|s| s.secret_type == kind).ok_or_else(|| key_error(kind))?.name;
        json.insert(name, counter.json());
        text += &format!("Plugin: {name}\nStatistics: {}\n\n", counter.text());
    }
    pycompat::outln!("{}", if as_json { dumps(&Value::Object(json), 2, false) } else { text });
    Ok(())
}
