//! `SafeConstructor.timestamp_regexp` and `construct_yaml_timestamp`.

use crate::{Result, crash};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Date {
    year: u32,
    month: u32,
    day: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct DateTime {
    date: Date,
    hour: u32,
    minute: u32,
    second: u32,
    micros: u32,
    /// Minutes east of UTC.
    offset: Option<i32>,
}

#[derive(Debug, Clone, Copy)]
pub enum Timestamp {
    Date(Date),
    DateTime(DateTime),
}

struct Cursor<'a>(&'a [u8]);

impl Cursor<'_> {
    fn eat(&mut self, accepted: &[u8]) -> Option<u8> {
        let (&first, rest) = self.0.split_first()?;
        accepted.contains(&first).then(|| {
            self.0 = rest;
            first
        })
    }

    fn digits(&mut self, min: usize, max: usize) -> Option<u32> {
        let len = self.0.iter().take(max).take_while(|b| b.is_ascii_digit()).count();
        let (digits, rest) = self.0.split_at(len);
        (len >= min).then(|| {
            self.0 = rest;
            digits.iter().fold(0, |n, b| n * 10 + u32::from(b - b'0'))
        })
    }

    fn skip_blanks(&mut self) -> usize {
        let before = self.0.len();
        while self.eat(b" \t").is_some() {}
        before - self.0.len()
    }
}

/// Fields as written, not yet range checked. `None` when the pattern does not match.
fn parse(text: &str) -> Option<Timestamp> {
    let mut c = Cursor(text.strip_suffix('\n').unwrap_or(text).as_bytes());
    let year = c.digits(4, 4)?;
    c.eat(b"-")?;
    let month = c.digits(1, 2)?;
    c.eat(b"-")?;
    let date = Date { year, month, day: c.digits(1, 2)? };
    if c.0.is_empty() {
        return Some(Timestamp::Date(date));
    }
    if c.eat(b"Tt").is_none() && c.skip_blanks() == 0 {
        return None;
    }
    let hour = c.digits(1, 2)?;
    c.eat(b":")?;
    let minute = c.digits(2, 2)?;
    c.eat(b":")?;
    let second = c.digits(2, 2)?;
    let mut micros = 0;
    if c.eat(b".").is_some() {
        let len = c.0.iter().take(6).take_while(|b| b.is_ascii_digit()).count();
        micros = c.digits(0, 6)? * 10u32.pow(6 - len as u32);
        while c.digits(1, 1).is_some() {}
    }
    let mut offset = None;
    if !c.0.is_empty() {
        c.skip_blanks();
        offset = Some(match c.eat(b"Z+-")? {
            b'Z' => 0,
            sign => {
                let mut minutes = c.digits(1, 2)? as i32 * 60;
                if c.eat(b":").is_some() {
                    minutes += c.digits(2, 2)? as i32;
                }
                if sign == b'-' { -minutes } else { minutes }
            }
        });
    }
    c.0.is_empty().then_some(Timestamp::DateTime(DateTime { date, hour, minute, second, micros, offset }))
}

/// Whether the implicit resolver tags `text` as a timestamp: a bare date needs two-digit fields.
pub fn is_implicit(text: &str) -> bool {
    match parse(text) {
        Some(Timestamp::Date(_)) => text.trim_end_matches('\n').len() == 10,
        parsed => parsed.is_some(),
    }
}

pub fn construct(text: &str) -> Result<Timestamp> {
    let Some(parsed) = parse(text) else {
        return crash("AttributeError", "'NoneType' object has no attribute 'groupdict'");
    };
    match &parsed {
        Timestamp::Date(date) => date.check()?,
        Timestamp::DateTime(t) => t.check()?,
    }
    Ok(parsed)
}

impl Date {
    fn is_leap(&self) -> bool {
        self.year.is_multiple_of(4) && (!self.year.is_multiple_of(100) || self.year.is_multiple_of(400))
    }

    fn check(&self) -> Result<()> {
        let Date { year, month, day } = *self;
        if year == 0 {
            return crash("ValueError", "year must be in 1..9999, not 0");
        }
        let last = match month {
            2 => 28 + u32::from(self.is_leap()),
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return crash("ValueError", format!("month must be in 1..12, not {month}")),
        };
        if (1..=last).contains(&day) {
            return Ok(());
        }
        crash("ValueError", format!("day {day} must be in range 1..{last} for month {month} in year {year}"))
    }

    /// Days since 0000-03-01 in the proleptic Gregorian calendar.
    fn days(&self) -> i64 {
        let (y, m) = if self.month > 2 { (self.year, self.month - 3) } else { (self.year - 1, self.month + 9) };
        i64::from(y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + self.day - 1)
    }
}

impl DateTime {
    fn check(&self) -> Result<()> {
        // The time zone is built before the datetime, so its error wins.
        if let Some(offset) = self.offset
            && offset.abs() >= 24 * 60
        {
            return crash(
                "ValueError",
                format!(
                    "offset must be a timedelta strictly between -timedelta(hours=24) and timedelta(hours=24), not {}",
                    timedelta_repr(offset)
                ),
            );
        }
        self.date.check()?;
        for (name, value, last) in [("hour", self.hour, 23), ("minute", self.minute, 59), ("second", self.second, 59)] {
            if value > last {
                return crash("ValueError", format!("{name} must be in 0..{last}, not {value}"));
            }
        }
        Ok(())
    }

    /// Microseconds that decide equality, and whether they are UTC; aware and naive values never compare equal.
    pub fn instant(&self) -> (i64, bool) {
        let minutes = i64::from(self.hour * 60 + self.minute) - i64::from(self.offset.unwrap_or(0));
        let seconds = (self.date.days() * 1440 + minutes) * 60 + i64::from(self.second);
        (seconds * 1_000_000 + i64::from(self.micros), self.offset.is_some())
    }
}

fn timedelta_repr(minutes: i32) -> String {
    let (days, seconds) = (minutes.div_euclid(1440), minutes.rem_euclid(1440) * 60);
    if seconds == 0 {
        format!("datetime.timedelta(days={days})")
    } else {
        format!("datetime.timedelta(days={days}, seconds={seconds})")
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {:02}:{:02}:{:02}", self.date, self.hour, self.minute, self.second)?;
        if self.micros > 0 {
            write!(f, ".{:06}", self.micros)?;
        }
        let Some(offset) = self.offset else { return Ok(()) };
        let sign = if offset < 0 { '-' } else { '+' };
        write!(f, "{sign}{:02}:{:02}", offset.abs() / 60, offset.abs() % 60)
    }
}
