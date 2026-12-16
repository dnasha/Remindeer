//! Owns the state and the windows, and connects events to the core.

mod cards;
mod screens;

use crate::events::Event;
use crate::panel::Panel;
use crate::sense::Sensor;
use crate::store::{Loaded, Store};
use crate::tray::{Command, Tray};
use crate::views::capture::Capture;
use crate::views::card::Card;
use crate::views::list::List;
use crate::views::stats::Stats;
use crate::views::Action;
use crate::{hotkey, theme, win};
use remindeer_core::engine::{self, Env};
use remindeer_core::model::{self, State};
use remindeer_core::parse::Context;
use remindeer_core::time::{Locale, Stamp, MIN};
use screens::Screen;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, PostQuitMessage, SetTimer};

const TIMER: usize = 1;
const HOTKEY: i32 = 1;
/// How often to look while a card is up.
const CARD_TICK: i64 = 5;
const SAVE_RETRY: i64 = 15;

pub struct App {
    hwnd: HWND,
    state: State,
    store: Store,
    tray: Tray,
    sensor: Sensor,
    locale: Locale,
    locked: bool,
    last_env: Env,
    last_tick: Stamp,
    card: Option<(Card, Panel<Action>)>,
    screen: Option<(Screen, Panel<Action>)>,
    /// Captures and edits that were interrupted by another window.
    parked: Vec<Capture>,
    save_failed: bool,
}

impl App {
    pub fn start(hwnd: HWND, store: Store, loaded: Loaded) -> Self {
        let (state, fresh, notice) = match loaded {
            Loaded::Fresh(state) => (state, true, None),
            Loaded::Ok(state) => (state, false, None),
            Loaded::Recovered(state, notice) => (state, false, Some(notice)),
        };
        let mut app = Self {
            hwnd,
            state,
            store,
            tray: Tray::new(hwnd),
            sensor: Sensor::new(),
            locale: win::locale(),
            locked: false,
            last_env: Env::default(),
            last_tick: win::now(),
            card: None,
            screen: None,
            parked: Vec::new(),
            save_failed: false,
        };
        app.sync_theme();
        app.tray.show(app.state.settings.mascot, false, "Remindeer");
        let has_hotkey = app.register_hotkey();
        if let Some(notice) = notice {
            app.save();
            app.tray.balloon(&notice);
        } else if !has_hotkey {
            let key = &app.state.settings.hotkey;
            app.tray.balloon(&format!("{key} isn't available. Pick another hotkey in Settings."));
        }
        if fresh {
            app.save();
            // Otherwise the first launch looks like nothing happened.
            app.capture();
        }
        app.tick(false);
        app
    }

    fn register_hotkey(&self) -> bool {
        // SAFETY: hwnd is our window on this thread.
        unsafe {
            UnregisterHotKey(self.hwnd, HOTKEY);
            hotkey::parse(&self.state.settings.hotkey)
                .is_some_and(|(modifiers, key)| RegisterHotKey(self.hwnd, HOTKEY, modifiers, key) != 0)
        }
    }

    fn cx(&self) -> Context {
        Context { now: win::now(), hours: self.state.settings.hours, locale: self.locale }
    }

    fn save(&mut self) {
        match self.store.save(&self.state) {
            Ok(()) => self.save_failed = false,
            Err(message) => {
                if !std::mem::replace(&mut self.save_failed, true) {
                    self.tray.balloon(&message);
                }
            }
        }
    }

    pub fn shutdown(&mut self) {
        if self.save_failed
            && let Err(message) = self.store.save(&self.state) {
                win::fatal(&format!("{message}\n\nChanges since the last successful save are lost."));
            }
    }

    /// After any change to the tasks.
    fn changed(&mut self) {
        self.save();
        if let Some((card, _)) = &mut self.card
            && !card.prune(&self.state, win::now()) {
                self.card = None;
            }
        self.render_card();
        if matches!(self.screen, Some((Screen::List(_) | Screen::Stats(_), _))) {
            self.render_screen();
        }
        self.tick(false);
    }

    /// Settings previews its choice. Run after every event, so no way out of Settings can leave that behind.
    fn sync_theme(&mut self) {
        let saved = &self.state.settings;
        let (mode, accent) = match &self.screen {
            Some((Screen::Settings(form), _)) => {
                (form.theme, model::parse_color(&form.accent).unwrap_or_else(|| saved.accent_color()))
            }
            _ => (saved.theme, saved.accent_color()),
        };
        if theme::set(mode, accent) {
            self.retheme();
        }
    }

    fn retheme(&mut self) {
        if let Some((_, panel)) = &mut self.card {
            panel.retheme();
        }
        if let Some((_, panel)) = &mut self.screen {
            panel.retheme();
        }
    }

    pub fn handle(&mut self, event: Event) {
        let had_window = self.has_window();
        match event {
            Event::Hotkey | Event::Summoned => self.capture(),
            Event::Timer => self.tick(false),
            Event::Recheck => {
                self.locale = win::locale();
                self.retheme();
                self.tick(false);
            }
            Event::Locked => {
                self.locked = true;
                self.tick(false);
            }
            Event::Unlocked => {
                self.locked = false;
                self.tick(true);
            }
            Event::TaskbarCreated => {
                self.tray.taskbar_recreated();
                self.tick(false);
            }
            Event::TrayClick => self.what_now(),
            Event::TrayMenu(x, y) => self.menu(x, y),
            Event::Click(hwnd, id) => {
                if self.is_card(hwnd) {
                    if let Some(action) = self.card.as_ref().and_then(|(_, panel)| panel.action(id)) {
                        self.card_action(action);
                    }
                } else if self.is_screen(hwnd)
                    && let Some(action) = self.screen.as_ref().and_then(|(_, panel)| panel.action(id)) {
                        self.screen_action(action);
                    }
            }
            Event::Changed(hwnd) => {
                if self.is_screen(hwnd) {
                    self.screen_typed();
                } else if self.is_card(hwnd)
                    && let Some((card, _)) = &mut self.card {
                        card.seen = 0;
                    }
            }
            Event::Enter(hwnd) => {
                if self.is_screen(hwnd) {
                    self.screen_enter();
                } else if self.is_card(hwnd) {
                    self.card_enter();
                }
            }
            Event::Escape(hwnd) => {
                if self.is_screen(hwnd) {
                    self.screen_action(Action::Close);
                } else if self.is_card(hwnd) {
                    self.card_action(Action::Back);
                }
            }
            Event::Choose(hwnd, index) => {
                if self.is_card(hwnd) {
                    self.card_action(Action::Select(index));
                }
            }
            Event::Step(hwnd, delta) => {
                if self.is_card(hwnd) {
                    self.card_step(delta);
                }
            }
            Event::Dpi(hwnd, dpi, suggested) => {
                if self.is_screen(hwnd) {
                    self.screen_dpi(dpi, suggested);
                } else if self.is_card(hwnd) {
                    self.card_dpi(dpi, suggested);
                }
            }
        }
        self.sync_theme();
        if had_window && !self.has_window() {
            win::release_memory();
        }
    }

    fn has_window(&self) -> bool {
        self.card.is_some() || self.screen.is_some()
    }

    pub fn is_card(&self, hwnd: HWND) -> bool {
        self.card.as_ref().is_some_and(|(_, panel)| panel.hwnd == hwnd)
    }

    fn is_screen(&self, hwnd: HWND) -> bool {
        self.screen.as_ref().is_some_and(|(_, panel)| panel.hwnd == hwnd)
    }

    fn menu(&mut self, x: i32, y: i32) {
        match self.tray.menu(x, y, &self.state.settings.hotkey) {
            Some(Command::WhatNow) => self.what_now(),
            Some(Command::Add) => self.capture(),
            Some(Command::List) => self.open_screen(Screen::List(List::default())),
            Some(Command::Stats) => {
                self.open_screen(Screen::Stats(Stats::default()));
                self.tick(false);
            }
            Some(Command::Settings) => self.open_settings(),
            // SAFETY: no preconditions. Every change is already saved.
            Some(Command::Quit) => unsafe { PostQuitMessage(0) },
            None => {}
        }
    }

    fn schedule(&self, seconds: i64) {
        // SAFETY: hwnd is ours; setting the same id replaces the timer.
        unsafe { SetTimer(self.hwnd, TIMER, (seconds.clamp(1, 3600) * 1000) as u32, None) };
    }

    fn tick(&mut self, unlocked: bool) {
        let now = win::now();
        let mut env = self.sensor.sense(self.state.settings.away_after_minutes, self.locked);
        let was = self.last_env;
        let slept = now - self.last_tick > 10 * MIN && !self.state.tasks.is_empty();
        env.at_break = unlocked || slept || (was.away && !env.away) || (was.fullscreen && !env.fullscreen);
        let elapsed = (now - self.last_tick).clamp(0, CARD_TICK * 3) as u32;
        self.last_env = env;
        self.last_tick = now;

        if self.save_failed {
            self.save();
        }
        self.age_card(&env, elapsed, now);
        env.showing = self.card.as_ref().and_then(|(card, _)| card.nudge);
        // Only decide after aging: a card that just timed out changes the answer.
        let decision = engine::tick(&self.state, now, &env);
        if let Some((nudge, level)) = decision.show
            && self.may_show(nudge) {
                self.show_nudge(nudge, level, now);
            }
        self.update_tray(decision.attention, now);
        let counting_down = matches!(self.screen, Some((Screen::Stats(_), _)));
        if counting_down {
            self.render_screen();
        }

        // A strip that's just sitting there doesn't need the faster tick.
        let wait = match &self.card {
            Some((card, _)) if card.is_strip() => Some(decision.wake_in.unwrap_or(60)),
            Some(_) => Some(decision.wake_in.unwrap_or(CARD_TICK).min(CARD_TICK)),
            None => decision.wake_in,
        };
        let next_minute = MIN - now.rem_euclid(MIN);
        let wait = if counting_down { Some(wait.map_or(next_minute, |s| s.min(next_minute))) } else { wait };
        let wait = if self.save_failed { Some(wait.map_or(SAVE_RETRY, |s| s.min(SAVE_RETRY))) } else { wait };
        match wait {
            Some(seconds) => self.schedule(seconds),
            // SAFETY: killing an absent timer is harmless.
            None => unsafe {
                KillTimer(self.hwnd, TIMER);
            },
        }
    }

    fn update_tray(&mut self, attention: bool, now: Stamp) {
        let focus = self.state.nudge.focus.and_then(|f| self.state.task(f.id));
        let next_event = self
            .state
            .tasks
            .iter()
            .filter(|t| t.is_event())
            .filter_map(|t| t.when.due().filter(|due| *due > now).map(|due| (due, t)))
            .min_by_key(|(due, _)| *due);
        let tip = match (focus, next_event, self.state.tasks.len()) {
            (Some(task), _, _) => format!("Remindeer: doing {}", task.title),
            (None, Some((due, task)), _) => format!("Remindeer: {} {}", self.locale.moment(due, now), task.title),
            (None, None, 0) => "Remindeer: all clear".to_owned(),
            (None, None, 1) => "Remindeer: 1 task".to_owned(),
            (None, None, n) => format!("Remindeer: {n} tasks"),
        };
        self.tray.show(self.state.settings.mascot, attention, &tip);
    }
}
