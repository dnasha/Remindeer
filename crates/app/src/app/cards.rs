//! The nudge card: showing it, aging it, and what its buttons do.

use super::screens::Screen;
use super::{App, CARD_TICK};
use crate::panel::{Manner, Panel, Place};
use crate::deer::Mood;
use crate::ui::Field;
use crate::views::card::{Card, Page};
use crate::views::list::List;
use crate::views::Action;
use crate::{sense, win};
use remindeer_core::actions::{self, Deferral, Pick};
use remindeer_core::engine::{Env, Level, Nudge};
use remindeer_core::model::{Kind, Outcome, State, When};
use remindeer_core::parse::{self, Timing};
use remindeer_core::{pick, quotes, stats};
use remindeer_core::time::{Hours, Stamp};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK;

const CARD_LIFETIME: u32 = 90;
const CHEER_LIFETIME: u32 = 5;
/// With a quote there is more to read.
const CHEER_QUOTE_LIFETIME: u32 = 15;
/// With no input for this long the card isn't being seen, so it isn't being ignored either.
const LOOKING: u32 = 60;
/// Input this recent in a card that takes typing means it is being typed in.
const TYPING: u32 = 15;

impl App {
    /// A card the user asked for: it takes focus.
    pub(super) fn ask(&mut self, page: Page) {
        self.open_card(Card::asked(page));
    }

    pub(super) fn what_now(&mut self) {
        let now = win::now();
        if let Some((card, panel)) = &mut self.card
            && card.nudge.is_some() {
                card.seen = 0;
                if std::mem::take(&mut card.folded) {
                    panel.relocate(&card.view(&self.state, now, self.locale), Place::Corner);
                }
                panel.activate();
                return;
            }
        let choices = pick::pick(&self.state, now, self.locale);
        if !choices.is_empty() {
            pick::mark_shown(&mut self.state, &choices, now);
            // Asking counts, so the same choices don't come straight back as a nudge.
            actions::acknowledge(&mut self.state, now);
            self.save();
        }
        self.open_card(Card::asked_choices(choices));
        self.tick(false);
    }

    fn open_card(&mut self, mut card: Card) {
        self.card = None;
        card.opened = win::now();
        if self.state.settings.quotes {
            card.quote = Some(quotes::nth(self.state.quote_next));
            self.state.quote_next = self.state.quote_next.wrapping_add(1);
            self.save();
        }
        let asked = card.nudge.is_none() && !card.is_cheer();
        let place = match card.level {
            Level::Whisper => Place::Whisper,
            Level::Card => Place::Corner,
            Level::Near => Place::NearActive,
            Level::Strip => Place::Edge,
        };
        let manner = if asked { Manner::Focused } else { Manner::Quiet };
        let view = card.view(&self.state, win::now(), self.locale);
        self.card = Panel::open(&view, place, manner).map(|panel| (card, panel));
        self.schedule(CARD_TICK);
    }

    pub(super) fn render_card(&mut self) {
        if let Some((card, panel)) = &mut self.card {
            panel.set(&card.view(&self.state, win::now(), self.locale));
        }
    }

    pub(super) fn card_dpi(&mut self, dpi: u32, suggested: [i32; 4]) {
        if let Some((card, panel)) = &mut self.card {
            panel.dpi_changed(&card.view(&self.state, win::now(), self.locale), dpi, suggested);
        }
    }

    pub(super) fn card_step(&mut self, delta: isize) {
        let Some((card, _)) = &self.card else { return };
        let last = card.choices.len().saturating_sub(1);
        self.card_action(Action::Select(card.selected.saturating_add_signed(delta).min(last)));
    }

    pub(super) fn card_enter(&mut self) {
        let Some((card, _)) = &self.card else { return };
        let action = match card.page {
            _ if card.folded => Some(Action::Expand),
            Page::Step(id) => Some(Action::StartStep(id)),
            Page::Times(id, purpose) => Some(Action::TypedTime(id, purpose)),
            Page::Choices => card.choices.get(card.selected).map(|choice| Action::Doing(choice.id)),
            _ => None,
        };
        if let Some(action) = action {
            self.card_action(action);
        }
    }

    pub(super) fn card_action(&mut self, action: Action) {
        let cx = self.cx();
        let now = cx.now;
        let Some((card, panel)) = &mut self.card else { return };
        card.seen = 0;
        match action {
            Action::Back => return self.dismiss(),
            Action::Expand => {
                card.folded = false;
                let place = if card.level == Level::Whisper { Place::Whisper } else { Place::Edge };
                panel.relocate(&card.view(&self.state, now, self.locale), place);
                self.schedule(CARD_TICK);
                return;
            }
            Action::Select(index) => {
                if card.folded || card.page != Page::Choices || index >= card.choices.len() {
                    return;
                }
                card.selected = index;
            }
            Action::Stuck(id) => card.go(Page::Wrong(id)),
            Action::DontWant(id) => card.go(Page::Why(id)),
            Action::TooBig(id) => {
                if !needs_shorter(&self.state, id, now) {
                    card.go(Page::Step(id));
                } else {
                    self.card = None;
                    actions::acknowledge(&mut self.state, now);
                    self.save();
                    return self.open_edit(id, true);
                }
            }
            Action::ChooseTime(id, purpose) => card.go(Page::Times(id, purpose)),
            Action::NotNow(id) => match actions::not_now(&mut self.state, id, now) {
                Some(Deferral::PickWhen) => card.go(Page::Times(id, Pick::Snooze)),
                Some(Deferral::WhatsWrong) => card.go(Page::Wrong(id)),
                Some(Deferral::Snoozed(_)) | None => return self.answered(),
            },
            Action::Doing(id) => {
                // It may have offered just a step.
                let step = card.choices.iter().find(|c| c.id == id).and_then(|c| c.step);
                actions::start(&mut self.state, id, step, now);
                return self.answered();
            }
            Action::GotIt(id) => {
                actions::got_it(&mut self.state, id, now);
                return self.answered();
            }
            Action::KeepGoing(id) => {
                actions::keep_going(&mut self.state, id, now);
                return self.answered();
            }
            Action::Break(id) => {
                actions::take_break(&mut self.state, id, now);
                return self.answered();
            }
            Action::TryFive(id) => {
                actions::start(&mut self.state, id, Some(5), now);
                return self.answered();
            }
            Action::StartStep(id) => {
                let step = panel.value(Field::Step);
                actions::shrink(&mut self.state, id, &step, now);
                return self.answered();
            }
            Action::UseTime(id, purpose, at) => {
                if at <= now {
                    // The card sat open past the time on the button.
                    return self.render_card();
                }
                let deadline = self.state.task(id).is_some_and(|t| !t.is_event() && t.when.due().is_some());
                let timing = preset_timing(deadline && purpose == Pick::Move, at, self.state.settings.hours);
                match purpose {
                    Pick::Move => actions::move_to(&mut self.state, id, timing, now),
                    Pick::Snooze | Pick::Blocked => actions::snooze(&mut self.state, id, at, now),
                }
                return self.answered();
            }
            Action::TypedTime(id, purpose) => {
                let parsed = parse::parse_when(&panel.value(Field::MoveTo), &cx);
                let usable = parsed.filter(|timing| match timing.when.due() {
                    Some(due) => due > now,
                    None => purpose == Pick::Move,
                });
                let Some(timing) = usable else {
                    "Try: fri 3pm, tomorrow, in 2h".clone_into(&mut card.error);
                    return self.render_card();
                };
                match (purpose, actions::wake_time(timing.when, self.state.settings.hours, now)) {
                    (Pick::Snooze | Pick::Blocked, Some(until)) => actions::snooze(&mut self.state, id, until, now),
                    _ => actions::move_to(&mut self.state, id, timing, now),
                }
                return self.answered();
            }
            Action::Done(id) => {
                self.card = None;
                return self.finish(id, Outcome::Done);
            }
            Action::Drop(id) => {
                self.card = None;
                return self.finish(id, Outcome::Dropped);
            }
            Action::AddTask => {
                self.card = None;
                return self.capture();
            }
            Action::Triage => {
                self.card = None;
                actions::acknowledge(&mut self.state, now);
                self.save();
                return self.open_screen(Screen::List(List::default()));
            }
            _ => return,
        }

        self.render_card();
        if let Some((card, panel)) = &mut self.card {
            // The user just clicked, so taking the keyboard here isn't stealing it.
            if card.page.takes_typing() {
                panel.activate();
            }
        }
    }

    fn answered(&mut self) {
        self.card = None;
        self.changed();
    }

    pub(super) fn finish(&mut self, id: u64, outcome: Outcome) {
        let now = win::now();
        let cheer = actions::complete(&mut self.state, id, outcome, now);
        self.changed();
        let in_the_way = self.card.as_ref().is_some_and(|(card, _)| !card.is_cheer());
        if outcome != Outcome::Done || !self.state.settings.mascot || in_the_way {
            return;
        }
        let Some(cheer) = cheer else { return };
        let page = if let Some(rank) = cheer.promoted {
            let level = stats::rank(stats::totals(&self.state, now).points).level;
            let line = if cheer.all_clear { "And all clear. Go graze." } else { "Your antlers are growing." };
            Page::Cheer { title: format!("New rank: {rank}"), line, mood: Mood::Grown(level) }
        } else if cheer.all_clear {
            Page::Cheer { title: "All clear".into(), line: "That was the last one. Go graze.", mood: Mood::Happy }
        } else if cheer.dreaded {
            let line = "That's the kind that usually waits.";
            Page::Cheer { title: "You did the hard one".into(), line, mood: Mood::Happy }
        } else if let Some(days) = cheer.streak.filter(|days| *days >= 2) {
            Page::Cheer { title: format!("{days} days running"), line: "Today didn't get away.", mood: Mood::Happy }
        } else {
            return;
        };
        self.open_card(Card::asked(page));
    }

    /// Close, Esc or Back. Closing a nudge is not answering it.
    fn dismiss(&mut self) {
        let Some((card, panel)) = &mut self.card else { return };
        if card.back() {
            return self.render_card();
        }
        if card.level == Level::Strip {
            card.fold();
            panel.relocate(&card.view(&self.state, win::now(), self.locale), Place::Edge);
            return;
        }
        self.retire();
        self.tick(false);
    }

    fn retire(&mut self) {
        let Some((card, _)) = self.card.take() else { return };
        match card.nudge {
            Some(nudge) => actions::ignored(&mut self.state, nudge, win::now()),
            None if !card.choices.is_empty() => actions::acknowledge(&mut self.state, win::now()),
            None => return,
        }
        self.save();
    }

    pub(super) fn age_card(&mut self, env: &Env, elapsed: u32, now: Stamp) {
        let Some((card, panel)) = &mut self.card else { return };
        if card.is_cheer() {
            card.seen = if panel.under_cursor() { 0 } else { card.seen + elapsed };
            let quoted = card.quote.is_some() && self.state.settings.quotes;
            if card.seen >= if quoted { CHEER_QUOTE_LIFETIME } else { CHEER_LIFETIME } {
                self.card = None;
            }
            return;
        }

        let focused = panel.is_foreground();
        if card.nudge.is_some() && !focused {
            let whisper = card.level == Level::Whisper;
            let must_hide =
                env.presenting || env.dnd || (env.fullscreen && !whisper) || after_hours(card, &self.state, now);
            let outgrown_whisper = whisper && card.folded && !env.fullscreen;
            if must_hide || outgrown_whisper {
                // Not the user's doing, so not counted as ignoring it.
                self.card = None;
                return;
            }
        }

        if focused || panel.under_cursor() {
            card.seen = 0;
        } else if !env.away && !env.locked && sense::idle_seconds() < LOOKING {
            card.seen += elapsed;
        }

        if card.seen < CARD_LIFETIME {
            if !card.folded && matches!(card.page, Page::Alarm(_)) {
                panel.set(&card.view(&self.state, now, self.locale)); // the countdown
            }
        } else if card.level != Level::Strip {
            self.retire();
        } else if card.folded {
            // A strip stays until answered.
            card.seen = 0;
        } else {
            card.fold();
            panel.relocate(&card.view(&self.state, now, self.locale), Place::Edge);
        }
    }

    pub(super) fn may_show(&self, nudge: Nudge) -> bool {
        let is_alarm = matches!(nudge, Nudge::Alarm(_));
        let busy_in_app = self.screen.as_ref().is_some_and(|(_, panel)| panel.is_foreground());
        if busy_in_app && !is_alarm {
            return false;
        }
        let Some((card, panel)) = &self.card else { return true };
        if card.is_cheer() {
            return true;
        }
        if panel.is_foreground() {
            // An alarm can't wait behind a card that was left open, but mustn't eat what's being typed.
            let typing = card.page.takes_typing() && sense::idle_seconds() < TYPING;
            if !is_alarm || typing {
                return false;
            }
        }
        let said_now = |since: Stamp| {
            nudge == Nudge::Choices
                && self
                    .state
                    .tasks
                    .iter()
                    .any(|t| t.now_pending && matches!(t.when, When::Now(at) if at >= since))
        };
        match card.nudge {
            None => is_alarm,
            // A "now" said since this came up gets onto it.
            Some(Nudge::Choices) if nudge == Nudge::Choices => said_now(card.opened),
            Some(current) if current == nudge => false,
            // An alarm replaces any other kind of nudge, and a stale alarm's strip. So does "now", for strips.
            Some(current) => nudge.outranks(current) || (card.is_strip() && (is_alarm || said_now(Stamp::MIN))),
        }
    }

    pub(super) fn show_nudge(&mut self, nudge: Nudge, level: Level, now: Stamp) {
        let mut choices = Vec::new();
        if nudge == Nudge::Choices {
            choices = pick::pick(&self.state, now, self.locale);
            if choices.is_empty() {
                return;
            }
            pick::mark_shown(&mut self.state, &choices, now);
            self.save();
        }
        if let Some((Some(stale @ Nudge::Alarm(_)), true)) =
            self.card.as_ref().map(|(card, _)| (card.nudge, card.nudge != Some(nudge)))
        {
            // Pushed aside, so it takes its turn again later.
            actions::ignored(&mut self.state, stale, now);
            self.save();
        }
        let chime = match nudge {
            Nudge::Alarm(id) => self.state.settings.sound && self.state.task(id).is_some_and(|t| t.must),
            Nudge::CheckIn(_) | Nudge::Choices => false,
        };
        self.open_card(Card::nudge(nudge, level, choices));
        if chime && level != Level::Whisper {
            // SAFETY: no preconditions.
            unsafe { MessageBeep(MB_ICONASTERISK) };
        }
    }
}

/// A preset button's time. `move_to` keeps events as events.
fn preset_timing(moves_deadline: bool, at: Stamp, hours: Hours) -> Timing {
    let end_of_day = moves_deadline && at == hours.end_of(hours.logical_day(at - 1));
    Timing { kind: Kind::By, when: if end_of_day { When::Date(at) } else { When::Exact(at) } }
}

/// Overdue is for moving or dropping; what can't fit in the time left has to get shorter.
pub(super) fn needs_shorter(state: &State, id: u64, now: Stamp) -> bool {
    state.task(id).and_then(|t| t.when.due()).is_some_and(|due| due > now)
        && pick::assess(state, now).needs_decision.contains(&id)
}

/// Flexible cards don't outlast active hours, unless they hold a "now".
fn after_hours(card: &Card, state: &State, now: Stamp) -> bool {
    if state.settings.hours.contains(now) {
        return false;
    }
    match card.nudge {
        Some(Nudge::Choices) => !card.choices.iter().any(|c| state.task(c.id).is_some_and(|t| t.is_now())),
        Some(Nudge::CheckIn(id)) => !state.task(id).is_some_and(|t| t.is_event()),
        Some(Nudge::Alarm(_)) | None => false,
    }
}
