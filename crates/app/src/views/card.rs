//! Nudges, and the friction pages reached from them.

use super::{Action, View};
use crate::deer::Mood;
use crate::ui::{rect, Field, Font, Ink, Look};
use remindeer_core::actions::{self, Pick};
use remindeer_core::engine::{Level, Nudge};
use remindeer_core::model::{State, Task};
use remindeer_core::pick::{self, Choice};
use remindeer_core::quotes::Quote;
use remindeer_core::time::{self, Locale, Stamp};

const W: i32 = 420;
const STRIP_W: i32 = 540;

#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    Choices,
    Alarm(u64),
    CheckIn(u64),
    Wrong(u64),
    Step(u64),
    Why(u64),
    Times(u64, Pick),
    Cheer { title: String, line: &'static str, mood: Mood },
}

impl Page {
    fn of(nudge: Nudge) -> Self {
        match nudge {
            Nudge::Alarm(id) => Self::Alarm(id),
            Nudge::CheckIn(id) => Self::CheckIn(id),
            Nudge::Choices => Self::Choices,
        }
    }

    pub fn task(&self) -> Option<u64> {
        match self {
            Self::Alarm(id) | Self::CheckIn(id) | Self::Wrong(id) | Self::Step(id) | Self::Why(id) | Self::Times(id, _) => {
                Some(*id)
            }
            Self::Choices | Self::Cheer { .. } => None,
        }
    }

    pub fn takes_typing(&self) -> bool {
        matches!(self, Self::Step(_) | Self::Times(..))
    }
}

pub struct Card {
    /// `None` when the user asked for it.
    pub nudge: Option<Nudge>,
    pub level: Level,
    /// Showing as a strip or whisper until opened.
    pub folded: bool,
    pub page: Page,
    trail: Vec<Page>,
    pub choices: Vec<Choice>,
    pub selected: usize,
    pub error: String,
    /// Seconds it has been up while the user was around to see it.
    pub seen: u32,
    pub opened: Stamp,
    /// Picked when it opens, so it holds still while the card is up.
    pub quote: Option<&'static Quote>,
}

impl Card {
    pub fn asked(page: Page) -> Self {
        Self {
            nudge: None,
            level: Level::Card,
            folded: false,
            page,
            trail: Vec::new(),
            choices: Vec::new(),
            selected: 0,
            error: String::new(),
            seen: 0,
            opened: 0,
            quote: None,
        }
    }

    pub fn asked_choices(choices: Vec<Choice>) -> Self {
        Self { choices, ..Self::asked(Page::Choices) }
    }

    pub fn nudge(nudge: Nudge, level: Level, choices: Vec<Choice>) -> Self {
        let folded = matches!(level, Level::Whisper | Level::Strip);
        Self { nudge: Some(nudge), level, folded, choices, ..Self::asked(Page::of(nudge)) }
    }

    pub fn is_strip(&self) -> bool {
        self.folded && self.level == Level::Strip
    }

    pub fn is_cheer(&self) -> bool {
        matches!(self.page, Page::Cheer { .. })
    }

    pub fn go(&mut self, page: Page) {
        let from = std::mem::replace(&mut self.page, page);
        self.trail.push(from);
        self.error.clear();
        self.seen = 0;
    }

    pub fn back(&mut self) -> bool {
        let Some(page) = self.trail.pop() else { return false };
        self.page = page;
        self.error.clear();
        true
    }

    pub fn fold(&mut self) {
        self.folded = true;
        self.seen = 0;
        self.trail.clear();
        if let Some(nudge) = self.nudge {
            self.page = Page::of(nudge);
        }
    }

    /// Drops whatever no longer applies. False if the card itself no longer does.
    pub fn prune(&mut self, state: &State, now: Stamp) -> bool {
        let still_true = match self.nudge {
            Some(Nudge::Alarm(id)) => state.task(id).is_some_and(|t| t.is_event() && t.alarm.is_some_and(|a| a <= now)),
            Some(Nudge::CheckIn(id)) => state.nudge.focus.is_some_and(|f| f.id == id && f.is_due(now)),
            Some(Nudge::Choices) | None => true,
        };
        if !still_true || self.page.task().is_some_and(|id| state.task(id).is_none()) {
            return false;
        }
        let had = self.choices.len();
        self.choices.retain(|c| state.task(c.id).is_some_and(|t| !t.is_event() && !t.is_hidden(now)));
        self.selected = self.selected.min(self.choices.len().saturating_sub(1));
        had == 0 || !self.choices.is_empty()
    }

    pub fn view(&self, state: &State, now: Stamp, locale: Locale) -> View {
        let mascot = state.settings.mascot;
        if self.folded {
            return self.folded_view(state, mascot);
        }
        let task = self.page.task().and_then(|id| state.task(id));
        let mut v = match (&self.page, task) {
            (Page::Alarm(_), Some(t)) => alarm(t, now, locale),
            (Page::CheckIn(_), Some(t)) => check_in(t),
            (Page::Wrong(_), Some(t)) => whats_wrong(t, mascot),
            (Page::Step(_), Some(t)) => first_step(t),
            (Page::Why(_), Some(t)) => quote_why(t, mascot),
            (Page::Times(_, purpose), Some(t)) => times(t, *purpose, state, now, &self.error),
            (Page::Cheer { title, line, mood }, _) => cheer(title, line, *mood, mascot),
            _ => self.choices_view(state, now, mascot),
        };
        let has_room = match self.page {
            Page::Choices | Page::Alarm(_) | Page::CheckIn(_) | Page::Cheer { .. } => true,
            // Your own reason says it better.
            Page::Why(_) => task.is_some_and(|t| t.why.is_empty()),
            Page::Wrong(_) | Page::Step(_) | Page::Times(..) => false,
        };
        if let Some(quote) = self.quote.filter(|_| has_room && state.settings.quotes) {
            let r = rect(16, v.h + 4, v.w - 32, 0);
            super::add_quote(&mut v, r, quote);
            v.h += super::quote_height(quote, r.w);
        }
        v.corner(if self.trail.is_empty() { "Close" } else { "Back" }, Action::Back);
        v
    }

    fn folded_view(&self, state: &State, mascot: bool) -> View {
        if self.level == Level::Whisper {
            // Others may be looking at a fullscreen screen, so no title.
            let mut v = View::new(250, 40);
            v.button(rect(4, 4, 242, 32), "Remindeer: something's due", Look::Quiet, Action::Expand);
            return v;
        }
        let mut v = View::new(STRIP_W, 46);
        let x = if mascot {
            v.deer(rect(8, 5, 36, 36), Mood::Curious);
            52
        } else {
            12
        };
        let first = self.page.task().or_else(|| self.choices.first().map(|c| c.id));
        let title = first.and_then(|id| state.task(id)).map_or("What now?", |t| t.title.as_str());
        v.text(rect(x, 7, STRIP_W - x - 104, 32), title, Font::Bold, Ink::Normal);
        v.button(rect(STRIP_W - 96, 7, 88, 32), "Answer", Look::Primary, Action::Expand);
        v
    }

    fn choices_view(&self, state: &State, now: Stamp, mascot: bool) -> View {
        let options: Vec<(&Task, &Choice)> =
            self.choices.iter().filter_map(|c| state.task(c.id).map(|t| (t, c))).collect();
        let Some((chosen, _)) = options.get(self.selected).copied() else {
            return nothing_to_offer(state.tasks.is_empty(), mascot);
        };

        let overloaded = pick::assess(state, now).overloaded;
        let rows = options.len() as i32;
        let mut v = View::new(W, 92 + rows * 58 + if overloaded { 36 } else { 0 });
        let heading = if self.selected == 0 && rows > 1 { "Pick one. The top one is a good start." } else { "Pick one" };
        v.text(rect(16, 10, 310, 24), heading, Font::Small, Ink::Dim);
        for (i, (task, choice)) in options.iter().enumerate() {
            let title = if task.first_step.is_empty() {
                task.title.clone()
            } else {
                format!("{}: {}", task.title, task.first_step)
            };
            v.row(rect(12, 42 + i as i32 * 58, W - 24, 52), &title, &choice.reason, i == self.selected, Action::Select(i));
        }
        let y = 46 + rows * 58;
        answer_buttons(&mut v, y, chosen.id);
        if overloaded {
            v.button(rect(12, y + 42, W - 24, 30), "This won't all fit. Choose what to cut", Look::Quiet, Action::Triage);
        }
        v
    }
}

fn answer_buttons(v: &mut View, y: i32, id: u64) {
    v.button(rect(12, y, 108, 36), "Doing it", Look::Primary, Action::Doing(id));
    v.button(rect(126, y, 76, 36), "Done", Look::Plain, Action::Done(id));
    v.button(rect(208, y, 96, 36), "Not now", Look::Plain, Action::NotNow(id));
    v.button(rect(310, y, 98, 36), "I'm stuck", Look::Plain, Action::Stuck(id));
}

fn nothing_to_offer(no_tasks: bool, mascot: bool) -> View {
    let mut v = View::new(W, 174);
    let x = if mascot {
        v.deer(rect(20, 36, 72, 72), Mood::Happy);
        106
    } else {
        20
    };
    let (title, line) = if no_tasks {
        ("All clear", "Nothing on your plate.")
    } else {
        ("Nothing needs you right now", "The rest is scheduled or waiting.")
    };
    v.text(rect(x, 44, W - x - 12, 28), title, Font::Title, Ink::Normal);
    v.text(rect(x, 74, W - x - 12, 22), line, Font::Small, Ink::Dim);
    v.button(rect(20, 120, W - 40, 34), "Add a task", Look::Primary, Action::AddTask);
    v
}

fn titled(height: i32, label: &str, title: &str) -> View {
    let mut v = View::new(W, height);
    v.text(rect(16, 10, 320, 24), label, Font::Small, Ink::Dim);
    v.text(rect(16, 38, W - 32, 30), title, Font::Title, Ink::Normal);
    v
}

fn alarm(task: &Task, now: Stamp, locale: Locale) -> View {
    let due = task.when.due().unwrap_or(now);
    let early = due > now;
    let label = if early { format!("In {}", time::span(due - now)) } else { "It's time".to_owned() };
    let mut v = titled(164, &label, &task.title);
    let at = locale.moment(due, now);
    let detail = if task.why.is_empty() { at } else { format!("{at}  ·  because {}", task.why) };
    v.text(rect(16, 70, W - 32, 22), detail, Font::Small, Ink::Dim);
    let y = 112;
    if early {
        v.button(rect(12, y, 120, 36), "Got it", Look::Primary, Action::GotIt(task.id));
        v.button(rect(138, y, 130, 36), "Already done", Look::Plain, Action::Done(task.id));
        v.button(rect(274, y, 134, 36), "Reschedule", Look::Plain, Action::ChooseTime(task.id, Pick::Move));
    } else {
        answer_buttons(&mut v, y, task.id);
    }
    v
}

fn check_in(task: &Task) -> View {
    let mut v = titled(164, "How'd it go?", &task.title);
    if !task.first_step.is_empty() {
        v.text(rect(16, 70, W - 32, 22), format!("Step: {}", task.first_step), Font::Small, Ink::Dim);
    }
    let y = 112;
    v.button(rect(12, y, 76, 36), "Done", Look::Primary, Action::Done(task.id));
    v.button(rect(94, y, 100, 36), "Still going", Look::Plain, Action::KeepGoing(task.id));
    v.button(rect(200, y, 114, 36), "Take a break", Look::Plain, Action::Break(task.id));
    v.button(rect(320, y, 88, 36), "I'm stuck", Look::Plain, Action::Stuck(task.id));
    v
}

fn whats_wrong(task: &Task, mascot: bool) -> View {
    let mut v = View::new(W, 236);
    let x = if mascot {
        v.deer(rect(14, 14, 56, 56), Mood::Curious);
        80
    } else {
        16
    };
    v.text(rect(x, 14, 260, 24), "What's in the way?", Font::Small, Ink::Dim);
    v.text(rect(x, 40, W - x - 12, 28), task.title.as_str(), Font::Title, Ink::Normal);
    let fixes = [
        ("It's too big", Action::TooBig(task.id)),
        ("I don't want to", Action::DontWant(task.id)),
        ("It's a bad time", Action::ChooseTime(task.id, Pick::Move)),
        ("I'm blocked", Action::ChooseTime(task.id, Pick::Blocked)),
    ];
    for ((text, action), i) in fixes.into_iter().zip(0..) {
        v.button(rect(12 + (i % 2) * 201, 84 + (i / 2) * 44, 195, 38), text, Look::Plain, action);
    }
    v.button(rect(12, 184, W - 24, 38), "It doesn't matter. Drop it", Look::Quiet, Action::Drop(task.id));
    v
}

fn first_step(task: &Task) -> View {
    let mut v = titled(192, "What's the first tiny step?", &task.title);
    v.edit(rect(12, 82, W - 24, 38), Field::Step, &task.first_step, "open the folder, find the form...");
    v.focus = Some(Field::Step);
    v.button(rect(12, 138, W - 24, 38), "Start just that: 10 minutes", Look::Primary, Action::StartStep(task.id));
    v
}

fn quote_why(task: &Task, mascot: bool) -> View {
    let mut v = View::new(W, 212);
    let x = if mascot {
        v.deer(rect(14, 46, 72, 72), Mood::Calm);
        100
    } else {
        16
    };
    v.text(rect(16, 10, 320, 24), task.title.as_str(), Font::Small, Ink::Dim);
    let (headline, line) = if task.why.is_empty() {
        ("Fair enough.".to_owned(), "You don't have to finish it. Five minutes, then you can stop.")
    } else {
        (format!("\"{}\"", task.why), "That was your reason. Five minutes, then you can stop.")
    };
    v.para(rect(x, 46, W - x - 16, 54), headline, Font::Title, Ink::Normal);
    v.para(rect(x, 102, W - x - 16, 44), line, Font::Small, Ink::Dim);
    v.button(rect(12, 158, 250, 38), "Try five minutes", Look::Primary, Action::TryFive(task.id));
    v.button(rect(268, 158, 140, 38), "Drop it", Look::Plain, Action::Drop(task.id));
    v
}

fn times(task: &Task, purpose: Pick, state: &State, now: Stamp, error: &str) -> View {
    let options = actions::time_options(state, task.id, purpose, now);
    let rows = options.len().div_ceil(3) as i32;
    let y = 82 + rows * 42;
    let label = match purpose {
        Pick::Snooze => "When should I come back?",
        Pick::Move => "Move it to",
        Pick::Blocked => "Wait until (or the last safe moment to start)",
    };
    let mut v = titled(y + 70, label, &task.title);
    for ((text, at), i) in options.into_iter().zip(0..) {
        let action = Action::UseTime(task.id, purpose, at);
        v.button(rect(12 + (i % 3) * 133, 78 + (i / 3) * 42, 127, 36), text, Look::Plain, action);
    }
    v.edit(rect(12, y, W - 124, 36), Field::MoveTo, "", "or type: fri 3pm, in 2h");
    v.focus = Some(Field::MoveTo);
    v.button(rect(W - 104, y, 92, 36), "Set", Look::Primary, Action::TypedTime(task.id, purpose));
    v.text(rect(14, y + 40, W - 28, 22), error, Font::Small, Ink::Warn);
    v
}

fn cheer(title: &str, line: &str, mood: Mood, mascot: bool) -> View {
    let mut v = View::new(W, 120);
    let x = if mascot {
        v.deer(rect(18, 24, 72, 72), mood);
        106
    } else {
        20
    };
    v.text(rect(x, 36, W - x - 12, 28), title, Font::Title, Ink::Normal);
    v.text(rect(x, 66, W - x - 12, 22), line, Font::Small, Ink::Dim);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Item;

    #[test]
    fn add_a_task_spans_the_card_with_equal_margins() {
        for mascot in [true, false] {
            let mut state = State::default();
            state.settings.mascot = mascot;
            let mut card = Card::asked_choices(Vec::new());
            card.quote = Some(remindeer_core::quotes::nth(0));
            let view = card.view(&state, 0, Locale::default());
            let r = view
                .items
                .iter()
                .find(|i| matches!(i, Item::Button { action: Action::AddTask, .. }))
                .map(Item::rect)
                .unwrap();
            assert_eq!((r.x, view.w - r.x - r.w), (20, 20));
        }
    }

    #[test]
    fn quotes_follow_the_setting() {
        let mut state = State::default();
        let mut card = Card::asked_choices(Vec::new());
        card.quote = Some(remindeer_core::quotes::nth(0));
        let with = card.view(&state, 0, Locale::default()).h;
        state.settings.quotes = false;
        assert!(card.view(&state, 0, Locale::default()).h < with);
    }
}
