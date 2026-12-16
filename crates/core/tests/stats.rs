//! History, ranks, time left and quotes.

mod common;
use common::*;
use remindeer_core::actions;
use remindeer_core::model::{self, Mode, Outcome, State};
use remindeer_core::stats::{self, Phase};
use remindeer_core::time::{self, Hours, HOUR, MIN};

fn finish(s: &mut State, line: &str, now: i64) -> (u64, actions::Cheer) {
    let id = add(s, line, now);
    (id, actions::complete(s, id, Outcome::Done, now).unwrap())
}

#[test]
fn finishing_is_counted_and_restoring_takes_it_back() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let (id, _) = finish(&mut s, "taxes soon brutal dread !", now);
    let t = stats::totals(&s, now);
    assert_eq!((t.done, t.hard, t.points, t.streak), (1, 1, 8, 1));
    actions::restore(&mut s, id, at(3, 10, 0));
    let t = stats::totals(&s, now);
    assert_eq!((t.done, t.hard, t.points, t.streak, t.best), (0, 0, 0, 0, 0));
}

#[test]
fn dropping_earns_nothing() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "a soon brutal dread", now);
    let cheer = actions::complete(&mut s, id, Outcome::Dropped, now).unwrap();
    assert_eq!((stats::totals(&s, now).points, cheer.streak, cheer.promoted), (0, None, None));
    actions::restore(&mut s, id, now);
    assert_eq!(stats::totals(&s, now).done, 0);
}

#[test]
fn hard_work_outearns_easy_wins() {
    let now = at(0, 10, 0);
    let (mut easy, mut hard) = (State::default(), State::default());
    for _ in 0..5 {
        finish(&mut easy, "email soon trivial keen", now);
    }
    finish(&mut hard, "taxes soon brutal dread", now);
    assert!(stats::totals(&hard, now).points > stats::totals(&easy, now).points);
}

#[test]
fn today_does_not_break_a_streak_until_it_is_over() {
    let mut s = State::default();
    for day in [0, 1, 2, 5, 6] {
        finish(&mut s, "a soon", at(day, 12, 0));
    }
    let streak = |day, hour| stats::totals(&s, at(day, hour, 0)).streak;
    assert_eq!((streak(6, 20), streak(7, 20), streak(8, 10)), (2, 2, 0));
    assert_eq!(stats::totals(&s, at(8, 10, 0)).best, 3);
}

#[test]
fn late_nights_count_for_the_day_they_belong_to() {
    let mut s = State::default();
    s.settings.hours = Hours { start: 9 * 60, end: 2 * 60 };
    finish(&mut s, "a soon", at(1, 1, 0));
    assert_eq!(stats::record(&s.history, time::day_of(at(0, 12, 0))).done, 1);
}

#[test]
fn the_first_finish_of_a_day_and_each_new_rank_are_celebrated() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    assert_eq!(finish(&mut s, "a soon", now).1.streak, Some(1));
    assert_eq!(finish(&mut s, "b soon", now).1.streak, None);
    assert_eq!(finish(&mut s, "c soon", at(1, 10, 0)).1.streak, Some(2));
    let mut promoted = Vec::new();
    for _ in 0..12 {
        promoted.extend(finish(&mut s, "d soon brutal dread", at(1, 11, 0)).1.promoted);
    }
    assert_eq!(promoted, ["Button buck", "Spike"]);
}

#[test]
fn ranks_go_up_to_the_top() {
    assert_eq!((stats::rank(0).name, stats::rank(0).progress), ("Fawn", 0.0));
    assert_eq!(stats::rank(24).next, Some(("Button buck", 1)));
    assert_eq!(stats::rank(25).name, "Button buck");
    assert_eq!((stats::rank(u32::MAX).name, stats::rank(u32::MAX).next), ("Monarch", None));
}

#[test]
fn focus_time_is_counted_when_a_session_ends_in_done() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "essay soon 2h", now);
    actions::start(&mut s, id, None, now);
    actions::complete(&mut s, id, Outcome::Done, now + 12 * MIN);
    assert_eq!(stats::totals(&s, now).minutes, 12);
    assert!(s.nudge.focus.is_none());
}

#[test]
fn history_outlives_the_finished_list() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    for i in 0..70 {
        finish(&mut s, &format!("t{i} soon"), now);
    }
    assert_eq!((s.finished.len(), stats::totals(&s, now).done), (50, 70));
}

#[test]
fn files_from_before_stats_are_counted_once() {
    let mut s = State::default();
    finish(&mut s, "a soon", at(0, 10, 0));
    let (id, _) = finish(&mut s, "b soon hard", at(1, 10, 0));
    // What the older version wrote.
    s.history.clear();
    for f in &mut s.finished {
        f.credit = None;
    }
    s.sanitize();
    s.sanitize();
    assert_eq!((stats::totals(&s, at(1, 12, 0)).done, stats::totals(&s, at(1, 12, 0)).streak), (2, 2));
    actions::restore(&mut s, id, at(1, 12, 0));
    assert_eq!(stats::totals(&s, at(1, 12, 0)).done, 1);
}

#[test]
fn time_left_mid_afternoon() {
    let t = stats::time_left(Hours::default(), at(0, 15, 30));
    assert_eq!((t.year, t.phase, t.today.active_left), (2026, Phase::Running, 6 * HOUR + 30 * MIN));
    assert_eq!(t.this_week.active_left, 6 * HOUR + 30 * MIN + 6 * 13 * HOUR);
    assert_eq!((t.days, t.weekends, t.days_in_year, t.hour_a_day_costs), (17, 2, 365, 28));
    assert_eq!(t.this_month.active_left, t.this_year.active_left);
    assert!((t.today.spent - 0.5).abs() < 0.01 && (0.5..0.6).contains(&t.months));
}

#[test]
fn time_left_at_the_edges() {
    let hours = Hours::default();
    let early = stats::time_left(hours, at(0, 7, 0));
    assert_eq!((early.phase, early.today.active_left, early.today.spent), (Phase::Ahead, 13 * HOUR, 0.0));
    let late = stats::time_left(hours, at(0, 23, 0));
    assert_eq!((late.phase, late.today.active_left, late.today.spent), (Phase::Over, 0, 1.0));

    let last = stats::time_left(hours, at(17, 21, 0));
    assert_eq!((last.days, last.weekends, last.months, last.this_year.active_left), (0, 0, 0.0, HOUR));

    let around_the_clock = stats::time_left(Hours { start: 0, end: 0 }, at(0, 18, 0));
    assert_eq!((around_the_clock.phase, around_the_clock.today.active_left), (Phase::Running, 6 * HOUR));
    assert_eq!(around_the_clock.hour_a_day_costs, 15);

    let night_owl = Hours { start: 9 * 60, end: 2 * 60 };
    let t = stats::time_left(night_owl, time::at(2027, 1, 1, 1, 0));
    assert_eq!((t.year, t.days, t.today.active_left), (2026, 0, HOUR));
    assert_eq!(stats::time_left(hours, time::at(2028, 3, 1, 12, 0)).days_in_year, 366);
}

#[test]
fn appearance_survives_hand_edits() {
    for (text, mode) in [("dark", Mode::Dark), ("Light", Mode::Light), ("purple", Mode::System)] {
        assert_eq!(Mode::from(text.to_owned()), mode);
    }
    assert_eq!(model::parse_color("#6fA3e0"), Some(0x6FA3E0));
    for bad in ["", "#fff", "+12345", "#GGGGGG", "#1234567"] {
        assert_eq!(model::parse_color(bad), None, "{bad}");
    }
    let mut s = State::default();
    s.settings.accent = "orange".into();
    s.sanitize();
    assert_eq!(s.settings.accent, "#D99A62");
}

#[test]
fn quotes_are_short_varied_and_all_seen() {
    let all = remindeer_core::quotes::QUOTES;
    for (i, quote) in all.iter().enumerate() {
        assert!(quote.text.chars().count() <= 125, "{}", quote.text);
        assert_ne!(quote.author, all[(i + 1) % all.len()].author, "{}", quote.text);
        assert!(all[..i].iter().all(|q| q.text != quote.text));
        assert_eq!(remindeer_core::quotes::nth(i as u32), quote);
    }
}
