//! The time that's left, and what has been done with the time that's gone.

use super::{Action, View};
use crate::deer::Mood;
use crate::ui::{rect, Font, Ink, Look, Shape};
use remindeer_core::model::State;
use remindeer_core::stats::{self, Phase, TimeLeft};
use remindeer_core::time::{self, Locale, Stamp, HOUR};
use remindeer_core::quotes;

const W: i32 = 760;
const H: i32 = 592;
const RIGHT: i32 = 226;
/// A year starting on a Sunday, if it's a leap year, touches 54 weeks.
const PITCH: i32 = 13;
const CELL: i32 = 11;
const GRID: (i32, i32) = (46, 318);
const RECENT: i64 = 14;

#[derive(Debug, Clone, Default)]
pub struct Stats {
    /// `None` follows the current year.
    pub year: Option<i64>,
}

impl Stats {
    pub fn view(&self, state: &State, now: Stamp, locale: Locale) -> View {
        let hours = state.settings.hours;
        let today = hours.logical_day(now);
        let left = stats::time_left(hours, now);
        let quote = state.settings.quotes.then(|| quotes::of_day(today));
        let mut v = View::new(W, H + quote.map_or(0, |q| super::quote_height(q, W - 48) + 8));

        v.text(rect(24, 12, 130, 28), "Your time", Font::Title, Ink::Normal);
        let (opens, closes) = (locale.clock(hours.start_of(today)), locale.clock(hours.end_of(today)));
        let basis = format!("counting only your active hours, {opens} to {closes}");
        v.text(rect(152, 12, 420, 30), basis, Font::Small, Ink::Dim);

        today_ring(&mut v, &left, &opens, &closes);
        rest_of_year(&mut v, &left);
        year_of_days(&mut v, state, self.year.unwrap_or(left.year), today, locale);
        progress(&mut v, state, now);
        recent(&mut v, state, today, locale);

        if let Some(quote) = quote {
            super::add_quote(&mut v, rect(24, H, W - 48, 0), quote);
        }
        v.corner("Close", Action::Close);
        v
    }
}

fn today_ring(v: &mut View, left: &TimeLeft, opens: &str, closes: &str) {
    let share = 1.0 - left.today.spent;
    v.mark(rect(28, 56, 168, 168), Shape::Ring(share), format!("{} of today is left", percent(share)));
    v.centered(rect(46, 106, 132, 40), time_text(left.today.active_left), Font::Big, Ink::Normal);
    let (label, below) = match left.phase {
        Phase::Ahead => ("ahead today", format!("starts at {opens}")),
        Phase::Running => ("left today", format!("until {closes}")),
        Phase::Over => ("left today", format!("ended at {closes}")),
    };
    v.centered(rect(52, 144, 120, 22), label, Font::Small, Ink::Dim);
    v.centered(rect(12, 228, 200, 22), below, Font::Small, Ink::Dim);
}

fn rest_of_year(v: &mut View, left: &TimeLeft) {
    v.text(rect(RIGHT, 56, 300, 22), format!("Left in {}, after today", left.year), Font::Bold, Ink::Normal);
    let decimal = |n: f32| if n < 10.0 { format!("{n:.1}") } else { format!("{}", n as i64) };
    let counts = [
        (left.days.to_string(), if left.days == 1 { "day" } else { "days" }),
        (decimal(left.weeks), "weeks"),
        (decimal(left.months), "months"),
        (left.weekends.to_string(), if left.weekends == 1 { "weekend" } else { "weekends" }),
    ];
    for ((number, label), i) in counts.into_iter().zip(0..) {
        let x = RIGHT + i * 128;
        v.text(rect(x, 80, 120, 38), number, Font::Big, Ink::Normal);
        v.text(rect(x, 116, 120, 18), label, Font::Small, Ink::Dim);
    }

    let spans = [("This week", left.this_week), ("This month", left.this_month), ("This year", left.this_year)];
    for ((label, span), i) in spans.into_iter().zip(0..) {
        let (y, share) = (148 + i * 26, 1.0 - span.spent);
        v.text(rect(RIGHT, y, 76, 22), label, Font::Small, Ink::Dim);
        v.mark(rect(RIGHT + 80, y + 7, 280, 8), Shape::Meter(share), format!("{} left", percent(share)));
        let value = format!("{} left ({})", time_text(span.active_left), percent(share));
        v.text(rect(RIGHT + 372, y, 136, 22), value, Font::Small, Ink::Normal);
    }

    let cost = format!("An hour put off every day adds up to {} of your active days a year.", left.hour_a_day_costs);
    v.text(rect(RIGHT, 230, W - RIGHT - 16, 24), cost, Font::Bold, Ink::Normal);
}

fn year_of_days(v: &mut View, state: &State, year: i64, today: i64, locale: Locale) {
    let (first, after) = (stats::month_start(year, 1), stats::month_start(year + 1, 1));
    let in_year = || state.history.iter().filter(move |r| r.done > 0 && (first..after).contains(&r.day));
    let done: u64 = in_year().map(|r| u64::from(r.done)).sum();

    v.text(rect(24, 268, 136, 26), format!("Every day of {year}"), Font::Bold, Ink::Normal);
    let summary = format!("{} done on {}", done, plural(in_year().count() as u64, "day"));
    v.text(rect(162, 268, 300, 26), summary, Font::Small, Ink::Dim);

    let current = stats::year_of(today);
    let earliest = state.history.first().map_or(current, |r| stats::year_of(r.day));
    if year > earliest {
        v.button(rect(W - 214, 268, 96, 26), "Previous year", Look::Quiet, Action::Year(year - 1));
    }
    if year < current {
        v.button(rect(W - 112, 268, 96, 26), "Next year", Look::Quiet, Action::Year(year + 1));
    }

    let lead = time::weekday(first);
    let place = |day: i64| {
        let index = day - first + lead;
        (GRID.0 + (index / 7) as i32 * PITCH, GRID.1 + (index % 7) as i32 * PITCH)
    };
    for month in 1..=12 {
        let name = capitalized(&time::MONTHS[(month - 1) as usize][..3]);
        v.text(rect(place(stats::month_start(year, month)).0, 298, 40, 18), name, Font::Small, Ink::Dim);
    }
    for (name, row) in [("Mon", 0), ("Wed", 2), ("Fri", 4)] {
        v.text(rect(14, GRID.1 + row * PITCH - 3, 30, 17), name, Font::Small, Ink::Dim);
    }
    for day in first..after {
        let done = stats::record(&state.history, day).done;
        let level = (day <= today).then(|| stats::level(done));
        let what = if day > today { "still to spend".to_owned() } else { format!("{done} done") };
        let tip = format!("{}: {what}", day_name(day, today, locale));
        let (x, y) = place(day);
        v.mark(rect(x, y, CELL, CELL), Shape::Cell { level, today: day == today }, tip);
    }

    let y = 416;
    let mut x = GRID.0;
    v.mark(rect(x, y + 5, CELL, CELL), Shape::Cell { level: None, today: false }, "");
    v.text(rect(x + 16, y, 100, 20), "still to spend", Font::Small, Ink::Dim);
    x += 112;
    v.mark(rect(x, y + 5, CELL, CELL), Shape::Cell { level: None, today: true }, "");
    v.text(rect(x + 16, y, 60, 20), "today", Font::Small, Ink::Dim);
    x = 498;
    v.text(rect(x - 40, y, 38, 20), "Done", Font::Small, Ink::Dim);
    for (label, level) in ["0", "1", "2-3", "4-5", "6+"].into_iter().zip(0..) {
        v.mark(rect(x, y + 5, CELL, CELL), Shape::Cell { level: Some(level), today: false }, "");
        v.text(rect(x + 15, y, 28, 20), label, Font::Small, Ink::Dim);
        x += 46;
    }
}

fn progress(v: &mut View, state: &State, now: Stamp) {
    let totals = stats::totals(state, now);
    let rank = stats::rank(totals.points);
    let x = if state.settings.mascot {
        v.deer(rect(20, 454, 70, 70), Mood::Grown(rank.level));
        100
    } else {
        24
    };
    v.text(rect(x, 452, 250, 28), rank.name, Font::Title, Ink::Normal);
    let share = format!("{} of the way through {}", percent(rank.progress), rank.name);
    v.mark(rect(x, 484, 360 - x, 8), Shape::Meter(rank.progress), share);
    let next = match rank.next {
        Some((name, needed)) => format!("{} to {name}", plural(needed.into(), "point")),
        None => "As high as the antlers go".to_owned(),
    };
    v.text(rect(x, 494, 280, 20), next, Font::Small, Ink::Normal);
    v.text(rect(x, 512, 280, 20), "Hard and dreaded work earns more", Font::Small, Ink::Dim);

    let streak = match totals.streak {
        0 => "No streak yet. One task starts one.".to_owned(),
        n => format!("{} running  ·  best {}", plural(n.into(), "day"), totals.best),
    };
    v.text(rect(24, 538, 360, 22), streak, Font::Bold, Ink::Normal);
    let focused = time_text(totals.minutes as i64 * time::MIN);
    let all_time = format!("{} done  ·  {} hard or dreaded  ·  {focused} focused", totals.done, totals.hard);
    v.text(rect(24, 560, 370, 20), all_time, Font::Small, Ink::Dim);
}

fn recent(v: &mut View, state: &State, today: i64, locale: Locale) {
    let (left, slot, base, tallest) = (412, 23, 552, 56);
    v.text(rect(left, 452, 320, 24), "Done in the last 14 days", Font::Bold, Ink::Normal);
    let days: Vec<(i64, u32)> =
        (today + 1 - RECENT..=today).map(|day| (day, stats::record(&state.history, day).done)).collect();
    let most = days.iter().map(|d| d.1).max().unwrap_or(0);
    let top = most.max(4);
    let labelled = days.iter().rposition(|d| d.1 == most && most > 0);

    for (i, (day, done)) in days.iter().copied().enumerate() {
        let x = left + i as i32 * slot;
        let share = done as f32 / top as f32;
        let tip = format!("{}: {done} done", day_name(day, today, locale));
        v.mark(rect(x, base - tallest, 15, tallest), Shape::Bar(share), tip);
        // Always there, so the layout keeps its shape as the numbers change.
        let label = if Some(i) == labelled || (day == today && done > 0) { done.to_string() } else { String::new() };
        let above = base - (share * tallest as f32) as i32 - 17;
        v.centered(rect(x - 4, above, 23, 16), label, Font::Small, Ink::Normal);
    }
    v.mark(rect(left, base, slot * RECENT as i32 - 8, 1), Shape::Rule, "");
    v.text(rect(left, base + 4, 80, 18), locale.date(today + 1 - RECENT), Font::Small, Ink::Dim);
    v.centered(rect(left + slot * (RECENT as i32 - 1) - 18, base + 4, 52, 18), "today", Font::Small, Ink::Dim);
}

fn capitalized(word: &str) -> String {
    format!("{}{}", word[..1].to_ascii_uppercase(), &word[1..])
}

fn day_name(day: i64, today: i64, locale: Locale) -> String {
    if day == today {
        return "Today".to_owned();
    }
    let weekday = capitalized(&time::WEEKDAYS[time::weekday(day) as usize][..3]);
    format!("{weekday} {}", locale.date(day))
}

fn plural(n: u64, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn percent(share: f32) -> String {
    format!("{}%", (share * 100.0).round() as i32)
}

/// Like `time::span`, but never in days: "days" here would be read as whole days, and these are active hours.
fn time_text(seconds: i64) -> String {
    if seconds < 10 * HOUR {
        return time::span(seconds);
    }
    let hours = seconds / HOUR;
    if hours < 1000 { format!("{hours}h") } else { format!("{},{:03}h", hours / 1000, hours % 1000) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Item;
    use remindeer_core::stats::Record;

    fn cells(view: &View) -> Vec<(Option<u8>, bool)> {
        view.items
            .iter()
            .filter_map(|item| match item {
                Item::Mark { shape: Shape::Cell { level, today }, tip, .. } if !tip.is_empty() => Some((*level, *today)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_day_of_the_year_is_past_today_or_to_spend() {
        let now = time::at(2026, 12, 14, 15, 0);
        let mut state = State::default();
        state.history.push(Record { day: time::day_of(now) - 1, done: 2, ..Record::default() });
        let cells = cells(&Stats::default().view(&state, now, Locale::default()));
        assert_eq!(cells.len(), 365);
        assert_eq!(cells.iter().filter(|c| c.0.is_none()).count(), 17);
        assert_eq!(cells.iter().position(|c| c.1), Some(347));
        assert_eq!(cells[346].0, Some(2));
    }

    #[test]
    fn everything_stays_inside_the_window_in_every_year() {
        let state = State::default();
        for year in 2026..2056 {
            let view = Stats::default().view(&state, time::at(year, 6, 1, 12, 0), Locale::default());
            for item in &view.items {
                let r = item.rect();
                assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= view.w && r.y + r.h <= view.h, "{year}: {item:?}");
            }
        }
    }

    #[test]
    fn long_stretches_are_in_hours() {
        assert_eq!(time_text(13 * HOUR), "13h");
        assert_eq!(time_text(24 * HOUR), "24h");
        assert_eq!(time_text(4745 * HOUR), "4,745h");
    }
}
