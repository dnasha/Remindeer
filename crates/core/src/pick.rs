//! Chooses the (up to) three tasks to put in front of the user.

use crate::model::{State, Task, When};
use crate::time::{self, Locale, Stamp, DAY, HOUR, MIN};
use std::cmp::Ordering;

pub const SLOTS: usize = 3;
/// Assume half of active hours are really workable.
const WORKABLE: f64 = 0.5;
/// Spare working time below which everything earlier becomes critical.
const CRITICAL_BUFFER: i64 = 4 * HOUR;
/// Past this share of active time, the plan will not realistically fit.
const OVERLOADED: f64 = 0.75;
/// Closer deadlines than this can use time outside active hours.
const ALL_HANDS: i64 = 4 * HOUR;
/// One screen in this many gives the second critical slot back to other work.
const BREATHER_EVERY: u32 = 4;
const SMALLEST_STEP: i64 = 5 * MIN;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Pressing,
    Quick,
    Chip,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: u64,
    pub role: Role,
    /// Minutes, when only a step of the task is being offered.
    pub step: Option<u32>,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct Load {
    /// Earliest deadline first.
    pub critical: Vec<u64>,
    /// Overdue, or cannot fit before its deadline: the user has to move, shrink or drop it.
    pub needs_decision: Vec<u64>,
    pub overloaded: bool,
}

impl Load {
    pub fn is_urgent(&self, task: &Task) -> bool {
        task.is_now() || self.critical.contains(&task.id)
    }
}

pub fn assess(state: &State, now: Stamp) -> Load {
    let hours = state.settings.hours;
    let mut load = Load::default();
    let mut queue: Vec<(Stamp, &Task)> = Vec::new();

    for task in state.tasks.iter().filter(|t| !t.is_event()) {
        let Some(due) = task.when.due() else { continue };
        let active = hours.between(now, due);
        let capacity = if due - now <= ALL_HANDS || active == 0 { due - now } else { active };
        if due <= now || task.remaining_secs() > capacity {
            load.needs_decision.push(task.id);
        } else {
            queue.push((due, task));
        }
    }
    queue.sort_by_key(|(due, task)| (*due, !task.must, task.id));

    let mut work = 0;
    let mut critical_through = 0;
    for (i, (due, task)) in queue.iter().enumerate() {
        work += task.remaining_secs();
        let booked: i64 = state
            .tasks
            .iter()
            .filter(|e| e.is_event() && e.minutes.is_some())
            .filter(|e| e.when.due().is_some_and(|t| t > now && t < *due))
            .map(Task::remaining_secs)
            .sum();
        let active = hours.between(now, *due) - booked;
        if (active as f64 * WORKABLE) as i64 - work < CRITICAL_BUFFER {
            critical_through = i + 1;
        }
        // A single tight task is merely critical; overload is about the pile.
        if i > 0 && work as f64 > active as f64 * OVERLOADED {
            load.overloaded = true;
        }
    }
    load.critical = queue[..critical_through].iter().map(|(_, t)| t.id).collect();
    load
}

pub fn pressure(task: &Task, now: Stamp, state: &State) -> f32 {
    let age_days = (now - task.created).max(0) as f32 / DAY as f32;
    let base = match task.when {
        When::Now(_) => 1.0,
        When::Soon => (0.15 + age_days / 20.0).min(0.6),
        When::Someday => (0.05 + age_days / 50.0).min(0.35),
        _ => {
            let due = task.when.due().unwrap_or(now);
            if due <= now {
                0.7
            } else {
                let workable = state.settings.hours.between(now, due) as f32 * WORKABLE as f32;
                let spare = (workable - task.remaining_secs() as f32).max(0.0) / HOUR as f32;
                1.0 / (1.0 + spare / 7.0)
            }
        }
    };
    base + if task.must { 0.25 } else { 0.0 }
}

/// Time until the next event, if there is one ahead.
fn free_time(state: &State, now: Stamp) -> Option<i64> {
    state
        .tasks
        .iter()
        .filter(|t| t.is_event())
        .filter_map(|t| t.when.due())
        .filter(|t| *t > now)
        .min()
        .map(|t| t - now)
}

/// Pure: call [`mark_shown`] once the choices are actually on screen.
pub fn pick(state: &State, now: Stamp, locale: Locale) -> Vec<Choice> {
    let load = assess(state, now);
    let free = free_time(state, now);
    let pool: Vec<&Task> = state
        .tasks
        .iter()
        .filter(|t| !t.is_event() && !t.is_hidden(now))
        // With under five minutes until an event, only something urgent is worth offering.
        .filter(|t| free.is_none_or(|f| f >= SMALLEST_STEP || load.is_urgent(t)))
        .collect();

    let unseen_days = |t: &Task| (now - t.last_shown.unwrap_or(t.created)).max(0) as f32 / DAY as f32;
    let pressing = |t: &Task| pressure(t, now, state);
    let general = |t: &Task| {
        // Undated tasks gain pressure as they age, so dated ones get a little for waiting too.
        let age_days = (now - t.created).max(0) as f32 / DAY as f32;
        let waited = if t.when.due().is_some() { (age_days / 40.0).min(0.15) } else { 0.0 };
        pressing(t) + waited + (unseen_days(t) * 0.15).min(0.5)
    };
    let quick_score = |t: &Task| t.ease() + pressing(t) + (unseen_days(t) / 4.0).min(0.5);
    let chip_score = |t: &Task| pressing(t) + unseen_days(t) / 2.0;
    let owed = |t: &Task| t.now_pending || t.just_woke(now);

    let mut urgent: Vec<&Task> = pool.iter().copied().filter(|t| load.is_urgent(t)).collect();
    urgent.sort_by_key(|t| (!t.now_pending, !t.is_now(), t.when.due().unwrap_or(0), !t.must, t.id));
    let breather = !urgent.is_empty() && state.nudge.screens % BREATHER_EVERY == BREATHER_EVERY - 1;
    // A breather's other slots are for whatever the critical work would otherwise crowd out.
    let room_for = |t: &Task| !breather || !load.is_urgent(t);

    let mut slots: Vec<(&Task, Role)> = Vec::new();
    if let Some(first) = urgent.first() {
        slots.push((*first, Role::Pressing));
        if breather {
            if let Some(stuck) = best(&pool, &slots, |t| load.needs_decision.contains(&t.id), general) {
                slots.push((stuck, Role::Other));
            }
        } else if let Some(next) = urgent.get(1) {
            // A pile of "now" mustn't hide a deadline.
            let deadline = urgent.iter().find(|t| !t.is_now()).filter(|_| first.is_now());
            slots.push((*deadline.unwrap_or(next), Role::Pressing));
        }
    }
    while slots.len() < SLOTS {
        let Some(task) = best(&pool, &slots, owed, general) else { break };
        let role = if load.is_urgent(task) { Role::Pressing } else { Role::Other };
        slots.push((task, role));
    }
    if slots.is_empty() && let Some(top) = best(&pool, &slots, |_| true, general) {
        slots.push((top, Role::Pressing));
    }
    if slots.len() < SLOTS && let Some(quick) = best(&pool, &slots, |t| t.is_quick() && room_for(t), quick_score) {
        // On a breather the last slot is kept for the hard one.
        if !breather || slots.len() == 1 {
            slots.push((quick, Role::Quick));
        }
    }
    if slots.len() < SLOTS
        && let Some(chip) = best(&pool, &slots, |t| t.is_hard_or_dreaded() && room_for(t), chip_score) {
            slots.push((chip, Role::Chip));
        }
    while slots.len() < SLOTS {
        let next = best(&pool, &slots, room_for, general).or_else(|| best(&pool, &slots, |_| true, general));
        let Some(other) = next else { break };
        slots.push((other, Role::Other));
    }

    if urgent.is_empty() {
        slots.sort_by(|a, b| b.0.ease().total_cmp(&a.0.ease()));
        if state.nudge.ignored > 0 {
            // The first one is what a strip shows, and "someday" doesn't belong on a strip.
            slots.sort_by_key(|(task, _)| task.when == When::Someday);
        }
    }

    slots
        .into_iter()
        .map(|(task, role)| {
            let step = step_for(task, role, free);
            Choice { id: task.id, role, step, reason: reason(task, role, step, state, now, &load, locale) }
        })
        .collect()
}

fn best<'a>(
    pool: &[&'a Task],
    taken: &[(&Task, Role)],
    fits: impl Fn(&Task) -> bool,
    score: impl Fn(&Task) -> f32,
) -> Option<&'a Task> {
    pool.iter()
        .copied()
        .filter(|t| fits(t) && taken.iter().all(|(used, _)| used.id != t.id))
        .max_by(|a, b| match score(a).total_cmp(&score(b)) {
            Ordering::Equal => b.id.cmp(&a.id),
            other => other,
        })
}

fn step_for(task: &Task, role: Role, free: Option<i64>) -> Option<u32> {
    let whole = task.remaining();
    let mut minutes = whole;
    if role == Role::Chip {
        minutes = minutes.min(if task.motivation <= 2 { 10 } else { 25 });
    }
    if let Some(free) = free {
        minutes = minutes.min(u32::try_from(free / MIN).unwrap_or(u32::MAX).max(1));
    }
    (minutes < whole).then_some(minutes)
}

fn reason(task: &Task, role: Role, step: Option<u32>, state: &State, now: Stamp, load: &Load, locale: Locale) -> String {
    let mut parts = Vec::new();
    match (task.when, task.when.due()) {
        (When::Now(_), _) => parts.push("you said now".to_owned()),
        (_, Some(due)) if due <= now => parts.push("overdue: move, shrink or drop?".to_owned()),
        (_, Some(due)) if load.needs_decision.contains(&task.id) => {
            parts.push(format!("won't fit by {}", locale.clock(due)));
        }
        (_, Some(due)) if due - now < DAY => parts.push(format!("due in {}", time::span(due - now))),
        (_, Some(due)) => {
            // A day that ends at midnight is still that day.
            let hours = state.settings.hours;
            parts.push(format!("due {}", locale.day(hours.logical_day(due - 1), hours.logical_day(now))));
        }
        (_, None) => {
            let days = (now - task.created) / DAY;
            if days >= 1 {
                parts.push(format!("waiting {days} day{}", if days == 1 { "" } else { "s" }));
            } else if task.must {
                parts.push("must do".to_owned());
            }
        }
    }
    match step {
        Some(minutes) => parts.push(format!("{minutes} min step")),
        None if role == Role::Quick => parts.push(format!("{} min win", task.remaining())),
        None => parts.push(format!("about {}", time::span(task.remaining_secs()))),
    }
    parts.join(", ")
}

/// When overloaded: the optional task that would free the most time.
pub fn best_to_cut(state: &State, now: Stamp) -> Option<u64> {
    state
        .tasks
        .iter()
        .filter(|t| !t.must && !t.is_event() && t.when.due().is_some_and(|due| due > now))
        .max_by_key(|t| (t.remaining(), t.when.due()))
        .map(|t| t.id)
}

pub fn mark_shown(state: &mut State, choices: &[Choice], now: Stamp) {
    state.nudge.screens = state.nudge.screens.wrapping_add(1);
    for choice in choices {
        if let Some(task) = state.task_mut(choice.id) {
            task.last_shown = Some(now);
            task.now_pending = false;
            if task.just_woke(now) {
                task.hidden_until = None;
            }
        }
    }
}
