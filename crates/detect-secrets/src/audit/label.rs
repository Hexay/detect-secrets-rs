//! `audit.audit`: labelling secrets one by one.

use pycompat::json::Value;

use super::lines::{LineCache, NO_LINE_NUMBER, PluginCache};
use super::prompt::{Choice, Entry, Screen};
use crate::crash::Result;
use crate::secret::Secret;
use crate::settings::Settings;
use crate::{baseline, plugins};

pub fn run(filename: &str, settings: &mut Settings) -> Result<()> {
    let Some(mut secrets) = super::load(filename, settings)? else { return Ok(()) };
    secrets.trim_missing_files();
    let mut screen = Screen::new();
    let unlabelled = secrets.sorted_mut().into_iter().filter(|s| s.is_secret == Value::Null).collect();
    if classify(unlabelled, settings, &mut screen)? {
        screen.print("Saving progress...");
        let plugins = plugins::build(&settings.plugins)?;
        baseline::write(&baseline::format(&secrets, settings, &plugins, false), filename)?;
    }
    Ok(())
}

/// Returns whether any label was set, even to the value it already had.
fn classify(mut secrets: Vec<&mut Secret>, settings: &Settings, screen: &mut Screen) -> Result<bool> {
    if secrets.is_empty() {
        screen.print("Nothing to audit!");
    }
    let total = secrets.len();
    let mut plugins = PluginCache::new(settings.plugins.clone());
    let mut files = LineCache::default();
    let mut has_changes = false;
    let mut index = 0;
    while let Some(secret) = secrets.get_mut(index) {
        if secret.line_number == 0 {
            eprintln!("{NO_LINE_NUMBER}");
            break;
        }
        let entry = Entry { index: index + 1, total, secret, header: None };
        let file = files.open(&secret.filename);
        let value = file.find(secret, plugins.get(&secret.kind)?)?;
        let missing_line = match value {
            None => Some(secret.line_number),
            Some(value) => {
                screen.clear();
                screen.show(&entry, file.raw_lines()?, &value)?
            }
        };
        if let Some(line_number) = missing_line {
            screen.clear();
            screen.show_not_found(&entry, line_number);
        }
        let label = match screen.ask(missing_line.is_none(), index > 0)? {
            Choice::Quit => {
                screen.print("Quitting...");
                break;
            }
            Choice::Back => {
                index -= 1;
                continue;
            }
            // The question is whether the string may be committed, so "no" marks a real secret.
            Choice::No => Some(Value::Bool(true)),
            Choice::Yes => Some(Value::Bool(false)),
            Choice::Skip => (secret.is_secret != Value::Null).then_some(Value::Null),
        };
        if let Some(label) = label {
            secret.is_secret = label;
            has_changes = true;
        }
        index += 1;
    }
    Ok(has_changes)
}
