//! Windows the user asked for: capture, the list, settings.

use super::cards::needs_shorter;
use super::App;
use crate::panel::{Manner, Panel, Place};
use crate::ui::Field;
use crate::views::capture::{Capture, Typed};
use crate::views::card::Page;
use crate::views::list::List;
use crate::views::settings::Form;
use crate::views::stats::Stats;
use crate::views::{Action, View};
use crate::{hotkey, win};
use remindeer_core::model::{self, Outcome, State};
use remindeer_core::parse::{self, Context};
use remindeer_core::time::Hours;
use remindeer_core::actions;

pub(super) enum Screen {
    Capture(Capture),
    List(List),
    Settings(Form),
    Stats(Stats),
}

impl Screen {
    fn view(&self, state: &State, cx: &Context) -> View {
        match self {
            Self::Capture(capture) => capture.view(cx),
            Self::List(list) => list.view(state, cx.now, cx.locale),
            Self::Settings(form) => form.view(cx.locale),
            Self::Stats(stats) => stats.view(state, cx.now, cx.locale),
        }
    }
}

impl App {
    pub(super) fn open_screen(&mut self, screen: Screen) {
        self.park(false);
        let manner = if matches!(screen, Screen::Capture(_)) { Manner::Focused } else { Manner::Window };
        let view = screen.view(&self.state, &self.cx());
        self.screen = Panel::open(&view, Place::Summoned, manner).map(|panel| (screen, panel));
    }

    pub(super) fn render_screen(&mut self) {
        let cx = self.cx();
        if let Some((screen, panel)) = &mut self.screen {
            panel.set(&screen.view(&self.state, &cx));
        }
    }

    pub(super) fn screen_dpi(&mut self, dpi: u32, suggested: [i32; 4]) {
        let cx = self.cx();
        if let Some((screen, panel)) = &mut self.screen {
            panel.dpi_changed(&screen.view(&self.state, &cx), dpi, suggested);
        }
    }

    pub(super) fn capture(&mut self) {
        // Pressing the hotkey again must not wipe what was typed.
        match &mut self.screen {
            Some((Screen::Capture(capture), panel)) if capture.editing.is_none() => panel.activate(),
            _ => {
                // An edit comes back afterwards, even one with no changes yet.
                self.park(true);
                let capture = match self.parked.iter().position(|c| c.editing.is_none()) {
                    Some(index) => self.parked.remove(index),
                    None => Capture::default(),
                };
                self.open_screen(Screen::Capture(capture));
            }
        }
    }

    pub(super) fn open_edit(&mut self, id: u64, shorten: bool) {
        self.park(false);
        let parked = self.parked.iter().position(|c| c.editing.as_ref().is_some_and(|(editing, _)| *editing == id));
        let mut capture = match (parked, self.state.task(id)) {
            (Some(index), Some(_)) => self.parked.remove(index),
            (None, Some(task)) => Capture::edit(task),
            (_, None) => return,
        };
        capture.shorten = shorten;
        self.open_screen(Screen::Capture(capture));
    }

    /// Takes the screen down, keeping anything typed for later.
    fn park(&mut self, even_unchanged: bool) {
        let Some((screen, panel)) = self.screen.take() else { return };
        if let Screen::Capture(mut capture) = screen {
            capture.typed = read_typed(&panel);
            if capture.has_input() || (even_unchanged && capture.editing.is_some()) {
                self.parked.push(capture);
            }
        }
    }

    /// False if there was no edit to go back to.
    fn resume_edit(&mut self) -> bool {
        self.parked.retain(|c| c.editing.as_ref().is_none_or(|(id, _)| self.state.task(*id).is_some()));
        let Some(index) = self.parked.iter().rposition(|c| c.editing.is_some()) else { return false };
        let capture = self.parked.remove(index);
        self.open_screen(Screen::Capture(capture));
        true
    }

    pub(super) fn open_settings(&mut self) {
        let form = Form {
            saved: self.state.settings.clone(),
            theme: self.state.settings.theme,
            accent: self.state.settings.accent.clone(),
            mascot: self.state.settings.mascot,
            quotes: self.state.settings.quotes,
            sound: self.state.settings.sound,
            startup: win::starts_with_windows(),
            error: String::new(),
            folder: self.store.dir.display().to_string(),
        };
        self.open_screen(Screen::Settings(form));
    }

    pub(super) fn screen_typed(&mut self) {
        match &mut self.screen {
            Some((Screen::Capture(capture), panel)) => capture.typed = read_typed(panel),
            Some((Screen::Settings(form), panel)) => {
                let accent = panel.value(Field::Accent);
                if form.accent == accent {
                    return;
                }
                form.accent = accent;
            }
            _ => return,
        }
        self.render_screen();
    }

    pub(super) fn screen_enter(&mut self) {
        match &self.screen {
            Some((Screen::Capture(capture), panel)) => {
                if capture.editing.is_none() && panel.value(Field::Title).is_empty() {
                    self.screen = None;
                    self.what_now();
                } else {
                    self.screen_action(Action::SaveTask);
                }
            }
            Some((Screen::Settings(_), _)) => self.screen_action(Action::SaveSettings),
            Some((Screen::List(_) | Screen::Stats(_), _)) | None => {}
        }
    }

    pub(super) fn screen_action(&mut self, action: Action) {
        if action == Action::Close {
            self.screen = None;
            self.tick(false);
            self.resume_edit();
            return;
        }
        match &self.screen {
            Some((Screen::Capture(_), _)) => self.capture_action(action),
            Some((Screen::List(_), _)) => self.list_action(action),
            Some((Screen::Settings(_), _)) => self.settings_action(action),
            Some((Screen::Stats(_), _)) => self.stats_action(action),
            None => {}
        }
    }

    fn stats_action(&mut self, action: Action) {
        let Some((Screen::Stats(stats), _)) = &mut self.screen else { return };
        let Action::Year(year) = action else { return };
        let current = remindeer_core::stats::year_of(self.state.settings.hours.logical_day(win::now()));
        stats.year = (year != current).then_some(year);
        self.render_screen();
    }

    fn capture_action(&mut self, action: Action) {
        let cx = self.cx();
        let Some((Screen::Capture(capture), panel)) = &mut self.screen else { return };
        match action {
            Action::Chip(word) => {
                panel.set_value(Field::When, word);
                word.clone_into(&mut capture.typed.when);
                capture.kind = None;
            }
            Action::SetKind(kind) => capture.kind = Some(kind),
            Action::Difficulty(value) => capture.difficulty = Some(value),
            Action::Motivation(value) => capture.motivation = Some(value),
            Action::Must => capture.must = Some(!capture.resolve(&cx).0.must),
            Action::SaveTask => {
                // Enter can arrive before the last keystroke's change event.
                capture.typed = read_typed(panel);
                let (draft, problem) = capture.resolve(&cx);
                if problem.is_some() {
                    return self.render_screen();
                }
                let editing = capture.editing.clone();
                self.screen = None;
                match &editing {
                    Some((id, original)) => actions::edit(&mut self.state, *id, original, draft, cx.now),
                    None => {
                        actions::add(&mut self.state, draft, cx.now);
                    }
                }
                // A "What now?" left open would be out of date.
                if self.card.as_ref().is_some_and(|(card, _)| card.nudge.is_none()) {
                    self.card = None;
                }
                self.changed();
                if !self.resume_edit() && editing.is_some() {
                    self.open_screen(Screen::List(List::default()));
                }
                return;
            }
            _ => return,
        }
        self.render_screen();
    }

    fn list_action(&mut self, action: Action) {
        let now = win::now();
        let Some((Screen::List(list), _)) = &mut self.screen else { return };
        match action {
            Action::Tab(finished) => *list = List { finished, ..List::default() },
            Action::Page(page) => *list = List { page, finished: list.finished, selected: None },
            Action::Row(id) => list.selected = if list.selected == Some(id) { None } else { Some(id) },
            Action::AddTask => return self.capture(),
            Action::Stats => {
                self.open_screen(Screen::Stats(Stats::default()));
                return self.tick(false); // starts its countdown
            }
            Action::Edit(id) => return self.open_edit(id, false),
            Action::Restore(id) => {
                list.selected = None;
                actions::restore(&mut self.state, id, now);
                return self.changed();
            }
            Action::ChooseTime(id, purpose) => return self.ask(Page::Times(id, purpose)),
            Action::TooBig(id) if needs_shorter(&self.state, id, now) => return self.open_edit(id, true),
            Action::TooBig(id) => return self.ask(Page::Step(id)),
            Action::Doing(id) => {
                self.screen = None;
                self.card = None;
                actions::start(&mut self.state, id, None, now);
                return self.changed();
            }
            Action::Done(id) => {
                list.selected = None;
                return self.finish(id, Outcome::Done);
            }
            Action::Drop(id) => {
                list.selected = None;
                return self.finish(id, Outcome::Dropped);
            }
            _ => return,
        }
        self.render_screen();
    }

    fn settings_action(&mut self, action: Action) {
        let Some((Screen::Settings(form), panel)) = &mut self.screen else { return };
        match action {
            Action::Theme(mode) => form.theme = mode,
            Action::Accent(rgb) => {
                form.accent = model::color_text(rgb);
                panel.set_value(Field::Accent, &form.accent);
            }
            Action::Mascot => form.mascot = !form.mascot,
            Action::Quotes => form.quotes = !form.quotes,
            Action::Sound => form.sound = !form.sound,
            Action::Startup => form.startup = !form.startup,
            Action::SaveSettings => {
                if let Err(problem) = self.save_settings() {
                    if let Some((Screen::Settings(form), _)) = &mut self.screen {
                        problem.clone_into(&mut form.error);
                    }
                } else {
                    self.screen = None;
                    self.changed();
                    self.resume_edit();
                    return;
                }
            }
            _ => return,
        }
        self.render_screen();
    }

    fn save_settings(&mut self) -> Result<(), &'static str> {
        let Some((Screen::Settings(form), panel)) = &self.screen else { return Ok(()) };
        let bad_hours = "Hours look like 9am, 22:00 or 10:30pm";
        let start = parse::parse_clock(&panel.value(Field::From)).ok_or(bad_hours)?;
        let end = parse::parse_closing(&panel.value(Field::To), start).ok_or(bad_hours)?;
        let away = panel
            .value(Field::Away)
            .parse::<u32>()
            .ok()
            .filter(|minutes| (1..=1440).contains(minutes))
            .ok_or("Away is a number of minutes, 1 to 1440")?;
        let key = panel.value(Field::Hotkey);
        hotkey::parse(&key).ok_or("A hotkey looks like Ctrl+Alt+R or Win+Shift+K")?;
        let accent = model::parse_color(&panel.value(Field::Accent)).ok_or("An accent color looks like #D99A62")?;
        let startup = form.startup;

        let mut settings = self.state.settings.clone();
        settings.theme = form.theme;
        settings.accent = model::color_text(accent);
        settings.quotes = form.quotes;
        settings.hours = Hours { start, end };
        settings.away_after_minutes = away;
        settings.mascot = form.mascot;
        settings.sound = form.sound;
        let key_changed = key != settings.hotkey;
        settings.hotkey = key;

        let old = std::mem::replace(&mut self.state.settings, settings);
        let registered = self.register_hotkey();
        let problem = if key_changed && !registered {
            Some("Another app already uses that hotkey")
        } else if startup != win::starts_with_windows() && !win::set_starts_with_windows(startup) {
            Some("Windows wouldn't allow changing startup")
        } else {
            None
        };
        if let Some(problem) = problem {
            self.state.settings = old;
            self.register_hotkey();
            return Err(problem);
        }
        Ok(())
    }
}

fn read_typed(panel: &Panel<Action>) -> Typed {
    Typed {
        title: panel.value(Field::Title),
        when: panel.value(Field::When),
        length: panel.value(Field::Length),
        why: panel.value(Field::Why),
    }
}
