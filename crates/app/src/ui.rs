//! What a window contains, in DIPs. Views build a `Spec`; `panel` turns it into native controls.

use crate::deer::Mood;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Title,
    Bold,
    Body,
    Small,
    Big,
    Quote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Line,
    Center,
    Wrap,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// The share that's filled, 0..=1.
    Ring(f32),
    Meter(f32),
    Bar(f32),
    /// `None` is a day still to come.
    Cell { level: Option<u8>, today: bool },
    Rule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Normal,
    Dim,
    Warn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Primary,
    Plain,
    /// Borderless.
    Quiet,
    /// Two lines: title and reason.
    Row,
    /// A chip, or one stop of a slider.
    Segment,
    /// A dot of this 0xRRGGBB, as the theme would show it.
    Swatch(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Title,
    When,
    Length,
    Why,
    Step,
    MoveTo,
    From,
    To,
    Hotkey,
    Away,
    Accent,
}

#[derive(Debug, Clone)]
pub enum Item<A> {
    Text { r: Rect, text: String, font: Font, ink: Ink, flow: Flow },
    Deer { r: Rect, mood: Mood },
    /// Part of a chart. `tip` shows while the pointer is on it.
    Mark { r: Rect, shape: Shape, tip: String },
    Button { r: Rect, text: String, sub: String, name: String, look: Look, on: bool, action: A },
    Edit { r: Rect, field: Field, initial: String, cue: String },
}

impl<A> Item<A> {
    pub fn rect(&self) -> Rect {
        match self {
            Self::Text { r, .. }
            | Self::Deer { r, .. }
            | Self::Mark { r, .. }
            | Self::Button { r, .. }
            | Self::Edit { r, .. } => *r,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Spec<A> {
    pub w: i32,
    pub h: i32,
    pub items: Vec<Item<A>>,
    pub focus: Option<Field>,
}

impl<A> Spec<A> {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, items: Vec::new(), focus: None }
    }

    pub fn text(&mut self, r: Rect, text: impl Into<String>, font: Font, ink: Ink) {
        self.items.push(Item::Text { r, text: text.into(), font, ink, flow: Flow::Line });
    }

    pub fn centered(&mut self, r: Rect, text: impl Into<String>, font: Font, ink: Ink) {
        self.items.push(Item::Text { r, text: text.into(), font, ink, flow: Flow::Center });
    }

    pub fn para(&mut self, r: Rect, text: impl Into<String>, font: Font, ink: Ink) {
        self.items.push(Item::Text { r, text: text.into(), font, ink, flow: Flow::Wrap });
    }

    pub fn mark(&mut self, r: Rect, shape: Shape, tip: impl Into<String>) {
        self.items.push(Item::Mark { r, shape, tip: tip.into() });
    }

    pub fn swatch(&mut self, r: Rect, rgb: u32, name: &str, on: bool, action: A) {
        let name = if on { format!("{name}, selected") } else { name.to_owned() };
        let look = Look::Swatch(rgb);
        self.items.push(Item::Button { r, text: String::new(), sub: String::new(), name, look, on, action });
    }

    pub fn deer(&mut self, r: Rect, mood: Mood) {
        self.items.push(Item::Deer { r, mood });
    }

    pub fn button(&mut self, r: Rect, text: impl Into<String>, look: Look, action: A) {
        let text = text.into();
        self.items.push(Item::Button { r, name: text.clone(), text, sub: String::new(), look, on: false, action });
    }

    /// A button that can be on; `name` is what screen readers announce.
    pub fn toggle(&mut self, r: Rect, text: impl Into<String>, name: &str, on: bool, action: A) {
        let name = if on { format!("{name}, selected") } else { name.to_owned() };
        self.items.push(Item::Button { r, text: text.into(), sub: String::new(), name, look: Look::Segment, on, action });
    }

    pub fn row(&mut self, r: Rect, text: &str, sub: &str, on: bool, action: A) {
        let name = format!("{text}, {sub}{}", if on { ", selected" } else { "" });
        self.items.push(Item::Button { r, text: text.into(), sub: sub.into(), name, look: Look::Row, on, action });
    }

    pub fn edit(&mut self, r: Rect, field: Field, initial: &str, cue: &str) {
        self.items.push(Item::Edit { r, field, initial: initial.into(), cue: cue.into() });
    }

    /// Close or Back, top right.
    pub fn corner(&mut self, text: &str, action: A) {
        let w = 60;
        self.button(rect(self.w - w - 8, 8, w, 28), text, Look::Quiet, action);
    }
}
