//! `core.baseline`: reading, upgrading and writing `.secrets.baseline` files.

use std::time::{SystemTime, UNIX_EPOCH};

use pycompat::json::{Object, Value, dumps, loads};
use pycompat::output::native_newlines;
use pycompat::text::decode_text;

use crate::collection::Collection;
use crate::crash::{Result, Stop, crash};
use crate::plugins::Plugin;
use crate::settings::Settings;
use crate::upgrade::upgrade;

pub const VERSION: &str = "1.5.0";

/// `load_from_file`; `None` is `UnableToReadBaselineError`.
pub fn read(filename: &str) -> Result<Option<Object>> {
    let Ok(bytes) = std::fs::read(filename) else { return Ok(None) };
    let Some(text) = decode_text(bytes) else { return crash("UnicodeDecodeError: baseline is not UTF-8") };
    match loads(&text) {
        Ok(Value::Object(baseline)) => Ok(Some(baseline)),
        Ok(_) => crash("TypeError: baseline is not a JSON object"),
        Err(_) => Ok(None),
    }
}

/// `load`: applies the baseline's settings and returns its secrets.
pub fn load(baseline: &Object, filename: &str, settings: &mut Settings) -> Result<Collection> {
    let baseline = upgrade(baseline)?;
    settings.configure(&baseline, filename)?;
    Collection::load(&baseline)
}

/// `format_for_output`.
pub fn format(secrets: &Collection, settings: &Settings, plugins: &[Plugin], slim: bool) -> Value {
    let (plugins_used, filters_used) = settings.json(plugins);
    let mut out = Object::new();
    out.insert("version", VERSION);
    out.insert("plugins_used", plugins_used);
    out.insert("filters_used", filters_used);
    out.insert("results", secrets.json(!slim));
    if !slim {
        out.insert("generated_at", utc_now("-", ":"));
    }
    Value::Object(out)
}

/// `save_to_file` for an already formatted baseline.
pub fn write(baseline: &Value, filename: &str) -> Result<()> {
    let text = dumps(baseline, 2, false) + "\n";
    std::fs::write(filename, native_newlines(&text).as_bytes())
        .map_err(|e| Stop::Crash(format!("OSError: {e}: '{filename}'")))
}

/// Current UTC time as `%Y-%m-%dT%H:%M:%SZ`, with the given separators.
pub fn utc_now(date_separator: &str, time_separator: &str) -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (year, month, day) = civil_date(seconds / 86_400);
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    let (d, t) = (date_separator, time_separator);
    format!("{year:04}{d}{month:02}{d}{day:02}T{hour:02}{t}{minute:02}{t}{second:02}Z")
}

/// Days since 1970-01-01 to a Gregorian date, counting years from March so the leap day comes last.
fn civil_date(days: u64) -> (u64, u64, u64) {
    let days = days + 719_468;
    let (era, day_of_era) = (days / 146_097, days % 146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    (year_of_era + era * 400 + u64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::civil_date;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(11_016), (2000, 2, 29));
        assert_eq!(civil_date(20_812), (2026, 12, 25));
    }
}
