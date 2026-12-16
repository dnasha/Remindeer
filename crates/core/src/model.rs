use crate::stats::{self, Credit, Record};
use crate::time::{Hours, Stamp, MIN};
use serde::{Deserialize, Serialize};

pub const FORMAT_VERSION: u32 = 1;
const FINISHED_KEPT: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Happens at that moment: an alarm, outside the ranking.
    At,
    /// Finish before that moment: competes for a slot.
    By,
}

/// A guess at how long a task takes, from its difficulty.
pub fn default_minutes(difficulty: u8) -> u32 {
    [5, 15, 30, 60, 120][usize::from(difficulty.clamp(1, 5) - 1)]
}

/// When a task is wanted. Fuzzy choices keep the word used along with the resolved window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Now(Stamp),
    Exact(Stamp),
    Date(Stamp),
    Today(Stamp),
    Tomorrow(Stamp),
    Week(Stamp),
    Soon,
    Someday,
}

impl When {
    /// `Now` has no deadline: it is top pressure from the moment it is set.
    pub fn due(self) -> Option<Stamp> {
        match self {
            Self::Exact(t) | Self::Date(t) | Self::Today(t) | Self::Tomorrow(t) | Self::Week(t) => Some(t),
            Self::Now(_) | Self::Soon | Self::Someday => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub kind: Kind,
    pub when: When,
    pub difficulty: u8,
    pub motivation: u8,
    pub minutes: Option<u32>,
    pub must: bool,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub first_step: String,
    pub created: Stamp,
    #[serde(default)]
    pub worked: u32,
    #[serde(default)]
    pub last_shown: Option<Stamp>,
    #[serde(default)]
    pub hidden_until: Option<Stamp>,
    /// Next alarm, for `Kind::At`.
    #[serde(default)]
    pub alarm: Option<Stamp>,
    #[serde(default)]
    pub deferrals: u8,
    #[serde(default)]
    pub ignored: u8,
    /// Said "now" and hasn't been put in front of the user since.
    #[serde(default)]
    pub now_pending: bool,
}

impl Task {
    pub fn estimate(&self) -> u32 {
        self.minutes.unwrap_or(default_minutes(self.difficulty))
    }

    pub fn remaining(&self) -> u32 {
        self.estimate().saturating_sub(self.worked).max(5)
    }

    pub fn remaining_secs(&self) -> i64 {
        i64::from(self.remaining()) * MIN
    }

    pub fn is_event(&self) -> bool {
        self.kind == Kind::At && self.when.due().is_some()
    }

    pub fn is_quick(&self) -> bool {
        self.remaining() <= 15
    }

    pub fn is_hard_or_dreaded(&self) -> bool {
        self.difficulty >= 4 || self.motivation <= 2
    }

    pub fn is_hidden(&self, now: Stamp) -> bool {
        self.hidden_until.is_some_and(|t| t > now)
    }

    pub fn is_now(&self) -> bool {
        matches!(self.when, When::Now(_))
    }

    /// Its snooze ran out and it hasn't been shown since.
    pub fn just_woke(&self, now: Stamp) -> bool {
        self.hidden_until.is_some_and(|t| t <= now)
    }

    /// 0..=1; high means a good warm-up.
    pub fn ease(&self) -> f32 {
        0.6 * (5.0 - f32::from(self.difficulty)) / 4.0 + 0.4 * (f32::from(self.motivation) - 1.0) / 4.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Done,
    Dropped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finished {
    pub task: Task,
    pub at: Stamp,
    pub outcome: Outcome,
    #[serde(default)]
    pub credit: Option<Credit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Focus {
    pub id: u64,
    #[serde(default)]
    pub started: Stamp,
    pub until: Stamp,
    pub minutes: u32,
    pub ignored: u8,
}

impl Focus {
    /// Check-ins are never set this far out, so further means the clock was moved back.
    const FURTHEST: i64 = 61 * MIN;

    pub fn is_due(&self, now: Stamp) -> bool {
        self.until <= now || self.until - now > Self::FURTHEST
    }
}

/// What the nudge engine has to remember across restarts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NudgeState {
    pub last: Option<Stamp>,
    pub retry_at: Option<Stamp>,
    pub quiet_until: Option<Stamp>,
    pub ignored: u8,
    pub captured_at: Option<Stamp>,
    pub screens: u32,
    pub focus: Option<Focus>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", from = "String")]
pub enum Mode {
    #[default]
    System,
    Dark,
    Light,
}

impl From<String> for Mode {
    /// A typo in a hand-edited file mustn't make the whole file unreadable.
    fn from(text: String) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "dark" => Self::Dark,
            "light" => Self::Light,
            _ => Self::System,
        }
    }
}

pub const ORANGE: u32 = 0xD99A62;

/// `#D99A62` or `D99A62`, as 0xRRGGBB.
pub fn parse_color(text: &str) -> Option<u32> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

pub fn color_text(rgb: u32) -> String {
    format!("#{rgb:06X}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hours: Hours,
    pub hotkey: String,
    pub mascot: bool,
    pub quotes: bool,
    pub sound: bool,
    pub away_after_minutes: u32,
    pub theme: Mode,
    /// `#RRGGBB`, to be editable by hand.
    pub accent: String,
}

impl Settings {
    pub fn accent_color(&self) -> u32 {
        parse_color(&self.accent).unwrap_or(ORANGE)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hours: Hours::default(),
            hotkey: "Ctrl+Alt+R".into(),
            mascot: true,
            quotes: true,
            sound: false,
            away_after_minutes: 5,
            theme: Mode::System,
            accent: color_text(ORANGE),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub next_id: u64,
    #[serde(default)]
    pub settings: Settings,
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub finished: Vec<Finished>,
    #[serde(default)]
    pub nudge: NudgeState,
    /// One record per active day, oldest first. Unlike `finished`, never trimmed.
    #[serde(default)]
    pub history: Vec<Record>,
    #[serde(default)]
    pub quote_next: u32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            next_id: 1,
            settings: Settings::default(),
            tasks: Vec::new(),
            finished: Vec::new(),
            nudge: NudgeState::default(),
            history: Vec::new(),
            quote_next: 0,
        }
    }
}

impl State {
    pub fn task(&self, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn task_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    pub(crate) fn trim_finished(&mut self) {
        let extra = self.finished.len().saturating_sub(FINISHED_KEPT);
        self.finished.drain(..extra);
    }

    /// The file is meant to be hand-editable, so repair anything out of range.
    pub fn sanitize(&mut self) {
        let hours = &mut self.settings.hours;
        if !(0..1440).contains(&hours.start) || !(0..=1440).contains(&hours.end) {
            *hours = Hours::default();
        }
        self.settings.away_after_minutes = self.settings.away_after_minutes.clamp(1, 1440);
        self.settings.accent = color_text(self.settings.accent_color());

        let focus = self.nudge.focus;
        for task in &mut self.tasks {
            task.difficulty = task.difficulty.clamp(1, 5);
            task.motivation = task.motivation.clamp(1, 5);
            task.minutes = task.minutes.map(|m| m.clamp(1, 6000));
            match task.when.due() {
                None => {
                    task.kind = Kind::By;
                    task.alarm = None;
                }
                Some(due) if task.kind == Kind::At && task.alarm.is_none() => {
                    if focus.is_none_or(|f| f.id != task.id) {
                        task.alarm = Some(due);
                    }
                }
                Some(_) => {}
            }
        }
        if focus.is_some_and(|f| self.task(f.id).is_none()) {
            self.nudge.focus = None;
        }

        // Duplicate or zero ids would make actions hit the wrong task.
        let mut next = self.tasks.iter().map(|t| t.id).chain(self.finished.iter().map(|f| f.task.id)).max().unwrap_or(0);
        let mut seen = std::collections::BTreeSet::from([0]);
        let all = self.tasks.iter_mut().chain(self.finished.iter_mut().map(|f| &mut f.task));
        for task in all {
            if !seen.insert(task.id) {
                next += 1;
                task.id = next;
            }
        }
        self.next_id = self.next_id.max(next + 1);
        self.trim_finished();

        // The lookups rely on days being in order and unique.
        self.history.retain(|r| r.day.abs() < 200_000); // a wild day would overflow the calendar math
        self.history.sort_by_key(|r| r.day);
        self.history.dedup_by_key(|r| r.day);
        if self.history.is_empty() {
            // Files from before there were stats still know their last finished tasks.
            let hours = self.settings.hours;
            for f in self.finished.iter_mut().filter(|f| f.outcome == Outcome::Done) {
                f.task.difficulty = f.task.difficulty.clamp(1, 5);
                f.credit = Some(stats::credit(&mut self.history, &f.task, hours.logical_day(f.at)));
            }
        }
    }
}
