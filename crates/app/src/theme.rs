//! Colors: the chosen mode and accent, adjusted until they are readable.

use remindeer_core::model::{Mode, ORANGE};
use std::cell::Cell;
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::COLORREF;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};

/// Enough for text, as the accent is also a button face.
const READABLE: f32 = 4.5;
/// The faintest activity tile must still stand out from the window.
const FAINTEST: f32 = 2.05;

thread_local! {
    static CHOICE: Cell<(Mode, u32)> = const { Cell::new((Mode::System, ORANGE)) };
}

/// True if that's a change.
pub fn set(mode: Mode, accent: u32) -> bool {
    CHOICE.replace((mode, accent)) != (mode, accent)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub bg: COLORREF,
    pub field: COLORREF,
    pub line: COLORREF,
    pub text: COLORREF,
    pub dim: COLORREF,
    pub accent: COLORREF,
    pub on_accent: COLORREF,
    pub selected: COLORREF,
    pub on_selected: COLORREF,
    pub warn: COLORREF,
    /// The unfilled part of a ring or meter.
    pub track: COLORREF,
    /// A past day with nothing done.
    pub empty: COLORREF,
    /// Activity, least to most.
    pub ramp: [COLORREF; 4],
    dark: bool,
}

/// 0xRRGGBB to COLORREF's 0xBBGGRR, and back.
pub const fn hex(rgb: u32) -> COLORREF {
    (rgb >> 16) | (rgb & 0xFF00) | ((rgb & 0xFF) << 16)
}

/// As 0xRRGGBB, like everything in here until it becomes a `Theme`.
struct Base {
    bg: u32,
    field: u32,
    line: u32,
    text: u32,
    dim: u32,
    warn: u32,
    /// For the default orange, picked by eye.
    accent: u32,
    on_accent: u32,
    selected: u32,
}

const DARK: Base = Base {
    bg: 0x21201E,
    field: 0x2C2A28,
    line: 0x45413D,
    text: 0xF1EDE8,
    dim: 0xAAA298,
    warn: 0xF08C7E,
    accent: ORANGE,
    on_accent: 0x24170D,
    selected: 0x43352A,
};

const LIGHT: Base = Base {
    bg: 0xFAF8F5,
    field: 0xFFFFFF,
    line: 0xD9D2C9,
    text: 0x292521,
    dim: 0x6B635B,
    warn: 0xB23A2C,
    accent: 0x995A2B,
    on_accent: 0xFFFFFF,
    selected: 0xF1E2D3,
};

pub fn mix(from: u32, to: u32, amount: f32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |out, shift| {
        let (a, b) = (((from >> shift) & 0xFF) as f32, ((to >> shift) & 0xFF) as f32);
        out | ((a + (b - a) * amount).round() as u32) << shift
    })
}

fn luminance(rgb: u32) -> f32 {
    let linear = |shift: u32| {
        let c = ((rgb >> shift) & 0xFF) as f32 / 255.0;
        if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
}

fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The smallest step from `from` toward `to` with that much contrast against `bg`.
fn until(from: u32, to: u32, bg: u32, wanted: f32) -> (f32, u32) {
    (0..=100)
        .map(|step| step as f32 / 100.0)
        .map(|amount| (amount, mix(from, to, amount)))
        .find(|(_, color)| contrast(*color, bg) >= wanted)
        .unwrap_or((1.0, to))
}

fn accent_shown(raw: u32, dark: bool) -> u32 {
    let (base, toward) = if dark { (&DARK, 0xFFFFFF) } else { (&LIGHT, 0) };
    if raw == ORANGE { base.accent } else { until(raw, toward, base.bg, READABLE).1 }
}

fn derive(raw: u32, dark: bool) -> Theme {
    let base = if dark { &DARK } else { &LIGHT };
    let accent = accent_shown(raw, dark);
    let (on_accent, selected) = if raw == ORANGE {
        (base.on_accent, base.selected)
    } else if dark {
        (mix(accent, 0, 0.88), mix(base.bg, accent, 0.18))
    } else {
        (0xFFFFFF, mix(base.bg, accent, 0.14))
    };
    let faintest = until(base.bg, accent, base.bg, FAINTEST).0;
    Theme {
        bg: hex(base.bg),
        field: hex(base.field),
        line: hex(base.line),
        text: hex(base.text),
        dim: hex(base.dim),
        accent: hex(accent),
        on_accent: hex(on_accent),
        selected: hex(selected),
        on_selected: hex(base.text),
        warn: hex(base.warn),
        track: hex(mix(base.bg, accent, 0.22)),
        empty: hex(mix(base.bg, base.text, 0.10)),
        ramp: [0.0, 1.0, 2.0, 3.0].map(|step| hex(mix(base.bg, accent, faintest + (1.0 - faintest) * step / 3.0))),
        dark,
    }
}

impl Theme {
    pub fn current() -> Self {
        if high_contrast() {
            return Self::system_colors();
        }
        let (mode, accent) = CHOICE.get();
        let dark = match mode {
            Mode::Dark => true,
            Mode::Light => false,
            Mode::System => {
                let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
                crate::win::reg_dword(key, "AppsUseLightTheme") == Some(0)
            }
        };
        derive(accent, dark)
    }

    fn system_colors() -> Self {
        // SAFETY: GetSysColor takes no pointers.
        let color = |index| unsafe { GetSysColor(index) };
        let (bg, text, accent) = (color(COLOR_WINDOW), color(COLOR_WINDOWTEXT), color(COLOR_HIGHLIGHT));
        Self {
            bg,
            field: bg,
            line: text,
            text,
            dim: text,
            accent,
            on_accent: color(COLOR_HIGHLIGHTTEXT),
            selected: accent,
            on_selected: color(COLOR_HIGHLIGHTTEXT),
            warn: text,
            track: mix(bg, text, 0.3),
            empty: mix(bg, text, 0.2),
            ramp: [0.4, 0.6, 0.8, 1.0].map(|amount| mix(bg, accent, amount)),
            dark: luminance(hex(bg)) < 0.2,
        }
    }

    /// An accent as this theme would show it.
    pub fn swatch(&self, raw: u32) -> COLORREF {
        hex(accent_shown(raw, self.dark))
    }
}

fn high_contrast() -> bool {
    // SAFETY: cbSize is set and matches the structure passed.
    unsafe {
        let mut info: HIGHCONTRASTW = zeroed();
        info.cbSize = size_of::<HIGHCONTRASTW>() as u32;
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, info.cbSize, (&raw mut info).cast(), 0) != 0
            && info.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_accent_is_readable_in_both_modes() {
        let steps = [0_u32, 51, 102, 153, 204, 255];
        for dark in [true, false] {
            for (r, g, b) in steps.iter().flat_map(|r| steps.iter().flat_map(move |g| steps.map(|b| (*r, *g, b)))) {
                let raw = r << 16 | g << 8 | b;
                let t = derive(raw, dark);
                let against = |a, b| contrast(hex(a), hex(b));
                assert!(against(t.accent, t.bg) >= READABLE, "{raw:06X} on the background, dark {dark}");
                assert!(against(t.on_accent, t.accent) >= READABLE, "{raw:06X} button text, dark {dark}");
                assert!(against(t.on_selected, t.selected) >= READABLE, "{raw:06X} selected row, dark {dark}");
                assert!(against(t.ramp[0], t.bg) >= 2.0, "{raw:06X} faintest tile, dark {dark}");
                assert!(t.ramp.windows(2).all(|w| against(w[1], t.bg) > against(w[0], t.bg)), "{raw:06X} ramp order");
            }
        }
    }

    #[test]
    fn the_default_keeps_its_look() {
        for (dark, accent, on, selected) in [(true, 0xD99A62, 0x24170D, 0x43352A), (false, 0x995A2B, 0xFFFFFF, 0xF1E2D3)] {
            let t = derive(ORANGE, dark);
            assert_eq!((hex(t.accent), hex(t.on_accent), hex(t.selected)), (accent, on, selected));
        }
    }

    /// For checking with an external palette validator: cargo test -- --ignored --nocapture
    #[test]
    #[ignore = "prints the ramps"]
    fn ramp_report() {
        for (name, raw) in crate::views::settings::ACCENTS {
            for dark in [true, false] {
                let t = derive(raw, dark);
                let ramp: Vec<String> = t.ramp.iter().map(|c| format!("#{:06X}", hex(*c))).collect();
                println!("RAMP {} {} #{:06X} {}", name, if dark { "dark" } else { "light" }, hex(t.bg), ramp.join(","));
            }
        }
    }
}
