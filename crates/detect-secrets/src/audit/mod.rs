//! `detect_secrets.audit`: labelling, comparing and summarising baselines.

mod compare;
mod label;
mod lines;
mod prompt;
mod report;
mod stats;

use crate::baseline;
use crate::cli::Session;
use crate::cli::args::Args;
use crate::collection::Collection;
use crate::crash::{Result, Stop, crash};
use crate::settings::Settings;

pub fn run(args: &Args, session: Session) -> Result<()> {
    let mut settings = session.settings;
    let filename = &args.filename[0];
    if args.stats {
        return stats::run(filename, args.diff, args.json, &mut settings);
    }
    if args.report {
        return report::run(filename, report::Class::from_flags(args.only_real, args.only_false), &mut settings);
    }
    if args.diff {
        return compare::run(filename, &args.filename[1], &mut settings);
    }
    label::run(filename, &mut settings)
}

/// `get_baseline_from_file`; `None` once the user has been told that the baseline is invalid.
fn load(filename: &str, settings: &mut Settings) -> Result<Option<Collection>> {
    let Some(data) = baseline::read(filename)? else { return crash("UnableToReadBaselineError") };
    match baseline::load(&data, filename, settings) {
        Ok(secrets) => Ok(Some(secrets)),
        Err(Stop::KeyError(_)) => {
            eprintln!("Not a valid baseline file!");
            Ok(None)
        }
        Err(stop) => Err(stop),
    }
}
