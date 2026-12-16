//! Local wall-clock time, as seconds since 1970-01-01 00:00 local.
//!
//! Wall time is deliberate: "3pm" stays 3pm across travel and DST changes.

use serde::{Deserialize, Serialize};

pub type Stamp = i64;
pub const MIN: i64 = 60;
pub const HOUR: i64 = 60 * MIN;
pub const DAY: i64 = 24 * HOUR;

pub const MONTHS: [&str; 12] = [
    "january", "february", "march", "april", "may", "june",
    "july", "august", "september", "october", "november", "december",
];
pub const WEEKDAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

/// Days since the epoch for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `None` for dates that do not exist, such as Feb 30.
pub fn date(y: i64, m: i64, d: i64) -> Option<i64> {
    if !(1970..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    (civil_from_days(days) == (y, m, d)).then_some(days)
}

pub fn at(y: i64, m: i64, d: i64, hour: i64, min: i64) -> Stamp {
    days_from_civil(y, m, d) * DAY + hour * HOUR + min * MIN
}

pub fn day_of(t: Stamp) -> i64 {
    t.div_euclid(DAY)
}

/// Monday is 0.
pub fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

/// The daily window in which flexible nudges may appear. May wrap past midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hours {
    /// Minutes after midnight.
    pub start: i64,
    pub end: i64,
}

impl Default for Hours {
    fn default() -> Self {
        Self { start: 9 * 60, end: 22 * 60 }
    }
}

impl Hours {
    fn len(self) -> i64 {
        match (self.end - self.start).rem_euclid(24 * 60) {
            0 => DAY,
            minutes => minutes * MIN,
        }
    }

    /// The day `t` belongs to: 1am belongs to the previous day if hours run 9am-2am.
    pub fn logical_day(self, t: Stamp) -> i64 {
        let today = day_of(t);
        if t < self.end_of(today - 1) { today - 1 } else { today }
    }

    pub fn start_of(self, day: i64) -> Stamp {
        day * DAY + self.start * MIN
    }

    pub fn end_of(self, day: i64) -> Stamp {
        self.start_of(day) + self.len()
    }

    pub fn contains(self, t: Stamp) -> bool {
        (t - self.start * MIN).rem_euclid(DAY) < self.len()
    }

    /// `t` itself if that is within hours, else `margin` before the hours last closed.
    pub fn active_by(self, t: Stamp, margin: i64) -> Stamp {
        if self.contains(t) {
            return t;
        }
        let day = self.logical_day(t);
        let closed = if t >= self.end_of(day) { self.end_of(day) } else { self.end_of(day - 1) };
        closed - margin
    }

    /// Active seconds between two moments.
    pub fn between(self, from: Stamp, to: Stamp) -> i64 {
        if to <= from {
            return 0;
        }
        let elapsed = |t: Stamp| {
            let shifted = t - self.start * MIN;
            shifted.div_euclid(DAY) * self.len() + shifted.rem_euclid(DAY).min(self.len())
        };
        elapsed(to) - elapsed(from)
    }
}

/// How dates and times are written in the user's locale.
#[derive(Debug, Clone, Copy, Default)]
pub struct Locale {
    pub day_first: bool,
    pub h24: bool,
}

impl Locale {
    pub fn clock(self, t: Stamp) -> String {
        let minutes = t.rem_euclid(DAY) / MIN;
        let (h, m) = (minutes / 60, minutes % 60);
        if self.h24 {
            return format!("{h:02}:{m:02}");
        }
        let suffix = if h < 12 { "am" } else { "pm" };
        let h = if h % 12 == 0 { 12 } else { h % 12 };
        if m == 0 { format!("{h}{suffix}") } else { format!("{h}:{m:02}{suffix}") }
    }

    /// "Dec 20" or "20 Dec".
    pub fn date(self, day: i64) -> String {
        let (_, m, d) = civil_from_days(day);
        let month = capitalized(&MONTHS[(m - 1) as usize][..3]);
        if self.day_first { format!("{d} {month}") } else { format!("{month} {d}") }
    }

    pub fn day(self, day: i64, today: i64) -> String {
        match day - today {
            0 => "today".into(),
            1 => "tomorrow".into(),
            -1 => "yesterday".into(),
            2..=6 => capitalized(&WEEKDAYS[weekday(day) as usize][..3]),
            _ => {
                let y = civil_from_days(day).0;
                let mut text = self.date(day);
                if y != civil_from_days(today).0 {
                    text += &format!(" {y}");
                }
                text
            }
        }
    }

    pub fn moment(self, t: Stamp, now: Stamp) -> String {
        format!("{} {}", self.day(day_of(t), day_of(now)), self.clock(t))
    }
}

fn capitalized(word: &str) -> String {
    format!("{}{}", word[..1].to_ascii_uppercase(), &word[1..])
}

pub fn span(seconds: i64) -> String {
    let minutes = (seconds.max(0) + MIN - 1) / MIN;
    match minutes {
        0..60 => format!("{minutes}m"),
        60..1440 if minutes % 60 == 0 || minutes >= 600 => format!("{}h", minutes / 60),
        60..1440 => format!("{}h {}m", minutes / 60, minutes % 60),
        _ => format!("{}d", minutes / 1440),
    }
}
