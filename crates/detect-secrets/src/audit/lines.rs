//! `audit.common`: recovering secret values from the files a baseline refers to.

use std::collections::HashMap;

use pycompat::json::Object;
use pycompat::text::{decode_text, readlines, rstrip};

use crate::crash::{Result, Stop, crash};
use crate::filetype;
use crate::plugins::{self, Plugin};
use crate::scan::transform;
use crate::secret::{Secret, hash_secret};

pub const NO_LINE_NUMBER: &str = "ERROR: No line numbers found in baseline! Line numbers are needed for auditing \
                                  secret occurrences. Try recreating your baseline to fix this issue.";

/// Plugins by secret type, built on demand. Types whose plugin is disabled get its default configuration.
pub struct PluginCache {
    config: Object,
    built: HashMap<String, Plugin>,
}

impl PluginCache {
    pub fn new(config: Object) -> Self {
        PluginCache { config, built: HashMap::new() }
    }

    pub fn get(&mut self, secret_type: &str) -> Result<&Plugin> {
        if !self.built.contains_key(secret_type) {
            let plugin = plugins::from_secret_type(secret_type, &self.config)?;
            self.built.insert(secret_type.to_owned(), plugin);
        }
        Ok(&self.built[secret_type])
    }
}

/// Remembers the last opened file only, including which transformers it needed.
#[derive(Default)]
pub struct LineCache(Option<LineGetter>);

impl LineCache {
    pub fn open(&mut self, filename: &str) -> &mut LineGetter {
        if self.0.as_ref().is_none_or(|getter| getter.filename != filename) {
            self.0 = None;
        }
        self.0.get_or_insert_with(|| LineGetter { filename: filename.to_owned(), ..Default::default() })
    }
}

#[derive(Default)]
pub struct LineGetter {
    filename: String,
    lines: Vec<String>,
    raw_lines: Vec<String>,
    eager: bool,
}

impl LineGetter {
    fn read(&self) -> Result<String> {
        let bytes = std::fs::read(&self.filename)
            .map_err(|e| Stop::Crash(format!("OSError: {e}: '{}'", self.filename)))?;
        decode_text(bytes).ok_or_else(|| Stop::Crash("UnicodeDecodeError: file is not UTF-8".into()))
    }

    pub fn lines(&mut self) -> Result<&[String]> {
        if self.lines.is_empty() {
            self.lines = match transform(&self.filename, &self.read()?, self.eager)? {
                Some(lines) => lines,
                None => self.raw_lines()?.to_vec(),
            };
        }
        Ok(&self.lines)
    }

    pub fn raw_lines(&mut self) -> Result<&[String]> {
        if self.raw_lines.is_empty() {
            self.raw_lines = readlines(&self.read()?).into_iter().map(|l| rstrip(l).to_owned()).collect();
        }
        Ok(&self.raw_lines)
    }

    /// `get_raw_secrets_from_file`: line numbers and values matching `secret`. Without a line number the whole file
    /// is searched. `None` means the recorded line does not exist.
    pub fn find_all(&mut self, secret: &Secret, plugin: &Plugin) -> Result<Option<Vec<(usize, String)>>> {
        let is_first_time = self.lines.is_empty();
        let filetype = filetype::of(&secret.filename);
        let is_eager_search = secret.line_number != 0;
        loop {
            let lines = self.lines()?;
            let range = if is_eager_search {
                let index = usize::try_from(secret.line_number - 1).unwrap_or(usize::MAX);
                if index >= lines.len() {
                    return Ok(None);
                }
                index..index + 1
            } else {
                0..lines.len()
            };
            let mut found = Vec::new();
            for index in range {
                let values = plugin.analyze_line(filetype, &lines[index], is_eager_search);
                let matching = values.into_iter().filter(|value| hash_secret(value) == secret.hash);
                found.extend(matching.map(|value| (index + 1, value.to_owned())));
            }
            if !found.is_empty() || !is_first_time || self.eager {
                return Ok(Some(found));
            }
            self.eager = true;
            self.lines.clear();
        }
    }

    /// `get_raw_secret_from_file` for a secret with a line number; `None` if it is not there.
    pub fn find(&mut self, secret: &Secret, plugin: &Plugin) -> Result<Option<String>> {
        Ok(self.find_all(secret, plugin)?.and_then(|found| found.into_iter().next()).map(|(_, value)| value))
    }

    pub fn line(&mut self, number: usize) -> Result<&str> {
        match self.lines()?.get(number - 1) {
            Some(line) => Ok(line),
            None => crash("IndexError: list index out of range"),
        }
    }
}
