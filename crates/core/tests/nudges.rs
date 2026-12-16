mod common;
use common::*;
use remindeer_core::actions::{self, Deferral};
use remindeer_core::engine::{self, Env, Level, Nudge};
use remindeer_core::model::{Kind, Outcome, State, When};
use remindeer_core::parse::Timing;

fn show(s: &State, now: i64) -> Option<(Nudge, Level)> {
    engine::tick(s, now, &Env::default()).show
}

fn show_in(s: &State, now: i64, env: Env) -> Option<(Nudge, Level)> {
    engine::tick(s, now, &env).show
}

#[test]
fn capture_is_not_answered_with_a_nudge() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    add(&mut s, "tidy today", now);
    assert_eq!(show(&s, now), None);
    assert_eq!(show(&s, now + 46 * 60).unwrap().0, Nudge::Choices);
}

#[test]
fn now_is_immediate_even_after_hours() {
    let (mut s, now) = (State::default(), at(0, 23, 30));
    add(&mut s, "other soon", now - 600);
    add(&mut s, "take pill now", now);
    assert_eq!(show(&s, now).unwrap().0, Nudge::Choices);

    let mut alone = State::default();
    add(&mut alone, "take pill now", now);
    assert_eq!(show(&alone, now).unwrap().0, Nudge::Choices);
}

#[test]
fn gaps_follow_pressure() {
    let now = at(0, 10, 0);
    for (line, gap) in [("a by 2pm 1h", 15), ("a someday", 180), ("a soon", 90)] {
        let mut s = State::default();
        add(&mut s, line, now);
        assert_eq!(show(&s, now + (gap - 1) * 60), None, "{line}");
        assert!(show(&s, now + gap * 60).is_some(), "{line}");
    }
}

#[test]
fn flexible_nudges_respect_hours() {
    let (mut s, now) = (State::default(), at(0, 21, 0));
    add(&mut s, "tidy tomorrow", now);
    assert_eq!(show(&s, at(1, 3, 0)), None);
    assert!(show(&s, at(1, 9, 0)).is_some());
}

#[test]
fn ignoring_escalates_until_answered() {
    let (mut s, mut now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "report by 3pm 1h", now);
    now += 15 * 60;
    for level in [Level::Card, Level::Near, Level::Strip, Level::Strip] {
        assert_eq!(show(&s, now), Some((Nudge::Choices, level)));
        actions::ignored(&mut s, Nudge::Choices, now);
        assert_eq!(show(&s, now), None);
        now += 15 * 60;
    }
    actions::start(&mut s, id, None, now);
    assert_eq!(s.nudge.ignored, 0);
}

#[test]
fn someday_never_escalates() {
    let (mut s, mut now) = (State::default(), at(0, 9, 0));
    add(&mut s, "learn cello someday !", now);
    for _ in 0..4 {
        now += 180 * 60;
        if let Some((nudge, level)) = show(&s, now) {
            assert_eq!(level, Level::Card);
            actions::ignored(&mut s, nudge, now);
        }
    }
}

#[test]
fn must_do_starts_one_level_up() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    add(&mut s, "report by 2pm 1h !", now);
    assert_eq!(show(&s, now + 15 * 60).unwrap().1, Level::Near);
}

#[test]
fn breaks_pull_nudges_forward() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    add(&mut s, "tidy today", now);
    let env = Env { at_break: true, ..Env::default() };
    assert_eq!(show_in(&s, now + 14 * 60, env), None);
    assert!(show_in(&s, now + 16 * 60, env).is_some());
}

#[test]
fn held_while_away_presenting_or_dnd() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    add(&mut s, "standup at 11am !", now);
    for env in [
        Env { away: true, ..Env::default() },
        Env { locked: true, ..Env::default() },
        Env { presenting: true, ..Env::default() },
        Env { dnd: true, ..Env::default() },
    ] {
        let decision = engine::tick(&s, at(0, 11, 0), &env);
        assert!(decision.show.is_none() && decision.attention);
    }
}

#[test]
fn fullscreen_whispers_only_for_alarms_and_must_do() {
    let env = Env { fullscreen: true, ..Env::default() };
    let now = at(0, 10, 0);
    let mut plain = State::default();
    add(&mut plain, "report by 2pm 1h", now);
    assert_eq!(show_in(&plain, now + 20 * 60, env), None);

    let mut must = State::default();
    add(&mut must, "report by 2pm 1h !", now);
    assert_eq!(show_in(&must, now + 20 * 60, env).unwrap().1, Level::Whisper);

    let mut alarm = State::default();
    add(&mut alarm, "call at 11am", now);
    assert_eq!(show_in(&alarm, at(0, 11, 0), env).unwrap().1, Level::Whisper);
}

#[test]
fn alarms_warn_then_ring_then_repeat() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "call at 11am", now);
    assert_eq!(show(&s, at(0, 10, 49)), None);
    assert_eq!(show(&s, at(0, 10, 50)), Some((Nudge::Alarm(id), Level::Card)));
    actions::got_it(&mut s, id, at(0, 10, 51));
    assert_eq!(show(&s, at(0, 10, 59)), None);
    assert_eq!(show(&s, at(0, 11, 0)), Some((Nudge::Alarm(id), Level::Card)));
    actions::ignored(&mut s, Nudge::Alarm(id), at(0, 11, 2));
    assert_eq!(show(&s, at(0, 11, 4)), Some((Nudge::Alarm(id), Level::Near)));
}

#[test]
fn ignoring_the_heads_up_still_rings() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "call at 11am", now);
    actions::ignored(&mut s, Nudge::Alarm(id), at(0, 10, 52));
    assert_eq!(show(&s, at(0, 11, 0)), Some((Nudge::Alarm(id), Level::Card)));
}

#[test]
fn close_alarms_skip_the_heads_up() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "check oven in 5 min", now);
    assert_eq!(engine::tick(&s, now, &Env::default()).wake_in, Some(60));
    assert_eq!(engine::tick(&s, now + 280, &Env::default()).wake_in, Some(20));
    assert_eq!(show(&s, now + 300), Some((Nudge::Alarm(id), Level::Card)));
}

#[test]
fn doing_it_is_quiet_then_checks_in_but_alarms_still_ring() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let work = add(&mut s, "report by 3pm 2h", now);
    let call = add(&mut s, "call at 10:30", now);
    actions::start(&mut s, work, None, now);
    assert_eq!(show(&s, now + 10 * 60), None);
    assert_eq!(show(&s, now + 20 * 60).unwrap().0, Nudge::Alarm(call));
    actions::got_it(&mut s, call, now + 20 * 60);
    assert_eq!(show(&s, now + 25 * 60).unwrap().0, Nudge::CheckIn(work));
    actions::keep_going(&mut s, work, now + 25 * 60);
    assert_eq!(s.task(work).unwrap().worked, 25);
}

#[test]
fn switching_tasks_does_not_lose_an_event() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let call = add(&mut s, "call at 10:05", now);
    let other = add(&mut s, "tidy soon", now);
    actions::start(&mut s, call, None, now + 300);
    assert!(s.task(call).unwrap().alarm.is_none());
    actions::start(&mut s, other, None, now + 600);
    assert!(s.task(call).unwrap().alarm.is_some());
}

#[test]
fn friction_grows_with_deferral() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "tidy soon", now);
    assert!(matches!(actions::not_now(&mut s, id, now), Some(Deferral::Snoozed(_))));
    assert_eq!(actions::not_now(&mut s, id, now), Some(Deferral::PickWhen));
    // Backing out of the picker costs nothing.
    assert_eq!(actions::not_now(&mut s, id, now), Some(Deferral::PickWhen));
    actions::snooze(&mut s, id, now + 7200, now);
    assert_eq!(actions::not_now(&mut s, id, now), Some(Deferral::WhatsWrong));

    let must = add(&mut s, "taxes soon !", now);
    assert_eq!(actions::not_now(&mut s, must, now), Some(Deferral::PickWhen));
}

#[test]
fn snooze_never_passes_the_deadline_but_move_changes_it() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "report by 3pm", now);
    actions::snooze(&mut s, id, at(2, 9, 0), now);
    // With time left to do it, not at the deadline itself: 30 minutes of work and 10 of lead.
    assert_eq!(s.task(id).unwrap().hidden_until, Some(at(0, 14, 20)));
    actions::move_to(&mut s, id, Timing { kind: Kind::By, when: When::Exact(at(2, 15, 0)) }, now);
    assert_eq!(s.task(id).unwrap().when.due(), Some(at(2, 15, 0)));
    assert_eq!(s.task(id).unwrap().kind, Kind::By);
}

#[test]
fn moving_an_event_keeps_it_an_event() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "call at 3pm", now);
    actions::move_to(&mut s, id, Timing { kind: Kind::By, when: When::Date(at(1, 22, 0)) }, now);
    assert!(s.task(id).unwrap().is_event() && s.task(id).unwrap().alarm.is_some());
}

#[test]
fn overdue_asks_for_a_decision() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "report by 11am", now);
    assert_eq!(actions::not_now(&mut s, id, at(0, 12, 0)), Some(Deferral::WhatsWrong));
}

#[test]
fn finishing_is_a_good_moment_and_can_be_undone() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let a = add(&mut s, "a today", now);
    add(&mut s, "b today", now);
    let cheer = actions::complete(&mut s, a, Outcome::Done, now).unwrap();
    assert!(!cheer.all_clear);
    assert_eq!(show(&s, now + 14 * 60), None);
    assert!(show(&s, now + 15 * 60).is_some());
    actions::restore(&mut s, a, now);
    assert_eq!((s.tasks.len(), s.finished.len()), (2, 0));
}

#[test]
fn clock_going_backwards_does_not_silence_nudges() {
    let (mut s, now) = (State::default(), at(5, 12, 0));
    add(&mut s, "tidy today", now);
    s.nudge.last = Some(now + 86_400);
    // Everything stamped before the clock moved is in the future, the capture included.
    s.nudge.captured_at = Some(now + 86_400);
    assert!(show(&s, now).is_some());
}

#[test]
fn nothing_to_do_means_no_timer() {
    assert_eq!(engine::tick(&State::default(), at(0, 10, 0), &Env::default()).wake_in, None);
}

#[test]
fn working_on_an_event_does_not_cancel_it() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "dentist at 10:20", now);
    actions::start(&mut s, id, None, now);
    assert_eq!(show(&s, at(0, 10, 20)).map(|n| n.0), Some(Nudge::Alarm(id)));

    let mut far = State::default();
    let id = add(&mut far, "dentist fri at 3pm", now);
    actions::start(&mut far, id, None, now);
    actions::take_break(&mut far, id, at(0, 10, 25));
    assert_eq!(far.tasks[0].alarm, Some(at(4, 14, 50)));
}

#[test]
fn a_standing_alarm_does_not_starve_another() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let standing = add(&mut s, "a at 10:05", now);
    let other = add(&mut s, "b at 11:00", now);
    s.task_mut(standing).unwrap().ignored = 2;
    let env = Env { showing: Some(Nudge::Alarm(standing)), ..Env::default() };
    let rings = at(0, 11, 0);
    assert_eq!(show_in(&s, rings, env).map(|n| n.0), Some(Nudge::Alarm(other)));
    actions::ignored(&mut s, Nudge::Alarm(other), rings);
    let again = (1..24 * 60).any(|m| show_in(&s, rings + m * 60, env).map(|n| n.0) == Some(Nudge::Alarm(other)));
    assert!(again);
}

#[test]
fn stale_alarm_strips_do_not_swap_places() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let standing = add(&mut s, "a at 10:05", now);
    add(&mut s, "b at 10:06", now);
    for task in &mut s.tasks {
        task.ignored = 2;
    }
    let env = Env { showing: Some(Nudge::Alarm(standing)), ..Env::default() };
    assert_eq!(show_in(&s, at(0, 12, 0), env), None);
}

#[test]
fn capturing_never_triggers_a_nudge() {
    let now = at(0, 10, 0);
    let mut cleared = State::default();
    let a = add(&mut cleared, "a today", now);
    actions::complete(&mut cleared, a, Outcome::Done, now);
    add(&mut cleared, "b soon", now + 7200);
    assert_eq!(show(&cleared, now + 7200), None);

    let mut shorter_gap = State::default();
    add(&mut shorter_gap, "a soon", now);
    add(&mut shorter_gap, "report by 2pm 1h", now + 1200);
    assert_eq!(show(&shorter_gap, now + 1200), None);

    let mut hidden = State::default();
    let a = add(&mut hidden, "a soon", now);
    actions::snooze(&mut hidden, a, now + 86_400, now);
    add(&mut hidden, "b soon", now + 10_800);
    assert_eq!(show(&hidden, now + 10_800), None);
}

#[test]
fn a_break_does_not_repeat_what_was_just_answered() {
    let env = Env { at_break: true, ..Env::default() };
    let now = at(0, 10, 0);
    let mut closed = State::default();
    add(&mut closed, "a today", now);
    actions::ignored(&mut closed, Nudge::Choices, now + 3600);
    assert_eq!(show_in(&closed, now + 3605, env), None);

    let mut done = State::default();
    let a = add(&mut done, "a today", now);
    add(&mut done, "b today", now);
    actions::complete(&mut done, a, Outcome::Done, now);
    assert_eq!(show_in(&done, now + 5, env), None);
}

#[test]
fn retries_follow_the_gap_of_what_is_visible() {
    let now = at(0, 10, 0);
    let mut calm = State::default();
    add(&mut calm, "a soon", now);
    actions::ignored(&mut calm, Nudge::Choices, now + 7200);
    assert_eq!(show(&calm, now + 7200 + 15 * 60), None);

    let mut hidden_critical = State::default();
    let a = add(&mut hidden_critical, "a by 2pm 1h", now);
    add(&mut hidden_critical, "b soon", now);
    actions::snooze(&mut hidden_critical, a, now + 7200, now);
    actions::ignored(&mut hidden_critical, Nudge::Choices, now + 45 * 60);
    assert!(hidden_critical.nudge.retry_at >= Some(now + 3600));
}

#[test]
fn a_new_now_is_never_lost() {
    let (now, said) = (at(0, 10, 0), at(0, 10, 1));
    let setup = || {
        let mut s = State::default();
        let a = add(&mut s, "a soon", now);
        (s, a)
    };

    let (mut answered, a) = setup();
    add(&mut answered, "pill now", said);
    actions::complete(&mut answered, a, Outcome::Done, said + 60);
    assert!(show(&answered, said + 60).is_some(), "lost to another answer");

    let (mut timed_out, _) = setup();
    add(&mut timed_out, "pill now", said);
    actions::ignored(&mut timed_out, Nudge::Choices, said + 60);
    assert!(show(&timed_out, said + 60).is_some(), "lost to a card timing out");

    let (mut focused, a) = setup();
    actions::start(&mut focused, a, None, now);
    add(&mut focused, "pill now", said);
    assert!(show(&focused, said).is_some(), "lost during focus");

    let (mut moved, a) = setup();
    actions::move_to(&mut moved, a, Timing { kind: Kind::By, when: When::Now(said) }, said);
    assert!(show(&moved, said).is_some(), "lost when moved to now");
}

#[test]
fn check_ins_respect_hours() {
    let (mut s, now) = (State::default(), at(0, 21, 50));
    let id = add(&mut s, "a soon", now);
    actions::start(&mut s, id, None, now);
    assert_eq!(show(&s, at(0, 22, 15)), None);
}

#[test]
fn the_tray_marks_anything_being_ignored() {
    let now = at(0, 10, 0);
    let mut alarm = State::default();
    let id = add(&mut alarm, "call at 10:05", now);
    actions::ignored(&mut alarm, Nudge::Alarm(id), now + 360);
    assert!(engine::tick(&alarm, now + 420, &Env::default()).attention);

    let mut check_in = State::default();
    let id = add(&mut check_in, "a soon", now);
    actions::start(&mut check_in, id, None, now);
    actions::ignored(&mut check_in, Nudge::CheckIn(id), now + 26 * 60);
    assert!(engine::tick(&check_in, now + 27 * 60, &Env::default()).attention);
}

#[test]
fn a_must_do_raises_the_level_even_when_not_urgent() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    add(&mut s, "rent friday !", now);
    let first = (0..180).find_map(|m| show(&s, now + m * 60)).unwrap();
    assert_eq!(first.1, Level::Near);
}

#[test]
fn someday_check_ins_never_escalate() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "cello someday", now);
    actions::start(&mut s, id, None, now);
    let mut t = now + 25 * 60;
    for _ in 0..2 {
        actions::ignored(&mut s, Nudge::CheckIn(id), t);
        t = s.nudge.focus.unwrap().until;
    }
    assert_eq!(show(&s, t).unwrap().1, Level::Card);
}

#[test]
fn someday_is_never_what_a_strip_shows() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let someday = add(&mut s, "cello someday trivial keen", now);
    add(&mut s, "essay soon brutal dread", now);
    s.nudge.ignored = 2;
    assert_eq!(show(&s, now + 7200).unwrap().1, Level::Strip);
    assert_ne!(remindeer_core::pick::pick(&s, now + 7200, Default::default())[0].id, someday);
}

#[test]
fn a_check_in_survives_the_clock_going_back() {
    let (mut s, now) = (State::default(), at(0, 10, 0));
    let id = add(&mut s, "a soon", now);
    actions::start(&mut s, id, None, now + 7 * 86_400);
    assert_eq!(show(&s, now).map(|n| n.0), Some(Nudge::CheckIn(id)));
}
