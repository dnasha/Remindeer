use super::{Action, View};
use crate::ui::{rect, Field, Font, Ink, Look};
use remindeer_core::model::{self, Mode, Settings, ORANGE};
use remindeer_core::time::{Locale, MIN};

const W: i32 = 480;

pub const ACCENTS: [(&str, u32); 8] = [
    ("Orange", ORANGE),
    ("Gold", 0xD6B54C),
    ("Green", 0x7DB56A),
    ("Teal", 0x4FB3A9),
    ("Blue", 0x689FE0),
    ("Violet", 0xA287E0),
    ("Pink", 0xD97FAE),
    ("Red", 0xDE6B63),
];

#[derive(Debug, Clone)]
pub struct Form {
    pub saved: Settings,
    pub theme: Mode,
    /// As typed. Previewed whenever it's a color.
    pub accent: String,
    pub mascot: bool,
    pub quotes: bool,
    pub sound: bool,
    pub startup: bool,
    pub error: String,
    pub folder: String,
}

impl Form {
    pub fn view(&self, locale: Locale) -> View {
        let mut v = View::new(W, 584);
        v.text(rect(16, 12, 300, 28), "Settings", Font::Title, Ink::Normal);
        let left = 168;
        let wide = W - left - 16;
        for (y, text) in [
            (56, "Nudge between"),
            (98, "Capture hotkey"),
            (140, "Away after (minutes)"),
            (188, "Theme"),
            (228, "Accent"),
            (268, "Any color"),
            (320, "Deer mascot"),
            (360, "Quotes"),
            (400, "Must-do alarm sound"),
            (440, "Start with Windows"),
        ] {
            v.text(rect(16, y, left - 22, 32), text, Font::Small, Ink::Dim);
        }

        let hours = self.saved.hours;
        v.edit(rect(left, 56, 122, 32), Field::From, &locale.clock(hours.start * MIN), "9am");
        v.text(rect(left + 134, 56, 30, 32), "and", Font::Small, Ink::Dim);
        v.edit(rect(left + 174, 56, 122, 32), Field::To, &locale.clock(hours.end * MIN), "10pm");
        v.edit(rect(left, 98, wide, 32), Field::Hotkey, &self.saved.hotkey, "Ctrl+Alt+R");
        v.edit(rect(left, 140, 122, 32), Field::Away, &self.saved.away_after_minutes.to_string(), "5");

        for ((text, mode), i) in [("System", Mode::System), ("Dark", Mode::Dark), ("Light", Mode::Light)].into_iter().zip(0..) {
            let r = rect(left + i * (wide + 4) / 3, 188, (wide + 4) / 3 - 4, 32);
            v.toggle(r, text, &format!("Theme: {text}"), self.theme == mode, Action::Theme(mode));
        }
        let chosen = model::parse_color(&self.accent);
        for ((name, rgb), i) in ACCENTS.into_iter().zip(0..) {
            let r = rect(left + i * wide / 8, 227, wide / 8, 34);
            v.swatch(r, rgb, &format!("Accent: {name}"), chosen == Some(rgb), Action::Accent(rgb));
        }
        v.edit(rect(left, 268, 122, 32), Field::Accent, &self.accent, "#D99A62");
        v.text(rect(left + 134, 268, wide - 134, 32), "shade adjusts to stay readable", Font::Small, Ink::Dim);

        for (y, name, on, action) in [
            (320, "Deer mascot", self.mascot, Action::Mascot),
            (360, "Quotes", self.quotes, Action::Quotes),
            (400, "Must-do alarm sound", self.sound, Action::Sound),
            (440, "Start with Windows", self.startup, Action::Startup),
        ] {
            v.toggle(rect(left, y, 122, 32), if on { "On" } else { "Off" }, name, on, action);
        }

        v.text(rect(16, 480, W - 32, 22), format!("Data: {}", self.folder), Font::Small, Ink::Dim);
        v.text(rect(16, 504, W - 32, 22), self.error.as_str(), Font::Small, Ink::Warn);
        v.button(rect(W - 228, 532, 100, 34), "Cancel", Look::Plain, Action::Close);
        v.button(rect(W - 120, 532, 104, 34), "Save", Look::Primary, Action::SaveSettings);
        v.corner("Close", Action::Close);
        v
    }
}
