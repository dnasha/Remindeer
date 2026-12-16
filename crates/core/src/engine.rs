//! Decides whether to nudge right now, about what, and how visibly.

use crate::model::{State, Task, When};
use crate::pick::{self, Load};
use crate::time::{Stamp, HOUR, MIN};

pub const LEAD: i64 = 10 * MIN;
const GAP: i64 = 45 * MIN;
const GAP_CALM: i64 = 90 * MIN;
const GAP_SOMEDAY: i64 = 180 * MIN;
const GAP_CRITICAL: i64 = 15 * MIN;
/// A natural break may pull a nudge forward, but not closer than this to the last one.
const BREAK_MIN_GAP: i64 = 15 * MIN;
const CALM_BELOW: f32 = 0.4;
/// Writing something down isn't answered with a nudge.
const CAPTURE_GRACE: i64 = 5 * MIN;
/// Several snoozes ending together still come one card at a time.
const WOKE_MIN_GAP: i64 = 5 * MIN;
/// How long a "now" task may override active hours.
const NOW_GRACE: i64 = HOUR;
/// The timer never sleeps longer than this, to notice breaks, sleep and clock changes.
const LONGEST_SLEEP: i64 = MIN;
const HELD_RECHECK: i64 = 15;

#[derive(Debug, Clone, Copy, Default)]
pub struct Env {
    pub away: bool,
    pub locked: bool,
    pub fullscreen: bool,
    pub presenting: bool,
    pub dnd: bool,
    /// Just unlocked, came back, or left fullscreen.
    pub at_break: bool,
    /// The nudge that is already on screen.
    pub showing: Option<Nudge>,
}

impl Env {
    /// Nothing at all may be shown, though the tray icon can still change.
    pub fn silenced(&self) -> bool {
        self.away || self.locked || self.presenting || self.dnd
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nudge {
    Alarm(u64),
    CheckIn(u64),
    Choices,
}

impl Nudge {
    pub fn outranks(self, other: Nudge) -> bool {
        matches!(self, Self::Alarm(_)) && !matches!(other, Self::Alarm(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Tiny, and never shows the task's title.
    Whisper,
    /// Corner card.
    Card,
    /// Card by the active window.
    Near,
    /// Slim edge strip that stays until answered.
    Strip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub show: Option<(Nudge, Level)>,
    pub attention: bool,
    /// Seconds until the next look; `None` sleeps until something changes.
    pub wake_in: Option<i64>,
}

pub fn tick(state: &State, now: Stamp, env: &Env) -> Decision {
    if state.tasks.is_empty() {
        return Decision { show: None, attention: false, wake_in: None };
    }
    let load = pick::assess(state, now);
    let pending = pending(state, now, env, &load);

    let show = pending.and_then(|(nudge, level, may_whisper)| {
        if env.silenced() {
            None
        } else if env.fullscreen {
            may_whisper.then_some((nudge, Level::Whisper))
        } else {
            Some((nudge, level))
        }
    });

    let event_soon = state
        .tasks
        .iter()
        .filter(|t| t.is_event())
        .filter_map(|t| t.when.due())
        .any(|t| t > now && t - now <= LEAD);
    let being_ignored = state.nudge.ignored > 0
        || state.nudge.focus.is_some_and(|f| f.ignored > 0)
        || state.tasks.iter().any(|t| t.ignored > 0);
    let attention =
        pending.is_some() || env.showing.is_some() || event_soon || !load.critical.is_empty() || being_ignored;

    let wake_in = if pending.is_some() {
        HELD_RECHECK
    } else {
        state
            .tasks
            .iter()
            .filter_map(|t| t.alarm)
            .chain(state.tasks.iter().filter_map(|t| t.hidden_until))
            .chain(state.nudge.focus.map(|f| f.until))
            .filter(|t| *t > now)
            .map(|t| t - now)
            .fold(LONGEST_SLEEP, i64::min)
    };
    Decision { show, attention, wake_in: Some(wake_in) }
}

/// In priority: a fresh alarm, a new "now", an ignored alarm, a check-in, then everything flexible.
fn pending(state: &State, now: Stamp, env: &Env, load: &Load) -> Option<(Nudge, Level, bool)> {
    let hours = state.settings.hours;
    let open = visible(state, now);
    let must = open.iter().any(|t| t.must);
    let choices = || {
        // Under five minutes to an event there may be nothing worth offering.
        if pick::pick(state, now, Default::default()).is_empty() {
            return None;
        }
        let only_someday = open.iter().all(|t| t.when == When::Someday);
        let level = if only_someday { Level::Card } else { escalation(state.nudge.ignored, must) };
        Some((Nudge::Choices, level, must))
    };

    let alarm = state
        .tasks
        .iter()
        .filter(|t| t.is_event() && t.alarm.is_some_and(|a| a <= now))
        // One that's already up mustn't hide the next. But it only gives way to one that hasn't had
        // a strip of its own, or a pile of stale alarms would keep swapping places.
        .filter(|t| match env.showing {
            Some(Nudge::Alarm(up)) => t.id != up && escalation(t.ignored, t.must) < Level::Strip,
            _ => true,
        })
        // Fresh alarms first, or a pile of ignored ones would keep a new one from ever ringing.
        .min_by_key(|t| (t.ignored > 0, t.alarm, !t.must, t.id));
    let ring = |task: &Task| {
        // The heads-up before an event never escalates.
        let level = if task.when.due().is_some_and(|due| now < due) {
            Level::Card
        } else {
            escalation(task.ignored, task.must)
        };
        Some((Nudge::Alarm(task.id), level, true))
    };
    if let Some(task) = alarm.filter(|t| t.ignored == 0) {
        return ring(task);
    }

    let said_now = open.iter().any(|t| match t.when {
        When::Now(at) => t.now_pending && (now - at < NOW_GRACE || hours.contains(now)),
        _ => false,
    });
    if said_now && let Some(nudge) = choices() {
        return Some(nudge);
    }
    if let Some(task) = alarm {
        return ring(task);
    }

    if let Some(focus) = state.nudge.focus
        && let Some(task) = state.task(focus.id) {
            let due = focus.is_due(now) && (task.is_event() || hours.contains(now));
            let level = if task.when == When::Someday { Level::Card } else { escalation(focus.ignored, task.must) };
            return due.then_some((Nudge::CheckIn(task.id), level, task.must));
        }

    if open.is_empty() {
        return None;
    }
    let last = state.nudge.last.filter(|t| *t <= now);
    // The end of a snooze is a time the user picked, so it doesn't wait for a gap.
    let woke = last.is_none_or(|last| now - last >= WOKE_MIN_GAP) && open.iter().any(|t| t.just_woke(now));
    let now_woke = woke && open.iter().any(|t| t.is_now() && t.just_woke(now));
    if !now_woke {
        if !hours.contains(now) {
            return None;
        }
        if state.nudge.captured_at.is_some_and(|t| (0..CAPTURE_GRACE).contains(&(now - t))) {
            return None;
        }
        // A clock set backwards must not mean hours of silence.
        let quiet = state.nudge.quiet_until.is_some_and(|t| t > now && t - now <= GAP_SOMEDAY);
        if !woke && (quiet || !flexible_due(state, now, env, load, &open, last)) {
            return None;
        }
    }
    choices()
}

fn visible(state: &State, now: Stamp) -> Vec<&Task> {
    state.tasks.iter().filter(|t| !t.is_event() && !t.is_hidden(now)).collect()
}

fn flexible_due(state: &State, now: Stamp, env: &Env, load: &Load, open: &[&Task], last: Option<Stamp>) -> bool {
    let Some(last) = last else { return true };
    let retry_due = state.nudge.retry_at.is_some_and(|t| t <= now || t - now > GAP_SOMEDAY);
    let since = now - last;
    let gap = gap(state, now, load, open);
    retry_due || since >= gap || (env.at_break && gap <= GAP && since >= BREAK_MIN_GAP)
}

/// How long until flexible work may come up again, going by what is visible.
pub(crate) fn retry_gap(state: &State, now: Stamp) -> i64 {
    gap(state, now, &pick::assess(state, now), &visible(state, now))
}

fn gap(state: &State, now: Stamp, load: &Load, open: &[&Task]) -> i64 {
    if open.iter().any(|t| load.is_urgent(t)) {
        GAP_CRITICAL
    } else if open.iter().all(|t| t.when == When::Someday) {
        GAP_SOMEDAY
    } else if open.iter().all(|t| pick::pressure(t, now, state) < CALM_BELOW) {
        GAP_CALM
    } else {
        GAP
    }
}

fn escalation(ignored: u8, must: bool) -> Level {
    match ignored.saturating_add(u8::from(must)) {
        0 => Level::Card,
        1 => Level::Near,
        _ => Level::Strip,
    }
}
