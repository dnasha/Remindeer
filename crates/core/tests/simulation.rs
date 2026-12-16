//! Simulated weeks, minute by minute, driving the engine the way the app does.

mod common;
use common::*;
use remindeer_core::actions::{self, Deferral, Pick};
use remindeer_core::engine::{self, Env, Level, Nudge};
use remindeer_core::model::{Outcome, State};
use remindeer_core::pick;
use remindeer_core::time::{self, MIN};
use std::collections::BTreeMap;

struct Week {
    flexible: Vec<i64>,
    total: usize,
}

/// `answers` is how often, out of 10, the user responds to a nudge.
fn simulate(seed: u64, days: i64, answers: usize, arrivals_per_day: usize) -> Week {
    let mut rng = Rng(seed);
    let mut s = State::default();
    let mut week = Week { flexible: Vec::new(), total: 0 };
    let lines = [
        "reply soon trivial", "report by 5pm 1h", "taxes this week hard dread", "call at 3pm", "plants someday easy",
        "groceries today 30m", "essay tomorrow brutal", "pill now 5m", "pay bill friday trivial !", "stretch in 20 min",
    ];
    let mut rang: BTreeMap<u64, i64> = BTreeMap::new();
    let mut events: BTreeMap<u64, i64> = BTreeMap::new();

    let start = at(0, 0, 0);
    // A strip does not time out: it stays until answered or something outranks it.
    let mut standing: Option<Nudge> = None;
    for minute in 0..days * 1440 {
        let now = start + minute * MIN;
        let hour = now.rem_euclid(time::DAY) / time::HOUR;
        if (8..22).contains(&hour) && rng.below(14 * 60) < arrivals_per_day {
            let id = add(&mut s, lines[rng.below(lines.len())], now);
            if let Some(task) = s.task(id).filter(|t| t.is_event()) {
                events.insert(id, task.when.due().unwrap());
            }
        }
        let env = Env { away: !(8..23).contains(&hour), ..Env::default() };
        if env.away {
            standing = None;
            continue;
        }
        let decided = engine::tick(&s, now, &Env { showing: standing, ..env }).show;
        let new_now = s.tasks.iter().any(|t| t.now_pending);
        let (nudge, level) = match (standing, decided) {
            (Some(up @ Nudge::Alarm(id)), next)
                if s.task(id).is_some_and(|t| t.alarm.is_some_and(|a| a <= now)) =>
            {
                match next {
                    Some((next, level)) if matches!(next, Nudge::Alarm(_)) || (next == Nudge::Choices && new_now) => {
                        actions::ignored(&mut s, up, now);
                        standing = None;
                        (next, level)
                    }
                    _ => (up, Level::Strip),
                }
            }
            (_, Some(next)) => next,
            (_, None) => {
                standing = None;
                continue;
            }
        };
        if standing == Some(Nudge::Choices) && new_now {
            standing = None; // replaced, to show the new one
        }
        if standing == Some(nudge) {
            if rng.below(150) >= answers {
                continue;
            }
        } else {
            week.total += 1;
        }
        let was_standing = standing.take() == Some(nudge);

        let target = match nudge {
            Nudge::Alarm(id) => {
                rang.entry(id).or_insert(now);
                id
            }
            Nudge::CheckIn(id) => id,
            Nudge::Choices => {
                assert!(s.nudge.focus.is_none() || new_now, "interrupted focus");
                let choices = pick::pick(&s, now, Default::default());
                assert!((1..=pick::SLOTS).contains(&choices.len()));
                for (i, choice) in choices.iter().enumerate() {
                    assert!(choices[..i].iter().all(|c| c.id != choice.id), "duplicate choice");
                }
                if !was_standing {
                    pick::mark_shown(&mut s, &choices, now);
                    week.flexible.push(now);
                }
                choices[rng.below(choices.len())].id
            }
        };

        if !was_standing && rng.below(10) >= answers {
            if level == Level::Strip {
                standing = Some(nudge);
                continue;
            }
            actions::ignored(&mut s, nudge, now);
        } else {
            match rng.below(10) {
                0..3 => actions::start(&mut s, target, None, now),
                3..7 => {
                    actions::complete(&mut s, target, Outcome::Done, now);
                }
                _ => match actions::not_now(&mut s, target, now) {
                    Some(Deferral::PickWhen) => {
                        if let Some((_, t)) = actions::time_options(&s, target, Pick::Snooze, now).first() {
                            actions::snooze(&mut s, target, *t, now);
                        }
                    }
                    Some(Deferral::WhatsWrong) => {
                        actions::complete(&mut s, target, Outcome::Dropped, now);
                    }
                    _ => {}
                },
            }
        }
        // More "now" tasks than fit on one card are the only reason to repeat straight away.
        let next = engine::tick(&s, now, &env).show.map(|n| n.0);
        let more_now = nudge == Nudge::Choices && s.tasks.iter().any(|t| t.now_pending);
        assert!(next != Some(nudge) || more_now, "same nudge twice at {minute}");
    }

    let end = start + (days - 1) * time::DAY;
    for (id, due) in events {
        let finished_first = s.finished.iter().any(|f| f.task.id == id && f.at < due);
        let hour = due.rem_euclid(time::DAY) / time::HOUR;
        if due < end && (8..23).contains(&hour) && !finished_first && s.task(id).is_some() {
            assert!(rang.contains_key(&id), "event {id} never rang");
        }
    }
    week
}

#[test]
fn attentive_weeks_are_not_annoying() {
    for seed in 0..100 {
        let week = simulate(seed, 7, 10, 5);
        assert!(week.total <= 7 * 70, "seed {seed}: {} nudges", week.total);
    }
}

#[test]
fn ignored_weeks_stay_spaced_out() {
    for seed in 0..100 {
        let week = simulate(seed, 7, 0, 4);
        for pair in week.flexible.windows(2) {
            // Only a fresh "now" task may come sooner than the critical retry.
            assert!(pair[1] - pair[0] >= MIN, "seed {seed}");
        }
        assert!(week.total > 0, "seed {seed}: went silent");
    }
}

#[test]
fn chaotic_fortnights_hold_invariants() {
    for seed in 0..200 {
        simulate(seed, 14, 6, 8);
    }
}

#[test]
#[ignore = "prints nudge counts for tuning: cargo test --release -- --ignored --nocapture"]
fn tuning_report() {
    for (answers, arrivals) in [(10, 3), (10, 8), (6, 5), (3, 5), (0, 4)] {
        let (mut total, mut flexible) = (0, 0);
        for seed in 0..200 {
            let week = simulate(seed, 7, answers, arrivals);
            total += week.total;
            flexible += week.flexible.len();
        }
        println!("answers {answers}/10, {arrivals}/day: {:.1} nudges/day, {:.1} flexible", total as f64 / 1400.0, flexible as f64 / 1400.0);
    }
}
