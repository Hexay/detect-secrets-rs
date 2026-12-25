//! `audit.compare`: stepping through the differences between two baselines.

use std::cmp::Ordering;

use pycompat::json::{Object, Value};

use super::lines::{LineCache, NO_LINE_NUMBER, PluginCache};
use super::prompt::{Choice, Entry, Screen};
use crate::collection::Collection;
use crate::color::{BOLD, LIGHT_GREEN, RED, colorize};
use crate::crash::{Result, crash, key_error};
use crate::secret::Secret;
use crate::settings::Settings;
use crate::upgrade::upgrade;
use crate::{baseline, plugins};

/// A secret that only one of the baselines has.
struct Difference<'a> {
    secret: &'a Secret,
    is_removed: bool,
}

pub fn run(old_filename: &str, new_filename: &str, settings: &mut Settings) -> Result<()> {
    if old_filename == new_filename {
        eprintln!("This is the same file!");
        return Ok(());
    }
    let (mut old, old_config) = load(old_filename, settings)?;
    let (mut new, new_config) = load(new_filename, settings)?;
    old.trim_missing_files();
    new.trim_missing_files();
    let Some(differences) = compare(&old, &new) else {
        eprintln!("{NO_LINE_NUMBER}");
        return Ok(());
    };
    if !differences.is_empty() {
        // Upstream serialises its settings before each switch, which fails if a plugin cannot be created.
        plugins::build(&settings.plugins)?;
    }
    display(&differences, &old_config, &new_config)
}

fn load(filename: &str, settings: &mut Settings) -> Result<(Collection, Object)> {
    let Some(data) = baseline::read(filename)? else { return crash("UnableToReadBaselineError") };
    let data = upgrade(&data)?;
    let mut config = Object::new();
    config.insert("plugins_used", data.get("plugins_used").ok_or_else(|| key_error("plugins_used"))?.clone());
    config.insert("filters_used", data.get("filters_used").cloned().unwrap_or(Value::Array(Vec::new())));
    Ok((baseline::load(&data, filename, settings)?, config))
}

/// `None` if a secret has no line number.
fn compare<'a>(old: &'a Collection, new: &'a Collection) -> Option<Vec<Difference<'a>>> {
    let left: Vec<&Secret> = old.iter().map(|(_, s)| s).collect();
    let right: Vec<&Secret> = new.iter().map(|(_, s)| s).collect();
    let (mut l, mut r) = (0, 0);
    let mut out = Vec::new();
    while l < left.len() || r < right.len() {
        let (a, b) = (left.get(l), right.get(r));
        if a.into_iter().chain(b).any(|s| s.line_number == 0) {
            return None;
        }
        let order = match (a, b) {
            (Some(a), Some(b)) => position(a).cmp(&position(b)),
            (Some(_), None) => Ordering::Less,
            _ => Ordering::Greater,
        };
        match order {
            Ordering::Less => {
                out.push(Difference { secret: left[l], is_removed: true });
                l += 1;
            }
            Ordering::Greater => {
                out.push(Difference { secret: right[r], is_removed: false });
                r += 1;
            }
            Ordering::Equal => {
                l += same_hash_run(&left[l..]);
                r += same_hash_run(&right[r..]);
            }
        }
    }
    Some(out)
}

fn position(s: &Secret) -> (&str, i64, &str) {
    (&s.filename, s.line_number, &s.hash)
}

fn same_hash_run(secrets: &[&Secret]) -> usize {
    secrets.iter().take_while(|s| s.hash == secrets[0].hash).count()
}

fn display(differences: &[Difference], old_config: &Object, new_config: &Object) -> Result<()> {
    let mut screen = Screen::new();
    let mut files = LineCache::default();
    let mut old_plugins = None;
    let mut new_plugins = None;
    let mut index = 0;
    while let Some(Difference { secret, is_removed }) = differences.get(index) {
        screen.clear();
        let (config, plugins) =
            if *is_removed { (old_config, &mut old_plugins) } else { (new_config, &mut new_plugins) };
        if plugins.is_none() {
            let mut settings = Settings::default();
            settings.configure(config, "")?;
            *plugins = Some(PluginCache::new(settings.plugins));
        }
        let Some(plugins) = plugins else { continue };

        let status = if *is_removed { colorize("REMOVED", RED) } else { colorize("ADDED", LIGHT_GREEN) };
        let header = format!("{}      >> {status} <<", colorize("Status:", BOLD));
        let entry = |header| Entry { index: index + 1, total: differences.len(), secret, header };
        let file = files.open(&secret.filename);
        let missing_line = match file.find(secret, plugins.get(&secret.kind)?)? {
            None => Some(secret.line_number),
            Some(value) => screen.show(&entry(Some(header)), file.raw_lines()?, &value)?,
        };
        if let Some(line_number) = missing_line {
            screen.show_not_found(&entry(None), line_number);
        }
        match screen.ask(false, index > 0)? {
            Choice::Quit => {
                screen.print("Quitting...");
                break;
            }
            Choice::Back => index -= 1,
            _ => index += 1,
        }
    }
    Ok(())
}
