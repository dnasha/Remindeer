//! Every way the state can change in response to the user.

use crate::engine::{self, Nudge, LEAD};
use crate::model::{Finished, Focus, Kind, Outcome, State, Task, When};
use crate::parse::Timing;
use crate::{pick, stats};
use crate::time::{self, Hours, Stamp, DAY, HOUR, MIN};

pub const MAX_SESSION: u32 = 25;
const AFTER_DONE: i64 = 15 * MIN;
const BREAK_AFTER_WORK: i64 = 45 * MIN;

#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub title: String,
    pub timing: Timing,
    pub minutes: Option<u32>,
    pub difficulty: u8,
    pub motivation: u8,
    pub must: bool,
    pub why: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            title: String::new(),
            timing: Timing { kind: Kind::By, when: When::Soon },
            minutes: None,
            difficulty: 3,
            motivation: 3,
            must: false,
            why: String::new(),
        }
    }
}

impl Draft {
    pub fn of(task: &Task) -> Self {
        Self {
            title: task.title.clone(),
            timing: Timing { kind: task.kind, when: task.when },
            minutes: task.minutes,
            difficulty: task.difficulty,
            motivation: task.motivation,
            must: task.must,
            why: task.why.clone(),
        }
    }
}

/// What "Not now" costs this time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deferral {
    Snoozed(Stamp),
    PickWhen,
    WhatsWrong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cheer {
    pub dreaded: bool,
    pub all_clear: bool,
    /// A new rank was reached.
    pub promoted: Option<&'static str>,
    /// Set for the first task finished in a day: how long the streak now is.
    pub streak: Option<u32>,
}

fn first_alarm(kind: Kind, when: When, now: Stamp) -> Option<Stamp> {
    let due = when.due().filter(|_| kind == Kind::At)?;
    // Too close for a heads-up to be useful: just ring on time.
    Some(if due - now > LEAD + 5 * MIN { due - LEAD } else { due })
}

fn set_timing(task: &mut Task, timing: Timing, now: Stamp) {
    task.when = timing.when;
    task.kind = if timing.when.due().is_some() { timing.kind } else { Kind::By };
    task.alarm = first_alarm(task.kind, task.when, now);
    task.hidden_until = None;
    task.ignored = 0;
    task.now_pending = task.is_now();
}

/// The user responded without acting on a particular task.
pub fn acknowledge(state: &mut State, now: Stamp) {
    answered(state, now);
}

fn answered(state: &mut State, now: Stamp) {
    state.nudge.last = Some(now);
    state.nudge.retry_at = None;
    state.nudge.ignored = 0;
}

pub fn add(state: &mut State, draft: Draft, now: Stamp) -> u64 {
    let id = state.next_id;
    state.next_id += 1;
    let mut task = Task {
        id,
        title: draft.title,
        kind: draft.timing.kind,
        when: draft.timing.when,
        difficulty: draft.difficulty.clamp(1, 5),
        motivation: draft.motivation.clamp(1, 5),
        minutes: draft.minutes,
        must: draft.must,
        why: draft.why,
        first_step: String::new(),
        created: now,
        worked: 0,
        last_shown: None,
        hidden_until: None,
        alarm: None,
        deferrals: 0,
        ignored: 0,
        now_pending: false,
    };
    set_timing(&mut task, draft.timing, now);
    // Writing something down should not immediately be answered with a nudge about it.
    state.nudge.captured_at = Some(now);
    if state.tasks.iter().all(|t| t.is_event() || t.is_hidden(now)) {
        answered(state, now);
    }
    state.tasks.push(task);
    id
}

/// Applies only what was changed from `original`, so it can't undo what happened while it was open.
pub fn edit(state: &mut State, id: u64, original: &Draft, draft: Draft, now: Stamp) {
    let Some(task) = state.task_mut(id) else { return };
    if original.timing != draft.timing {
        set_timing(task, draft.timing, now);
    }
    if original.minutes != draft.minutes {
        task.minutes = draft.minutes;
        task.worked = 0;
    }
    if original.title != draft.title {
        task.title = draft.title;
    }
    if original.difficulty != draft.difficulty {
        task.difficulty = draft.difficulty.clamp(1, 5);
    }
    if original.motivation != draft.motivation {
        task.motivation = draft.motivation.clamp(1, 5);
    }
    if original.must != draft.must {
        task.must = draft.must;
    }
    if original.why != draft.why {
        task.why = draft.why;
    }
}

/// "Doing it": quiet for a session, then a check-in.
pub fn start(state: &mut State, id: u64, minutes: Option<u32>, now: Stamp) {
    if state.task(id).is_none() {
        return;
    }
    if let Some(previous) = state.nudge.focus {
        log_session(state, previous.id, now);
        // Switching tasks must not leave the previous event without a way back.
        if previous.id != id {
            bring_back(state, previous.id, now);
        }
    }
    let Some(task) = state.task_mut(id) else { return };
    let minutes = minutes.unwrap_or_else(|| task.remaining()).clamp(1, MAX_SESSION);
    task.alarm = match task.when.due().filter(|_| task.kind == Kind::At) {
        // Getting ready for an event doesn't cancel it; only a heads-up that already showed is spent.
        Some(due) if now < due => task.alarm.filter(|alarm| *alarm > now).or(Some(due)),
        _ => None,
    };
    task.hidden_until = None;
    task.now_pending = false;
    task.ignored = 0;
    task.deferrals = 0;
    // "Now" has been honored once work starts.
    if task.is_now() {
        task.when = When::Soon;
    }
    answered(state, now);
    state.nudge.quiet_until = None;
    let until = now + i64::from(minutes) * MIN;
    state.nudge.focus = Some(Focus { id, started: now, until, minutes, ignored: 0 });
}

/// An event that work had started on asks again later. One still ahead rings as planned.
fn bring_back(state: &mut State, id: u64, now: Stamp) {
    if let Some(task) = state.task_mut(id).filter(|t| t.is_event() && t.when.due().is_some_and(|due| due <= now)) {
        task.alarm = Some(now + BREAK_AFTER_WORK);
    }
}

/// Ends the session, if it was on this task, and counts the time spent.
fn log_session(state: &mut State, id: u64, now: Stamp) {
    let Some(focus) = state.nudge.focus.take_if(|f| f.id == id) else { return };
    let day = state.settings.hours.logical_day(now);
    let Some(task) = state.task_mut(id) else { return };
    let spent = ((now - focus.started) / MIN).clamp(0, i64::from(focus.minutes)) as u32;
    task.worked = task.worked.saturating_add(spent);
    stats::worked(&mut state.history, day, spent);
}

pub fn keep_going(state: &mut State, id: u64, now: Stamp) {
    start(state, id, None, now);
}

pub fn take_break(state: &mut State, id: u64, now: Stamp) {
    log_session(state, id, now);
    bring_back(state, id, now);
    answered(state, now);
    state.nudge.quiet_until = Some(now + BREAK_AFTER_WORK);
}

/// The user acknowledged the heads-up; still ring on time.
pub fn got_it(state: &mut State, id: u64, now: Stamp) {
    if let Some(task) = state.task_mut(id) {
        task.alarm = task.when.due().map(|due| due.max(now));
        task.ignored = 0;
    }
}

pub fn complete(state: &mut State, id: u64, outcome: Outcome, now: Stamp) -> Option<Cheer> {
    let index = state.tasks.iter().position(|t| t.id == id)?;
    log_session(state, id, now);
    let task = state.tasks.remove(index);
    let mut cheer = Cheer {
        dreaded: task.is_hard_or_dreaded(),
        all_clear: state.tasks.is_empty(),
        promoted: None,
        streak: None,
    };
    let credit = (outcome == Outcome::Done).then(|| {
        let day = state.settings.hours.logical_day(now);
        let before = stats::rank(stats::totals(state, now).points).name;
        let credit = stats::credit(&mut state.history, &task, day);
        let after = stats::totals(state, now);
        let rank = stats::rank(after.points).name;
        cheer.promoted = (rank != before).then_some(rank);
        cheer.streak = (stats::record(&state.history, day).done == 1).then_some(after.streak);
        credit
    });
    state.finished.push(Finished { task, at: now, outcome, credit });
    state.trim_finished();

    answered(state, now);
    if outcome == Outcome::Done {
        // Finishing is a good moment, but leave room to breathe.
        state.nudge.retry_at = Some(now + AFTER_DONE);
    }
    Some(cheer)
}

pub fn restore(state: &mut State, id: u64, now: Stamp) {
    let Some(index) = state.finished.iter().rposition(|f| f.task.id == id) else { return };
    let Finished { mut task, credit, .. } = state.finished.remove(index);
    if let Some(credit) = credit {
        stats::take_back(&mut state.history, credit);
    }
    task.alarm = first_alarm(task.kind, task.when, now);
    task.hidden_until = None;
    task.ignored = 0;
    state.tasks.push(task);
}

pub fn not_now(state: &mut State, id: u64, now: Stamp) -> Option<Deferral> {
    let load = pick::assess(state, now);
    let task = state.task(id)?;
    let event = task.is_event();
    let step = task.deferrals + u8::from(task.must);
    let undecided = !event && load.needs_decision.contains(&id);
    let urgent = load.is_urgent(task);

    let deferral = if undecided || step >= 2 {
        Deferral::WhatsWrong
    } else if step == 1 {
        Deferral::PickWhen
    } else {
        Deferral::Snoozed(now + if event { 5 * MIN } else if urgent { 15 * MIN } else { HOUR })
    };
    match deferral {
        Deferral::Snoozed(until) => snooze(state, id, until, now),
        // Counted when a time is actually picked, so backing out costs nothing.
        Deferral::PickWhen | Deferral::WhatsWrong => {}
    }
    Some(deferral)
}

pub fn snooze(state: &mut State, id: u64, until: Stamp, now: Stamp) {
    let hours = state.settings.hours;
    let Some(task) = state.task_mut(id) else { return };
    task.deferrals = task.deferrals.saturating_add(1).min(9);
    task.ignored = 0;
    task.now_pending = false;
    log_session(state, id, now);
    // Looked up again: the session just logged changes how much is left.
    let Some(task) = state.task_mut(id) else { return };
    if task.is_event() {
        task.alarm = Some(until);
    } else {
        task.hidden_until = Some(wake_in_time(task, until, hours, now));
    }
    answered(state, now);
}

/// The latest moment within hours that still leaves time to do it.
fn last_chance(task: &Task, hours: Hours) -> Option<Stamp> {
    task.when.due().map(|due| hours.active_by(due - task.remaining_secs() - LEAD, LEAD))
}

/// Never sleeps through a deadline that could still be met.
fn wake_in_time(task: &Task, until: Stamp, hours: Hours, now: Stamp) -> Stamp {
    match (task.when.due(), last_chance(task, hours)) {
        (Some(due), Some(chance)) if due > now => {
            until.min(if chance > now { chance } else { now + (5 * MIN).min((due - now) / 2) })
        }
        _ => until,
    }
}

/// When "until ..." means: "friday" is Friday morning, not its last minute.
pub fn wake_time(when: When, hours: Hours, now: Stamp) -> Option<Stamp> {
    let later_today = |end: Stamp| {
        let evening = end - 3 * HOUR;
        if evening > now { evening } else { now + 30 * MIN }
    };
    Some(match when {
        When::Exact(t) => t,
        When::Today(end) => later_today(end),
        When::Date(end) | When::Tomorrow(end) => {
            let morning = hours.start_of(hours.logical_day(end - 1));
            if morning > now { morning } else { later_today(end) }
        }
        When::Week(end) => {
            let monday = hours.start_of(hours.logical_day(end - 1) - 6);
            let tomorrow = hours.start_of(hours.logical_day(now) + 1);
            if monday > now {
                monday
            } else if tomorrow < end {
                tomorrow
            } else {
                later_today(end)
            }
        }
        When::Now(_) | When::Soon | When::Someday => return None,
    })
}

/// The same time of day, on another day.
fn same_clock(old: Stamp, day: i64, hours: Hours) -> Stamp {
    day * DAY + old - hours.logical_day(old) * DAY
}

/// A deliberate reschedule. Deadlines and events move; undated tasks just wait until then.
pub fn move_to(state: &mut State, id: u64, timing: Timing, now: Stamp) {
    let hours = state.settings.hours;
    let Some(task) = state.task_mut(id) else { return };
    match (task.when.due(), timing.when.due()) {
        (Some(old), Some(_)) if task.is_event() => {
            let when = match timing.when {
                When::Exact(_) => timing.when,
                When::Date(end) | When::Tomorrow(end) | When::Today(end)
                    if same_clock(old, hours.logical_day(end - 1), hours) > now =>
                {
                    When::Exact(same_clock(old, hours.logical_day(end - 1), hours))
                }
                other => wake_time(other, hours, now).map_or(other, When::Exact),
            };
            set_timing(task, Timing { kind: Kind::At, when }, now);
        }
        // Naming a time doesn't turn a deadline into an event.
        (Some(_), Some(_)) => set_timing(task, Timing { kind: task.kind, when: timing.when }, now),
        (None, Some(_)) => {
            task.hidden_until = wake_time(timing.when, hours, now);
            task.now_pending = false;
            if task.is_now() {
                task.when = When::Soon;
            }
        }
        (_, None) => set_timing(task, timing, now),
    }
    task.deferrals = task.deferrals.saturating_add(1).min(9);
    log_session(state, id, now);
    answered(state, now);
}

/// Too big: name a small first step and start on it.
pub fn shrink(state: &mut State, id: u64, step: &str, now: Stamp) {
    if let Some(task) = state.task_mut(id) {
        task.first_step = step.trim().to_owned();
    }
    start(state, id, Some(10), now);
}

/// The nudge timed out or was closed. That is not an answer.
pub fn ignored(state: &mut State, nudge: Nudge, now: Stamp) {
    let retry = |count: u8| [2, 5, 10, 30, 60][usize::from(count.min(4))] * MIN;
    match nudge {
        Nudge::Alarm(id) => {
            let Some(task) = state.task_mut(id) else { return };
            match task.when.due() {
                Some(due) if now < due => task.alarm = Some(due),
                _ => {
                    task.alarm = Some(now + retry(task.ignored));
                    task.ignored = task.ignored.saturating_add(1).min(9);
                }
            }
        }
        Nudge::CheckIn(_) => {
            if let Some(focus) = &mut state.nudge.focus {
                focus.until = now + retry(focus.ignored) + MIN;
                focus.ignored = focus.ignored.saturating_add(1).min(9);
            }
        }
        Nudge::Choices => {
            state.nudge.last = Some(now);
            let mut open = state.tasks.iter().filter(|t| !t.is_event() && !t.is_hidden(now)).peekable();
            if open.peek().is_none() || open.all(|t| t.when == When::Someday) {
                state.nudge.retry_at = None;
                return;
            }
            state.nudge.retry_at = Some(now + engine::retry_gap(state, now));
            state.nudge.ignored = state.nudge.ignored.saturating_add(1).min(9);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Snooze,
    Move,
    Blocked,
}

/// The one-click times offered for a task.
pub fn time_options(state: &State, id: u64, purpose: Pick, now: Stamp) -> Vec<(&'static str, Stamp)> {
    let Some(task) = state.task(id) else { return Vec::new() };
    let hours = state.settings.hours;
    let today = hours.logical_day(now);
    let moves_deadline = purpose == Pick::Move && task.when.due().is_some() && !task.is_event();
    // A moved deadline means "by the end of"; anything else means "show me at the start of".
    let moved_event = task.when.due().filter(|_| purpose == Pick::Move && task.is_event());
    let day_time = |day| match moved_event {
        Some(old) => same_clock(old, day, hours),
        None if moves_deadline => hours.end_of(day),
        None => hours.start_of(day),
    };
    let evening = (hours.end_of(today) - 3 * HOUR).max(today * DAY + 17 * HOUR);

    let mut options = match purpose {
        Pick::Blocked => vec![
            ("Tomorrow", day_time(today + 1)),
            ("In 3 days", day_time(today + 3)),
            ("Next week", day_time(today + 7 - time::weekday(today))),
        ],
        _ if task.is_event() => vec![
            ("5 minutes", now + 5 * MIN),
            ("15 minutes", now + 15 * MIN),
            ("1 hour", now + HOUR),
            ("This evening", evening),
            ("Tomorrow", day_time(today + 1)),
        ],
        _ => vec![
            ("30 minutes", now + 30 * MIN),
            ("2 hours", now + 2 * HOUR),
            ("This evening", evening),
            ("Tomorrow", day_time(today + 1)),
            ("Next week", day_time(today + 7 - time::weekday(today))),
        ],
    };
    options.retain(|(label, t)| *t > now && (*label != "This evening" || *t < hours.end_of(today)));

    if purpose == Pick::Snooze && !task.is_event()
        && task.when.due().is_some_and(|due| due > now) {
            // Only offer times that will be honored.
            options.retain(|(_, t)| wake_in_time(task, *t, hours, now) == *t);
            if options.is_empty() {
                options.push(("A little later", wake_in_time(task, now + 10 * MIN, hours, now)));
            }
        }
    options
}
