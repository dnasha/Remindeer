//! What has been done, and how much time is left to do the rest.

use crate::model::{State, Task};
use crate::time::{self, Hours, Stamp, DAY};
use serde::{Deserialize, Serialize};

/// One logical day with anything done on it. Kept for good: a year of them is about 30 KB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub day: i64,
    pub done: u32,
    pub hard: u32,
    pub points: u32,
    pub minutes: u32,
}

/// What finishing a task added, so restoring it can take exactly that away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credit {
    pub day: i64,
    pub points: u32,
    pub hard: bool,
}

/// Antlers grow with effort. Hard and dreaded work earns the most, so easy wins can't outrun it.
const RANKS: [(&str, u32); 7] =
    [("Fawn", 0), ("Button buck", 25), ("Spike", 75), ("Forkhorn", 175), ("Buck", 350), ("Royal", 700), ("Monarch", 1500)];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rank {
    pub name: &'static str,
    /// How grown the antlers are: 0 for a fawn.
    pub level: u8,
    /// The next rank and the points still needed for it.
    pub next: Option<(&'static str, u32)>,
    /// Through this rank, 0..=1.
    pub progress: f32,
}

pub fn rank(points: u32) -> Rank {
    let at = RANKS.iter().rposition(|(_, needed)| *needed <= points).unwrap_or(0);
    let (name, floor) = RANKS[at];
    match RANKS.get(at + 1) {
        Some(&(next, needed)) => Rank {
            name,
            level: at as u8,
            next: Some((next, needed - points)),
            progress: (points - floor) as f32 / (needed - floor) as f32,
        },
        None => Rank { name, level: at as u8, next: None, progress: 1.0 },
    }
}

pub fn effort(task: &Task) -> u32 {
    u32::from(task.difficulty) + if task.motivation <= 2 { 2 } else { 0 } + u32::from(task.must)
}

fn record_mut(history: &mut Vec<Record>, day: i64) -> &mut Record {
    let at = match history.binary_search_by_key(&day, |r| r.day) {
        Ok(at) => at,
        Err(at) => {
            history.insert(at, Record { day, ..Record::default() });
            at
        }
    };
    &mut history[at]
}

pub(crate) fn credit(history: &mut Vec<Record>, task: &Task, day: i64) -> Credit {
    let credit = Credit { day, points: effort(task), hard: task.is_hard_or_dreaded() };
    let record = record_mut(history, day);
    record.done = record.done.saturating_add(1);
    record.points = record.points.saturating_add(credit.points);
    record.hard = record.hard.saturating_add(u32::from(credit.hard));
    credit
}

pub(crate) fn take_back(history: &mut [Record], credit: Credit) {
    if let Ok(at) = history.binary_search_by_key(&credit.day, |r| r.day) {
        let record = &mut history[at];
        record.done = record.done.saturating_sub(1);
        record.points = record.points.saturating_sub(credit.points);
        record.hard = record.hard.saturating_sub(u32::from(credit.hard));
    }
}

pub(crate) fn worked(history: &mut Vec<Record>, day: i64, minutes: u32) {
    if minutes > 0 {
        let record = record_mut(history, day);
        record.minutes = record.minutes.saturating_add(minutes);
    }
}

pub fn record(history: &[Record], day: i64) -> Record {
    match history.binary_search_by_key(&day, |r| r.day) {
        Ok(at) => history[at],
        Err(_) => Record { day, ..Record::default() },
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub done: u64,
    pub hard: u64,
    pub points: u32,
    pub minutes: u64,
    /// Days running with something done. Today doesn't break it until it's over.
    pub streak: u32,
    pub best: u32,
}

pub fn totals(state: &State, now: Stamp) -> Totals {
    let mut t = Totals::default();
    let (mut run, mut previous) = (0, None);
    for r in &state.history {
        t.done += u64::from(r.done);
        t.hard += u64::from(r.hard);
        t.points = t.points.saturating_add(r.points);
        t.minutes += u64::from(r.minutes);
        if r.done > 0 {
            run = if previous == Some(r.day - 1) { run + 1 } else { 1 };
            previous = Some(r.day);
            t.best = t.best.max(run);
        }
    }
    let today = state.settings.hours.logical_day(now);
    let mut day = if record(&state.history, today).done > 0 { today } else { today - 1 };
    while record(&state.history, day).done > 0 {
        t.streak += 1;
        day -= 1;
    }
    t
}

/// How dark a day's tile is, 0..=4.
pub fn level(done: u32) -> u8 {
    match done {
        0 => 0,
        1 => 1,
        2..=3 => 2,
        4..=5 => 3,
        _ => 4,
    }
}

pub fn year_of(day: i64) -> i64 {
    time::civil_from_days(day).0
}

/// The first day of a month. Month 13 is next January.
pub fn month_start(year: i64, month: i64) -> i64 {
    let (year, month) = if month > 12 { (year + 1, month - 12) } else { (year, month) };
    time::days_from_civil(year, month, 1)
}

/// A stretch of days, measured in the hours that can be used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub active_left: i64,
    /// How much is gone, 0..=1.
    pub spent: f32,
}

fn stretch(hours: Hours, first: i64, after: i64, now: Stamp) -> Span {
    let (start, end) = (hours.start_of(first), hours.end_of(after - 1));
    let total = hours.between(start, end).max(1);
    let left = hours.between(now.clamp(start, end), end);
    Span { active_left: left, spent: 1.0 - left as f32 / total as f32 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Ahead,
    Running,
    Over,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeLeft {
    pub year: i64,
    pub phase: Phase,
    pub today: Span,
    pub this_week: Span,
    pub this_month: Span,
    pub this_year: Span,
    /// Whole days after today.
    pub days: i64,
    pub weeks: f32,
    pub months: f32,
    /// Saturdays after today.
    pub weekends: i64,
    pub days_in_year: i64,
    /// What an hour put off each day costs over this year, in days of active time.
    pub hour_a_day_costs: i64,
}

pub fn time_left(hours: Hours, now: Stamp) -> TimeLeft {
    let today = hours.logical_day(now);
    let (year, month, date) = time::civil_from_days(today);
    let monday = today - time::weekday(today);
    let (this_month, next_month) = (month_start(year, month), month_start(year, month + 1));
    let (new_year, next_year) = (month_start(year, 1), month_start(year + 1, 1));
    let in_month = next_month - this_month;
    let days = next_year - today - 1;
    let active_day = hours.end_of(today) - hours.start_of(today);

    TimeLeft {
        year,
        phase: if now < hours.start_of(today) {
            Phase::Ahead
        } else if now < hours.end_of(today) {
            Phase::Running
        } else {
            Phase::Over
        },
        today: stretch(hours, today, today + 1, now),
        this_week: stretch(hours, monday, monday + 7, now),
        this_month: stretch(hours, this_month, next_month, now),
        this_year: stretch(hours, new_year, next_year, now),
        days,
        weeks: days as f32 / 7.0,
        months: (12 - month) as f32 + (in_month - date) as f32 / in_month as f32,
        weekends: (today + 1..next_year).filter(|d| time::weekday(*d) == 5).count() as i64,
        days_in_year: next_year - new_year,
        hour_a_day_costs: ((next_year - new_year) * time::HOUR + active_day / 2) / active_day.clamp(1, DAY),
    }
}
