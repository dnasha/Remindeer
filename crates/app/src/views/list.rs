//! Every task, for the times you do want to see the pile.

use super::{Action, View};
use crate::deer::Mood;
use crate::ui::{rect, Font, Ink, Look};
use remindeer_core::actions::Pick;
use remindeer_core::model::{Outcome, State, Task, When};
use remindeer_core::pick::{self, Load};
use remindeer_core::{quotes, stats};
use remindeer_core::time::{self, Locale, Stamp};

const W: i32 = 580;
const PER_PAGE: usize = 7;

#[derive(Debug, Clone, Default)]
pub struct List {
    pub finished: bool,
    pub page: usize,
    pub selected: Option<u64>,
}

struct Row {
    id: u64,
    title: String,
    detail: String,
}

impl List {
    pub fn view(&self, state: &State, now: Stamp, locale: Locale) -> View {
        let load = pick::assess(state, now);
        let hours = state.settings.hours;
        let today = hours.logical_day(now);
        let done_today = stats::record(&state.history, today).done;

        let mut v = View::new(W, 560);
        v.text(rect(16, 12, 300, 28), "Tasks", Font::Title, Ink::Normal);
        let summary = format!("{} open  ·  {done_today} done today", state.tasks.len());
        v.text(rect(16, 42, 250, 26), summary, Font::Small, Ink::Dim);
        v.toggle(rect(W - 220, 42, 98, 28), "Open", "Open tasks", !self.finished, Action::Tab(false));
        v.toggle(rect(W - 118, 42, 102, 28), "Finished", "Finished tasks", self.finished, Action::Tab(true));

        let rows = if self.finished { finished_rows(state, now, locale) } else { open_rows(state, now, locale, &load) };

        let banner = if self.finished {
            ""
        } else if load.overloaded {
            "This won't all fit. Move, shrink or drop something; the marked one frees the most."
        } else if !load.needs_decision.is_empty() {
            "Some tasks are overdue or can't fit: move, shrink or drop them."
        } else {
            ""
        };
        v.text(rect(16, 76, W - 32, 22), banner, Font::Small, Ink::Warn);

        let pages = rows.len().div_ceil(PER_PAGE).max(1);
        let page = self.page.min(pages - 1);
        for (row, i) in rows.iter().skip(page * PER_PAGE).take(PER_PAGE).zip(0..) {
            let on = self.selected == Some(row.id);
            v.row(rect(12, 102 + i * 54, W - 24, 50), &row.title, &row.detail, on, Action::Row(row.id));
        }
        if rows.is_empty() {
            if state.settings.mascot {
                v.deer(rect(W / 2 - 48, 190, 96, 96), Mood::Happy);
            }
            let text = if self.finished { "Nothing finished yet." } else { "All clear." };
            v.centered(rect(16, 300, W - 32, 26), text, Font::Body, Ink::Dim);
            if state.settings.quotes {
                super::add_quote(&mut v, rect(24, 350, W - 48, 0), quotes::of_day(today));
            }
        }
        if pages > 1 {
            let y = 482;
            v.button(rect(12, y, 90, 28), "Previous", Look::Quiet, Action::Page(page.saturating_sub(1)));
            v.text(rect(W / 2 - 24, y, 120, 28), format!("{} of {pages}", page + 1), Font::Small, Ink::Dim);
            v.button(rect(W - 102, y, 90, 28), "Next", Look::Quiet, Action::Page((page + 1).min(pages - 1)));
        }

        let y = 514;
        // Never act on a row that can't be seen.
        let mut visible = rows.iter().skip(page * PER_PAGE).take(PER_PAGE);
        match self.selected.filter(|id| visible.any(|row| row.id == *id)) {
            Some(id) if self.finished => v.button(rect(12, y, 120, 34), "Restore", Look::Primary, Action::Restore(id)),
            Some(id) => {
                let buttons = [
                    ("Do it", Action::Doing(id)),
                    ("Done", Action::Done(id)),
                    ("Edit", Action::Edit(id)),
                    ("Move", Action::ChooseTime(id, Pick::Move)),
                    ("Shrink", Action::TooBig(id)),
                    ("Drop", Action::Drop(id)),
                ];
                for ((text, action), i) in buttons.into_iter().zip(0..) {
                    let look = if i == 0 { Look::Primary } else { Look::Plain };
                    v.button(rect(12 + i * 93, y, 89, 34), text, look, action);
                }
            }
            None => {
                v.button(rect(12, y, 120, 34), "Add a task", Look::Plain, Action::AddTask);
                let hint = if self.finished { "Select one to restore it." } else { "Select one to act on it." };
                v.text(rect(146, y, 360, 34), hint, Font::Small, Ink::Dim);
            }
        }
        v.button(rect(W - 142, 8, 70, 28), "Stats", Look::Quiet, Action::Stats);
        v.corner("Close", Action::Close);
        v
    }
}

fn finished_rows(state: &State, now: Stamp, locale: Locale) -> Vec<Row> {
    state
        .finished
        .iter()
        .rev()
        .map(|f| {
            let verb = if f.outcome == Outcome::Done { "done" } else { "dropped" };
            Row { id: f.task.id, title: f.task.title.clone(), detail: format!("{verb} {}", locale.moment(f.at, now)) }
        })
        .collect()
}

fn group(task: &Task, load: &Load) -> u8 {
    if load.needs_decision.contains(&task.id) {
        0
    } else if load.is_urgent(task) {
        1
    } else if task.when.due().is_some() {
        2
    } else if task.when == When::Someday {
        4
    } else {
        3
    }
}

fn open_rows(state: &State, now: Stamp, locale: Locale, load: &Load) -> Vec<Row> {
    let cut = if load.overloaded { pick::best_to_cut(state, now) } else { None };
    let mut tasks: Vec<&Task> = state.tasks.iter().collect();
    tasks.sort_by_key(|t| (group(t, load), t.when.due(), t.created));

    tasks
        .into_iter()
        .map(|task| {
            let mut parts = Vec::new();
            if cut == Some(task.id) {
                parts.push("good one to cut".to_owned());
            }
            parts.push(match (task.when, task.when.due()) {
                (When::Now(_), _) => "now".to_owned(),
                (When::Someday, _) => "someday".to_owned(),
                (_, Some(due)) if task.is_event() => format!("happens {}", locale.moment(due, now)),
                (_, Some(due)) if due <= now => format!("overdue since {}", locale.moment(due, now)),
                (_, Some(due)) => format!("by {}", locale.moment(due, now)),
                (_, None) => "soon".to_owned(),
            });
            if !task.is_event() {
                parts.push(format!("about {}", time::span(task.remaining_secs())));
            }
            if state.nudge.focus.is_some_and(|f| f.id == task.id) {
                parts.push("doing it".to_owned());
            } else if load.critical.contains(&task.id) {
                parts.push("critical".to_owned());
            } else if let Some(until) = task.hidden_until.filter(|t| *t > now) {
                parts.push(format!("waiting until {}", locale.moment(until, now)));
            }
            if task.must {
                parts.push("must do".to_owned());
            }
            Row { id: task.id, title: task.title.clone(), detail: parts.join("  ·  ") }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Item;
    use remindeer_core::actions::{self, Draft};

    #[test]
    fn a_row_on_another_page_cannot_be_acted_on() {
        let (mut state, now) = (State::default(), time::at(2026, 12, 14, 10, 0));
        for i in 0..10 {
            actions::add(&mut state, Draft { title: format!("t{i}"), ..Draft::default() }, now + i);
        }
        let list = List { page: 1, selected: Some(1), ..List::default() };
        let view = list.view(&state, now, Locale::default());
        assert!(!view.items.iter().any(|i| matches!(i, Item::Button { action: Action::Drop(_), .. })));
    }
}
