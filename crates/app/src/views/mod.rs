//! Each view is a plain value that builds a `Spec`; none of them touch Win32.

pub mod capture;
pub mod card;
pub mod list;
pub mod settings;
pub mod stats;

use crate::ui::{rect, Font, Ink, Rect};
use remindeer_core::actions::Pick;
use remindeer_core::model::{Kind, Mode};
use remindeer_core::quotes::Quote;
use remindeer_core::time::Stamp;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Close,
    Back,
    Expand,

    Select(usize),
    Doing(u64),
    Done(u64),
    NotNow(u64),
    Stuck(u64),
    GotIt(u64),
    KeepGoing(u64),
    Break(u64),
    TooBig(u64),
    DontWant(u64),
    ChooseTime(u64, Pick),
    UseTime(u64, Pick, Stamp),
    TypedTime(u64, Pick),
    StartStep(u64),
    TryFive(u64),
    Drop(u64),
    AddTask,
    Triage,

    Chip(&'static str),
    SetKind(Kind),
    Difficulty(u8),
    Motivation(u8),
    Must,
    SaveTask,

    Tab(bool),
    Page(usize),
    Row(u64),
    Edit(u64),
    Restore(u64),

    Stats,
    Year(i64),

    Theme(Mode),
    Accent(u32),
    Mascot,
    Quotes,
    Sound,
    Startup,
    SaveSettings,
}

pub type View = crate::ui::Spec<Action>;

const QUOTE_LINE: i32 = 19;
/// Where quotes are shown, for the test that they fit there.
#[cfg(test)]
pub const QUOTE_WIDTHS: [i32; 3] = [388, 532, 712];

pub fn quoted(quote: &Quote) -> String {
    format!("\u{201C}{}\u{201D}", quote.text)
}

/// Views can't measure text, so this errs on the roomy side. A test measures every quote with GDI.
pub fn quote_text_height(quote: &Quote, width: i32) -> i32 {
    let text_width = quoted(quote).chars().count() as i32 * 63 / 10;
    (text_width + width - 1) / width * QUOTE_LINE
}

pub fn quote_height(quote: &Quote, width: i32) -> i32 {
    quote_text_height(quote, width) + 30
}

pub fn add_quote(v: &mut View, r: Rect, quote: &Quote) {
    let height = quote_text_height(quote, r.w);
    v.para(rect(r.x, r.y, r.w, height), quoted(quote), Font::Quote, Ink::Normal);
    v.text(rect(r.x, r.y + height, r.w, 20), quote.credit(), Font::Small, Ink::Dim);
}
