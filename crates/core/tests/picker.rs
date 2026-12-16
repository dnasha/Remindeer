mod common;
use common::*;
use remindeer_core::{actions, model::State, pick::{self, Role}};

fn ids(state: &State, now: i64) -> Vec<u64> {
    pick::pick(state, now, Default::default()).iter().map(|c| c.id).collect()
}

#[test]
fn spec_example() {
    let (mut s, now) = (State::default(), at(0, 13, 0));
    let taxes = add(&mut s, "taxes soon hard dread", now - 6 * 86_400);
    let report = add(&mut s, "send report by 5pm 1h", now);
    let reply = add(&mut s, "reply to Sam soon trivial", now);
    let c = pick::pick(&s, now, Default::default());
    assert_eq!(c.iter().map(|c| c.id).collect::<Vec<_>>(), [report, reply, taxes]);
    assert_eq!(c[0].reason, "due in 4h, about 1h");
    assert_eq!(c[1].reason, "5 min win");
    assert_eq!(c[2].reason, "waiting 6 days, 10 min step");
}

#[test]
fn easiest_leads_when_nothing_is_critical() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    add(&mut s, "novel soon brutal", now);
    let easy = add(&mut s, "water plants someday trivial keen", now);
    add(&mut s, "tidy desk soon", now);
    assert_eq!(ids(&s, now)[0], easy);
}

#[test]
fn pile_ups_are_critical_before_any_single_task_is() {
    let (mut one, now) = (State::default(), at(0, 10, 0));
    add(&mut one, "a by tomorrow 8pm 1h", now);
    assert!(pick::assess(&one, now).critical.is_empty());

    let mut many = State::default();
    for name in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        add(&mut many, &format!("{name} by tomorrow 8pm 1h"), now);
    }
    assert_eq!(pick::assess(&many, now).critical.len(), 8);
}

#[test]
fn impossible_tasks_do_not_poison_the_rest() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let huge = add(&mut s, "thesis by 2pm 40h", now);
    let fine = add(&mut s, "stretch tomorrow 5m", now);
    let load = pick::assess(&s, now);
    assert_eq!(load.needs_decision, [huge]);
    assert!(!load.critical.contains(&fine));
}

#[test]
fn overload_is_about_the_pile() {
    let (mut s, now) = (State::default(), at(0, 13, 0));
    add(&mut s, "a by 5pm 3h", now);
    assert!(!pick::assess(&s, now).overloaded);
    add(&mut s, "b by 5pm 1h", now);
    assert!(pick::assess(&s, now).overloaded);
}

#[test]
fn every_fourth_screen_lets_other_work_through() {
    let (mut s, now) = (State::default(), at(0, 17, 0));
    for name in ["a", "b", "c"] {
        add(&mut s, &format!("{name} by 9pm 30m"), now);
    }
    add(&mut s, "quick thing someday trivial", now);
    let hard = add(&mut s, "big scary thing someday brutal", now);
    for screen in 0..8 {
        let c = pick::pick(&s, now, Default::default());
        assert_eq!(c[0].role, Role::Pressing);
        assert_eq!(c.iter().any(|c| c.id == hard), screen % 4 == 3, "screen {screen}");
        pick::mark_shown(&mut s, &c, now);
    }
}

#[test]
fn hard_tasks_rotate_instead_of_one_hogging_the_slot() {
    let (mut s, mut now) = (State::default(), at(0, 9, 0));
    let all: Vec<u64> = (0..6).map(|i| add(&mut s, &format!("project{i} someday brutal"), now)).collect();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..24 {
        let c = pick::pick(&s, now, Default::default());
        seen.extend(c.iter().map(|c| c.id));
        pick::mark_shown(&mut s, &c, now);
        now += 3 * 3600;
    }
    assert_eq!(seen.len(), all.len());
}

#[test]
fn only_what_fits_before_an_event() {
    let (mut s, now) = (State::default(), at(0, 13, 0));
    add(&mut s, "write chapter soon 2h", now);
    add(&mut s, "dentist at 1:12pm", now);
    assert_eq!(pick::pick(&s, now, Default::default())[0].step, Some(12));
    assert!(pick::pick(&s, at(0, 13, 8), Default::default()).is_empty());
}

#[test]
fn events_and_hidden_tasks_are_not_choices() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    add(&mut s, "dentist at 4pm", now);
    let hidden = add(&mut s, "tidy soon", now);
    actions::snooze(&mut s, hidden, now + 3600, now);
    assert!(ids(&s, now).is_empty());
    assert_eq!(ids(&s, now + 3600), [hidden]);
}

#[test]
fn a_started_now_is_no_longer_urgent() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "a now", now);
    actions::start(&mut s, id, None, now);
    assert!(!pick::assess(&s, now).is_urgent(&s.tasks[0]));
}

#[test]
fn a_pile_of_now_does_not_hide_a_deadline() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    add(&mut s, "a now", now);
    add(&mut s, "b now", now);
    let deadline = add(&mut s, "report by 2pm 1h", now);
    add(&mut s, "q soon trivial", now);
    assert!(ids(&s, now).contains(&deadline));
}

#[test]
fn overdue_work_gets_a_turn() {
    let mut s = State::default();
    let overdue = add(&mut s, "invoice by 1:05pm 30m", at(0, 13, 0) - 5);
    let now = at(0, 16, 0);
    for line in ["a by 8pm 1h", "b by 8pm 1h", "q soon trivial", "h soon hard"] {
        add(&mut s, line, now);
    }
    let seen = (0..16).any(|i| {
        let t = now + i * 600;
        let c = pick::pick(&s, t, Default::default());
        pick::mark_shown(&mut s, &c, t);
        c.iter().any(|c| c.id == overdue)
    });
    assert!(seen);
}

#[test]
fn medium_tasks_rotate() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let all: Vec<u64> = (0..5).map(|i| add(&mut s, &format!("job{i} soon 1h"), now)).collect();
    let mut seen = std::collections::BTreeSet::new();
    for day in 0..60 {
        let t = now + day * 86_400;
        let c = pick::pick(&s, t, Default::default());
        seen.extend(c.iter().map(|c| c.id));
        pick::mark_shown(&mut s, &c, t);
    }
    assert_eq!(seen.len(), all.len());
}

#[test]
fn a_breather_is_not_filled_with_critical_chips() {
    let (mut s, now) = (State::default(), at(0, 17, 0));
    for i in 0..3 {
        add(&mut s, &format!("c{i} by 9pm 20m hard"), now);
    }
    let other = add(&mut s, "big someday brutal", now);
    let seen = (0..4).any(|_| {
        let c = pick::pick(&s, now, Default::default());
        pick::mark_shown(&mut s, &c, now);
        c.iter().any(|c| c.id == other)
    });
    assert!(seen);
}

#[test]
fn what_cannot_fit_in_hours_needs_a_decision_until_shortened() {
    let (mut s, now) = (State::default(), at(0, 20, 0));
    let id = add(&mut s, "deck by tomorrow 11am 10h", now);
    assert_eq!(pick::assess(&s, now).needs_decision, [id]);
    let original = actions::Draft::of(&s.tasks[0]);
    let shorter = actions::Draft { minutes: Some(60), ..original.clone() };
    actions::edit(&mut s, id, &original, shorter, now);
    assert!(pick::assess(&s, now).needs_decision.is_empty());
}

#[test]
fn a_day_ending_at_midnight_is_still_that_day() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    s.settings.hours.end = 0;
    let mut cx = cx(now);
    cx.hours = s.settings.hours;
    let timing = remindeer_core::parse::parse_when("tomorrow", &cx).unwrap();
    actions::add(&mut s, actions::Draft { title: "x".into(), timing, ..Default::default() }, now - 1);
    assert!(pick::pick(&s, now, Default::default())[0].reason.starts_with("due tomorrow"));
}
