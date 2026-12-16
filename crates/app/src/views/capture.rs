//! Add and edit.

use super::{Action, View};
use crate::ui::{rect, Field, Font, Ink, Look};
use remindeer_core::actions::Draft;
use remindeer_core::model::{default_minutes, Kind, Task, When};
use remindeer_core::parse::{self, Context};
use remindeer_core::time;

const W: i32 = 600;
const DIFFICULTY: [&str; 5] = ["trivial", "easy", "medium", "hard", "brutal"];
const MOTIVATION: [&str; 5] = ["dreading", "meh", "okay", "willing", "keen"];
/// Shown keen to dreading, so both sliders get worse to the right. The stored value still rises with keenness.
const DIFFICULTY_STOPS: [u8; 5] = [1, 2, 3, 4, 5];
const MOTIVATION_STOPS: [u8; 5] = [5, 4, 3, 2, 1];
const CHIPS: [(&str, i32); 6] =
    [("now", 62), ("today", 70), ("tomorrow", 92), ("this week", 92), ("soon", 68), ("someday", 92)];

#[derive(Debug, Clone, Default)]
pub struct Typed {
    pub title: String,
    pub when: String,
    pub length: String,
    pub why: String,
}

/// Anything set with a control wins over what was typed in the title line.
#[derive(Debug, Clone, Default)]
pub struct Capture {
    pub editing: Option<(u64, Draft)>,
    pub typed: Typed,
    pub kind: Option<Kind>,
    pub difficulty: Option<u8>,
    pub motivation: Option<u8>,
    pub must: Option<bool>,
    /// Opened to make a task fit, so start on its length.
    pub shorten: bool,
}

impl Capture {
    pub fn has_input(&self) -> bool {
        let typed = &self.typed;
        let (title, why) = match &self.editing {
            Some((_, original)) => (original.title.as_str(), original.why.as_str()),
            None => ("", ""),
        };
        let typing = typed.title != title || typed.why != why || !typed.when.is_empty() || !typed.length.is_empty();
        let clicking =
            self.kind.is_some() || self.difficulty.is_some() || self.motivation.is_some() || self.must.is_some();
        typing || clicking
    }

    pub fn edit(task: &Task) -> Self {
        let typed = Typed { title: task.title.clone(), why: task.why.clone(), ..Typed::default() };
        Self { editing: Some((task.id, Draft::of(task))), typed, ..Self::default() }
    }

    /// Always gives the best-guess draft, plus whatever stops it being saved.
    pub fn resolve(&self, cx: &Context) -> (Draft, Option<String>) {
        let typed = &self.typed;
        let mut problem = None;
        let mut retimed = self.editing.is_none();
        let mut draft = match &self.editing {
            // When editing the title is literal: "work hard" must stay "work hard".
            Some((_, draft)) => Draft { title: typed.title.clone(), why: typed.why.clone(), ..draft.clone() },
            None => {
                let parsed = parse::parse(&typed.title, cx);
                if parsed.repeats && typed.when.is_empty() {
                    problem = Some("Repeats aren't supported. Set a one-off time in When".to_owned());
                }
                let defaults = Draft::default();
                Draft {
                    title: parsed.title,
                    timing: parsed.timing.unwrap_or(defaults.timing),
                    minutes: parsed.minutes,
                    difficulty: parsed.difficulty.unwrap_or(defaults.difficulty),
                    motivation: parsed.motivation.unwrap_or(defaults.motivation),
                    must: parsed.must,
                    why: if typed.why.is_empty() { parsed.why } else { typed.why.clone() },
                }
            }
        };

        if !typed.when.is_empty() {
            retimed = true;
            match parse::parse_when(&typed.when, cx) {
                Some(timing) => draft.timing = timing,
                None => problem = Some(format!("I don't know when \"{}\" is. Try: fri 3pm, in 2h, this week", typed.when)),
            }
        }
        if let Some(kind) = self.kind.filter(|_| draft.timing.when.due().is_some()) {
            retimed |= kind != draft.timing.kind;
            draft.timing.kind = kind;
        }
        if !typed.length.is_empty() {
            match parse::parse_duration(&typed.length) {
                Some(minutes) => draft.minutes = Some(minutes),
                None => problem = Some(format!("I don't know how long \"{}\" is. Try: 20m, 2h", typed.length)),
            }
        }
        draft.difficulty = self.difficulty.unwrap_or(draft.difficulty);
        draft.motivation = self.motivation.unwrap_or(draft.motivation);
        draft.must = self.must.unwrap_or(draft.must);

        if draft.title.is_empty() {
            problem = Some("It needs a name".into());
        } else if retimed && draft.timing.when.due().is_some_and(|t| t <= cx.now) {
            problem = Some("That time has already passed".into());
        }
        (draft, problem)
    }

    pub fn view(&self, cx: &Context) -> View {
        let (draft, problem) = self.resolve(cx);
        let mut v = View::new(W, 420);
        v.focus = Some(if self.shorten { Field::Length } else { Field::Title });

        let adding = self.editing.is_none();
        let heading = if adding {
            "What do you need to do?"
        } else if self.shorten {
            "It won't fit. How long for a smaller version?"
        } else {
            "Edit task"
        };
        v.text(rect(16, 10, 440, 24), heading, Font::Small, Ink::Dim);
        v.edit(rect(16, 40, W - 32, 46), Field::Title, &self.typed.title, "call dentist tomorrow 2pm");
        let (preview, ink) = match problem {
            _ if adding && self.typed.title.is_empty() => {
                ("Try: call dentist tomorrow 2pm easy !     Enter on an empty line: what now?".to_owned(), Ink::Dim)
            }
            Some(problem) => (problem, Ink::Warn),
            None => (format!("{}  ·  {}", draft.title, describe(&draft, cx)), Ink::Dim),
        };
        v.text(rect(18, 90, W - 36, 22), preview, Font::Small, ink);

        let left = 108;
        let full = W - left - 16;
        for (y, text) in [(122, "When"), (200, "How long"), (243, "Difficulty"), (281, "Motivation"), (322, "Why")] {
            v.text(rect(16, y, left - 20, 30), text, Font::Small, Ink::Dim);
        }

        let mut x = left;
        for (chip, w) in CHIPS {
            let on = chip_matches(chip, draft.timing.when);
            v.toggle(rect(x, 122, w - 4, 30), chip, &format!("When: {chip}"), on, Action::Chip(chip));
            x += w;
        }
        let when_cue = match (adding, draft.timing.when.due()) {
            (false, Some(due)) => cx.locale.moment(due, cx.now),
            _ => "or: fri 3pm, dec 24, in 2h".to_owned(),
        };
        v.edit(rect(left, 158, 244, 32), Field::When, &self.typed.when, &when_cue);
        let timed = draft.timing.when.due().is_some();
        for (kind, text, x) in [(Kind::At, "happens at", 360), (Kind::By, "finish by", 474)] {
            let on = timed && draft.timing.kind == kind;
            v.toggle(rect(x, 159, 110, 30), text, text, on, Action::SetKind(kind));
        }

        let guess = draft.minutes.unwrap_or(default_minutes(draft.difficulty));
        let length_cue = format!("{} (or 20m, 2h)", time::span(i64::from(guess) * time::MIN));
        v.edit(rect(left, 199, 244, 32), Field::Length, &self.typed.length, &length_cue);
        v.toggle(rect(360, 200, 224, 30), "!  Must do", "Must do", draft.must, Action::Must);

        let mut slider = |y: i32, name: &str, words: [&str; 5], stops: [u8; 5], chosen: u8, action: fn(u8) -> Action| {
            for (value, i) in stops.into_iter().zip(0..) {
                let word = words[usize::from(value - 1)];
                let r = rect(left + i * full / 5, y, full / 5 - 3, 30);
                v.toggle(r, word, &format!("{name}: {word}, {} of 5", i + 1), value == chosen, action(value));
            }
        };
        slider(243, "Difficulty", DIFFICULTY, DIFFICULTY_STOPS, draft.difficulty, Action::Difficulty);
        slider(281, "Motivation", MOTIVATION, MOTIVATION_STOPS, draft.motivation, Action::Motivation);

        v.edit(rect(left, 321, full, 32), Field::Why, &self.typed.why, "optional: quoted back to you when you stall");

        v.button(rect(W - 228, 372, 100, 34), "Cancel", Look::Plain, Action::Close);
        v.button(rect(W - 120, 372, 104, 34), "Save", Look::Primary, Action::SaveTask);
        v
    }
}

fn chip_matches(chip: &str, when: When) -> bool {
    match when {
        When::Now(_) => chip == "now",
        When::Today(_) => chip == "today",
        When::Tomorrow(_) => chip == "tomorrow",
        When::Week(_) => chip == "this week",
        When::Soon => chip == "soon",
        When::Someday => chip == "someday",
        When::Exact(_) | When::Date(_) => false,
    }
}

fn describe(draft: &Draft, cx: &Context) -> String {
    let when = match (draft.timing.when, draft.timing.when.due()) {
        (When::Now(_), _) => "now".to_owned(),
        (When::Someday, _) => "someday".to_owned(),
        (When::Week(end), _) => {
            // "This week" is fuzzy, so spell out which date it became.
            let day = cx.hours.logical_day(end - 1);
            format!("by the end of Sunday {}", cx.locale.date(day))
        }
        (_, Some(due)) if draft.timing.kind == Kind::At => format!("happens {}", cx.locale.moment(due, cx.now)),
        (_, Some(due)) => format!("by {}", cx.locale.moment(due, cx.now)),
        (_, None) => "soon".to_owned(),
    };
    let mut parts = vec![when];
    if let Some(minutes) = draft.minutes {
        parts.push(time::span(i64::from(minutes) * time::MIN));
    }
    if draft.difficulty != 3 {
        parts.push(DIFFICULTY[usize::from(draft.difficulty.clamp(1, 5) - 1)].into());
    }
    if draft.motivation != 3 {
        parts.push(MOTIVATION[usize::from(draft.motivation.clamp(1, 5) - 1)].into());
    }
    if draft.must {
        parts.push("must do".into());
    }
    if !draft.why.is_empty() {
        parts.push(format!("because {}", draft.why));
    }
    parts.join("  ·  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Item;

    #[test]
    fn both_sliders_get_worse_to_the_right() {
        let cx = Context { now: time::at(2026, 12, 14, 10, 0), hours: Default::default(), locale: Default::default() };
        let (mut difficulty, mut motivation) = (Vec::new(), Vec::new());
        for item in Capture::default().view(&cx).items {
            match item {
                Item::Button { r, text, action: Action::Difficulty(value), .. } => difficulty.push((r.x, text, value)),
                Item::Button { r, text, action: Action::Motivation(value), .. } => motivation.push((r.x, text, value)),
                _ => {}
            }
        }
        let stops = |row: &mut Vec<(i32, String, u8)>| {
            row.sort();
            row.iter().map(|(_, text, value)| format!("{text}{value}")).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(stops(&mut difficulty), "trivial1 easy2 medium3 hard4 brutal5");
        assert_eq!(stops(&mut motivation), "keen5 willing4 okay3 meh2 dreading1");
    }

    #[test]
    fn repeats_wait_for_a_one_off_time() {
        let cx = Context { now: time::at(2026, 12, 14, 10, 0), hours: Default::default(), locale: Default::default() };
        let mut capture = Capture::default();
        capture.typed.title = "standup every monday 9am".into();
        assert!(capture.resolve(&cx).1.is_some());
        capture.typed.when = "monday 9am".into();
        assert!(capture.resolve(&cx).1.is_none());
    }
}
