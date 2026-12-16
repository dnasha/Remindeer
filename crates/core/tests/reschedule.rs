//! Moving, snoozing and editing.

mod common;
use common::*;
use remindeer_core::actions::{self, Draft, Pick};
use remindeer_core::engine::{self, Env};
use remindeer_core::model::{Kind, State, When};
use remindeer_core::parse::{self, Timing};
use remindeer_core::time::{DAY, HOUR, MIN};

fn first_nudge(s: &State, from: i64, to: i64) -> Option<i64> {
    (0..=(to - from) / MIN).map(|m| from + m * MIN).find(|t| engine::tick(s, *t, &Env::default()).show.is_some())
}

fn typed(text: &str, now: i64) -> Timing {
    parse::parse_when(text, &cx(now)).unwrap()
}

#[test]
fn naming_a_time_does_not_make_an_event() {
    let now = at(0, 10, 0);
    for line in ["report by thursday 5pm 4h", "tidy soon"] {
        let mut s = State::default();
        let id = add(&mut s, line, now);
        actions::move_to(&mut s, id, typed("fri 3pm", now), now);
        assert_eq!(s.tasks[0].kind, Kind::By, "{line}");
    }
}

#[test]
fn moving_to_tomorrow_means_its_morning() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "tidy soon", now);
    actions::move_to(&mut s, id, typed("tomorrow", now), now);
    assert_eq!(first_nudge(&s, now, at(3, 12, 0)), Some(at(1, 9, 0)));
}

#[test]
fn a_moved_event_keeps_its_clock() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "call at 3pm", now);
    let options = actions::time_options(&s, id, Pick::Move, now);
    assert!(options.contains(&("Tomorrow", at(1, 15, 0))));
    actions::move_to(&mut s, id, typed("tomorrow", now), now);
    assert_eq!(s.tasks[0].when.due(), Some(at(1, 15, 0)));
}

#[test]
fn typed_days_wake_at_a_useful_time() {
    let now = at(0, 10, 0);
    let wake = |text| actions::wake_time(typed(text, now).when, Default::default(), now);
    assert_eq!(wake("next week"), Some(at(7, 9, 0)));
    assert_eq!(wake("this week"), Some(at(1, 9, 0)));
    assert_eq!(wake("tonight"), Some(at(0, 19, 0)));
    assert_eq!(wake("friday"), Some(at(4, 9, 0)));
}

#[test]
fn snoozes_end_on_time() {
    let now = at(0, 10, 0);
    let mut soon = State::default();
    let id = add(&mut soon, "tidy soon", now);
    actions::snooze(&mut soon, id, now + 30 * MIN, now);
    assert!(first_nudge(&soon, now, now + 4 * HOUR).unwrap() <= now + 31 * MIN);

    let mut someday = State::default();
    let id = add(&mut someday, "cello someday", now);
    actions::not_now(&mut someday, id, now);
    assert!(first_nudge(&someday, now, now + 5 * HOUR).unwrap() <= now + 61 * MIN);

    let (mut late, night) = (State::default(), at(0, 23, 30));
    let id = add(&mut late, "pill now", night);
    actions::not_now(&mut late, id, night);
    assert!(first_nudge(&late, night, night + 2 * HOUR).is_some());
}

#[test]
fn snoozes_leave_time_before_the_deadline() {
    let (mut s, now) = (State::default(), at(0, 14, 20));
    let id = add(&mut s, "report by 3pm 30m", now - 2 * HOUR);
    actions::not_now(&mut s, id, now);
    assert!(first_nudge(&s, now, now + 2 * HOUR).unwrap() < at(0, 15, 0));

    let (mut s, now) = (State::default(), at(0, 21, 30));
    let id = add(&mut s, "bill today 5m", now - 5 * HOUR);
    actions::snooze(&mut s, id, at(0, 23, 0), now);
    assert!(first_nudge(&s, now, at(0, 23, 59)).is_some());

    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "report today", now);
    let (_, until) = actions::time_options(&s, id, Pick::Blocked, now)[0];
    actions::snooze(&mut s, id, until, now);
    assert!(first_nudge(&s, now, at(0, 22, 0)).is_some(), "hidden until overdue");
}

#[test]
fn every_offered_snooze_is_honored() {
    let now = at(0, 10, 0);
    for line in ["report by 3pm 1h", "report by 11am 30m", "report tomorrow", "report by fri 5pm 2h"] {
        let mut s = State::default();
        let id = add(&mut s, line, now);
        for (label, until) in actions::time_options(&s, id, Pick::Snooze, now) {
            let mut copy = s.clone();
            actions::snooze(&mut copy, id, until, now);
            assert_eq!(copy.tasks[0].hidden_until, Some(until), "{line}: {label}");
        }
    }
}

#[test]
fn leaving_a_session_keeps_the_work() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "essay soon 2h", now);
    actions::start(&mut s, id, None, now);
    actions::snooze(&mut s, id, now + 2 * HOUR, now + 25 * MIN);
    assert_eq!(s.tasks[0].worked, 25);
}

#[test]
fn an_open_edit_does_not_undo_a_move() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "report by 2pm", now);
    let original = Draft::of(&s.tasks[0]);
    let moved = now + DAY + 4 * HOUR;
    actions::move_to(&mut s, id, Timing { kind: Kind::By, when: When::Exact(moved) }, now);
    let renamed = Draft { title: "report v2".into(), ..original.clone() };
    actions::edit(&mut s, id, &original, renamed, now);
    assert_eq!((s.tasks[0].title.as_str(), s.tasks[0].when.due()), ("report v2", Some(moved)));
}
