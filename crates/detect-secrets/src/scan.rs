//! `core.scan`: running plugins and filters over the lines of one file.

use std::cell::OnceCell;
use std::sync::Arc;

use pycompat::text::{readlines, rstrip};

use crate::crash::{Result, Stop};
use crate::filetype::{self, FileType};
use crate::filters::{Filters, IdMatch};
use crate::log;
use crate::plugins::prefilter::{Prefilter, bits};
use crate::plugins::{self, Plugin};
use crate::secret::Secret;
use crate::settings::{ALLOWLIST_FILTER, Settings, VERIFY_FILTER};
use crate::snippet::Snippet;
use crate::verify::{self, Verdict};

/// Settings compiled into runnable plugins and filters.
pub struct Engine {
    pub plugins: Vec<Plugin>,
    pub filters: Filters,
    prefilter: Prefilter,
}

/// A line under analysis, already stripped on the right.
struct Line<'a, S> {
    filename: &'a Arc<str>,
    filetype: FileType,
    text: &'a str,
    number: usize,
    context: Snippet<'a, S>,
    id: OnceCell<IdMatch>,
}

impl Engine {
    pub fn new(settings: &Settings) -> Result<Self> {
        let plugins = plugins::build(&settings.plugins)?;
        let prefilter = Prefilter::new(&plugins);
        Ok(Engine { plugins, filters: Filters::build(&settings.filters)?, prefilter })
    }

    /// `scan_file`.
    pub fn scan_file(&self, filename: &str) -> Result<Vec<Secret>> {
        let mut found = Vec::new();
        if self.plugins.is_empty() {
            log::error("scan", "No plugins to scan with!");
            return Ok(found);
        }
        if self.skips_file(filename) {
            return Ok(found);
        }
        let Some(content) = read_text(filename) else { return Ok(found) };
        match transform(filename, &content, false)? {
            Some(lines) => self.scan_lines(filename, &lines, &mut found),
            None => self.scan_lines(filename, &readlines(&content), &mut found),
        }
        if found.is_empty()
            && let Some(lines) = transform(filename, &content, true)?
        {
            self.scan_lines(filename, &lines, &mut found);
        }
        Ok(found)
    }

    fn skips_file(&self, filename: &str) -> bool {
        let filter = self.filters.rejects_file(filename);
        if let Some(filter) = filter {
            log::info("scan", || format!("Skipping \"{filename}\" due to `{filter}`"));
        }
        filter.is_some()
    }

    fn scan_lines<S: AsRef<str>>(&self, filename: &str, lines: &[S], found: &mut Vec<Secret>) {
        let filetype = filetype::of(filename);
        let filename: &Arc<str> = &filename.into();
        for (i, line) in lines.iter().enumerate() {
            let number = i + 1;
            log::debug("scan", || format!("Processing {filename}:{number}"));
            let line = Line {
                filename,
                filetype,
                text: rstrip(line.as_ref()),
                number,
                context: Snippet::around(lines, number),
                id: OnceCell::new(),
            };
            self.scan_line(&line, found);
        }
    }

    /// Line filters have no side effects, so they only run once a plugin has found something.
    fn scan_line<S: AsRef<str>>(&self, line: &Line<'_, S>, found: &mut Vec<Secret>) {
        let mut line_passed = false;
        for index in bits(self.prefilter.candidates(line.text)) {
            let plugin = &self.plugins[index];
            let values = plugin.analyze_line(line.filetype, line.text, false);
            if values.is_empty() {
                continue;
            }
            if !line_passed {
                if self.skips_line(line) {
                    return;
                }
                line_passed = true;
            }
            found.extend(self.keep(plugin, line, values, true));
        }
    }

    fn skips_line<S: AsRef<str>>(&self, line: &Line<'_, S>) -> bool {
        let filter =
            if self.is_allowlisted(line) { Some(ALLOWLIST_FILTER) } else { self.filters.rejects_line(line.text) };
        if let Some(filter) = filter {
            log::info("scan", || format!("Skipping secret due to `{filter}`."));
        }
        filter.is_some()
    }

    fn is_allowlisted<S: AsRef<str>>(&self, line: &Line<'_, S>) -> bool {
        let allowlist = self.filters.allowlist.as_ref();
        allowlist.is_some_and(|a| a.allows(line.filename, line.text, line.context.previous_line()))
    }

    /// Applies secret filters, then verification, whose policy only counts when `with_policy` is set.
    fn keep<S: AsRef<str>>(
        &self,
        plugin: &Plugin,
        line: &Line<'_, S>,
        values: Vec<&str>,
        with_policy: bool,
    ) -> Vec<Secret> {
        let mut out = Vec::new();
        for value in values {
            if let Some(filter) = self.filters.rejects_secret(value, line.text, &line.id, plugin) {
                log::info("scan", || format!("Skipping \"{value}\" due to `{filter}`."));
                continue;
            }
            let verdict = self.verify(plugin, value, Some(&line.context));
            if with_policy && self.filters.min_verification.is_some_and(|min| (verdict as i64) < min) {
                log::info("scan", || format!("Skipping \"{value}\" due to `{VERIFY_FILTER}`."));
                continue;
            }
            let is_verified = verdict == Verdict::VerifiedTrue;
            out.push(Secret::new(plugin.secret_type(), line.filename.clone(), value, line.number, is_verified));
        }
        out
    }

    fn verify<S: AsRef<str>>(&self, plugin: &Plugin, value: &str, context: Option<&Snippet<'_, S>>) -> Verdict {
        if self.filters.min_verification.is_none() {
            return Verdict::Unverified;
        }
        verify::verify(plugin.name(), value, context.map(|c| c.iter().collect::<Vec<_>>()).as_deref())
    }

    /// `scan_for_allowlisted_secrets_in_file`; `self` must have been built without the allowlist filter.
    pub fn scan_allowlisted(
        &self,
        filename: &str,
        allowlist: &crate::filters::allowlist::Allowlist,
    ) -> Result<Vec<Secret>> {
        let mut found = Vec::new();
        let Some(content) = read_text(filename) else { return Ok(found) };
        let transformed = transform(filename, &content, false)?;
        let lines: Vec<&str> = match &transformed {
            Some(lines) => lines.iter().map(|l| rstrip(l)).collect(),
            None => readlines(&content).into_iter().map(rstrip).collect(),
        };
        if lines.is_empty() {
            return Err(Stop::Crash("ValueError: not enough values to unpack (expected 2, got 0)".into()));
        }
        let filetype = filetype::of(filename);
        for (i, text) in lines.iter().enumerate() {
            let context = Snippet::around(&lines, i + 1);
            if !allowlist.allows(filename, text, context.previous_line()) {
                continue;
            }
            let line = Line { filename: &filename.into(), filetype, text, number: i + 1, context, id: OnceCell::new() };
            if self.skips_line(&line) {
                continue;
            }
            for plugin in &self.plugins {
                let values = plugin.analyze_line(filetype, text, false);
                found.extend(self.keep(plugin, &line, values, false));
            }
        }
        Ok(found)
    }

    pub fn rejects_file(&self, filename: &str) -> bool {
        self.skips_file(filename)
    }

    /// `scan_line`: ad-hoc strings, searched eagerly. Yields the plugin with each surviving value.
    pub fn scan_string<'e>(&'e self, text: &'e str) -> Vec<(&'e Plugin, &'e str, bool)> {
        let lines = [text];
        let filename = &"adhoc-string-scan".into();
        let context = Snippet::around(&lines, 1);
        let line = Line { filename, filetype: FileType::Other, text, number: 0, context, id: OnceCell::new() };
        if self.is_allowlisted(&line) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for plugin in &self.plugins {
            for value in plugin.analyze_line(line.filetype, text, true) {
                out.extend(
                    self.keep(plugin, &line, vec![value], true)
                        .iter()
                        .map(|secret| (plugin, value, secret.is_verified == pycompat::json::Value::Bool(true))),
                );
            }
        }
        out
    }
}

/// `open(filename).read()`; unreadable and non-UTF-8 files are skipped.
pub fn read_text(filename: &str) -> Option<String> {
    let Ok(text) = pycompat::text::read_text(filename) else {
        log::warning("scan", &format!("Unable to open file: {filename}"));
        return None;
    };
    log::info("scan", || format!("Checking file: {filename}"));
    text
}

/// `get_transformed_file`: `None` means the raw lines should be used.
pub fn transform(filename: &str, content: &str, eager: bool) -> Result<Option<Vec<String>>> {
    let filetype = filetype::of(filename);
    if eager {
        if filetype != FileType::Other {
            return Ok(None);
        }
        return match pyini::transform(content, true) {
            Ok(lines) => Ok(Some(lines).filter(|l| !l.is_empty())),
            Err(pyini::Failure::Parsing) => Ok(None),
            Err(pyini::Failure::Crash(message)) => Err(Stop::Crash(message)),
        };
    }
    match pyini::transform(content, false) {
        // An empty result still ends the search: the YAML transformer is not consulted.
        Ok(lines) => return Ok(Some(lines).filter(|l| !l.is_empty())),
        Err(pyini::Failure::Parsing) => {}
        Err(pyini::Failure::Crash(message)) => return Err(Stop::Crash(message)),
    }
    if filetype != FileType::Yaml {
        return Ok(None);
    }
    match pyyaml::transform(content) {
        Ok(lines) => Ok(Some(lines).filter(|l| !l.is_empty())),
        Err(pyyaml::Failure::Parsing) => Ok(None),
        Err(pyyaml::Failure::Crash(message)) => Err(Stop::Crash(message)),
    }
}
