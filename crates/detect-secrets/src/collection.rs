//! `core.secrets_collection.SecretsCollection` without the scanning.

use std::collections::{BTreeMap, HashMap};

use pycompat::json::{Object, Value};
use pycompat::path::to_local;

use crate::crash::{Result, crash, key_error};
use crate::secret::{Identity, Secret};
use crate::settings::objects;

/// Secrets per file. Like a Python `set`, adding an equal secret keeps the first one.
#[derive(Debug, Clone, Default)]
pub struct Collection {
    pub files: BTreeMap<String, Vec<Secret>>,
}

fn index(secrets: &[Secret]) -> HashMap<Identity<'_>, &Secret> {
    secrets.iter().map(|s| (s.identity(), s)).collect()
}

fn sort_key(s: &Secret) -> (i64, &str, &str) {
    (s.line_number, &s.hash, &s.kind)
}

impl Collection {
    pub fn load(baseline: &Object) -> Result<Self> {
        let results = baseline.get("results").ok_or_else(|| key_error("results"))?;
        let Value::Object(results) = results else {
            return crash("TypeError: results is not a mapping");
        };
        let mut out = Collection::default();
        for (filename, items) in &results.0 {
            let key = to_local(filename);
            let secrets = objects(items)?.into_iter().map(|item| Secret::from_json(filename, item));
            out.extend(&key, secrets.collect::<Result<Vec<_>>>()?);
        }
        Ok(out)
    }

    /// `for secret in secrets: self[filename].add(secret)`; no entry appears when there are none.
    pub fn extend(&mut self, filename: &str, secrets: Vec<Secret>) {
        if secrets.is_empty() {
            return;
        }
        let target = self.files.entry(filename.to_owned()).or_default();
        let all: Vec<Secret> = target.drain(..).chain(secrets).collect();
        let mut seen = std::collections::HashSet::new();
        let keep: Vec<bool> = all.iter().map(|s| seen.insert(s.identity())).collect();
        target.extend(all.into_iter().zip(keep).filter_map(|(s, keep)| keep.then_some(s)));
    }

    /// Iteration order of `SecretsCollection.__iter__`.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Secret)> {
        self.files.iter().flat_map(|(filename, secrets)| {
            let mut sorted: Vec<&Secret> = secrets.iter().collect();
            sorted.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
            sorted.into_iter().map(move |s| (filename.as_str(), s))
        })
    }

    /// Every secret in iteration order, for editing.
    pub fn sorted_mut(&mut self) -> Vec<&mut Secret> {
        let mut out = Vec::new();
        for secrets in self.files.values_mut() {
            let mut sorted: Vec<&mut Secret> = secrets.iter_mut().collect();
            sorted.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
            out.append(&mut sorted);
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.files.values().all(Vec::is_empty)
    }

    pub fn json(&self, with_line_numbers: bool) -> Value {
        let mut out: Vec<(String, Value)> = Vec::new();
        for (filename, secret) in self.iter() {
            let entry = Value::Object(secret.json(with_line_numbers));
            match out.last_mut() {
                Some((name, Value::Array(items))) if name == filename => items.push(entry),
                _ => out.push((filename.to_owned(), Value::Array(vec![entry]))),
            }
        }
        Value::Object(Object(out))
    }

    /// Carries audit labels and verification over from an older baseline.
    pub fn merge(&mut self, old: &Collection) {
        for (filename, old_secrets) in &old.files {
            let Some(secrets) = self.files.get_mut(filename) else { continue };
            let old_secrets = index(old_secrets);
            for secret in secrets {
                let Some(old) = old_secrets.get(&secret.identity()).copied() else { continue };
                if secret.is_secret == Value::Null {
                    secret.is_secret = old.is_secret.clone();
                }
                if !secret.is_verified.is_truthy() {
                    secret.is_verified = old.is_verified.clone();
                }
            }
        }
    }

    /// `trim(scanned_results, filelist)`: drops entries a scan of `scanned_files` no longer finds and refreshes
    /// line numbers. Files outside the scan keep everything.
    pub fn trim(&mut self, scanned: &Collection, scanned_files: &[String]) {
        for (filename, mut existing) in std::mem::take(&mut self.files) {
            let found = index(scanned.files.get(&filename).map_or(&[], Vec::as_slice));
            if existing.iter().any(|s| found.contains_key(&s.identity())) {
                existing.retain_mut(|secret| {
                    let Some(line) = found.get(&secret.identity()).map(|s| s.line_number) else { return false };
                    if secret.line_number != 0 {
                        secret.line_number = line;
                    }
                    true
                });
            } else if scanned_files.contains(&filename) {
                continue;
            }
            self.files.insert(filename, existing);
        }
    }

    /// `trim()` with no arguments: forgets files that no longer exist.
    pub fn trim_missing_files(&mut self) {
        self.files.retain(|filename, _| std::path::Path::new(filename).exists());
    }

    /// `self - other`.
    pub fn subtract(&self, other: &Collection) -> Collection {
        let mut out = self.clone();
        for (filename, secrets) in &mut out.files {
            if let Some(known) = other.files.get(filename) {
                let known = index(known);
                secrets.retain(|s| !known.contains_key(&s.identity()));
            }
        }
        out
    }

    /// `exactly_equals`: line numbers count unless either side has none.
    pub fn exactly_equals(&self, other: &Collection) -> bool {
        self.files.len() == other.files.len()
            && self.files.iter().all(|(filename, secrets)| {
                other.files.get(filename).is_some_and(|theirs| same_secrets(secrets, theirs))
            })
    }
}

fn same_secrets(ours: &[Secret], theirs: &[Secret]) -> bool {
    let index = index(theirs);
    ours.len() == theirs.len()
        && ours.iter().all(|a| {
            index.get(&a.identity()).is_some_and(|b| {
                let same_line = a.line_number == 0 || b.line_number == 0 || a.line_number == b.line_number;
                same_line && a.is_secret == b.is_secret && a.is_verified == b.is_verified
            })
        })
}
