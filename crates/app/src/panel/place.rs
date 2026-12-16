//! Where panels go. Nudges hug edges and corners; only summoned windows get near the middle.

use crate::win::{self, Monitor};
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Bottom-right of the primary monitor.
    Corner,
    /// Top-right of the active window.
    NearActive,
    /// Bottom edge of the active monitor.
    Edge,
    /// Top-right, tiny.
    Whisper,
    /// Upper middle. Only for windows the user asked for.
    Summoned,
}

impl Place {
    pub fn monitor(self) -> HMONITOR {
        // SAFETY: these take values, or handles for which a null means "use the primary monitor".
        unsafe {
            match self {
                Self::Corner => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
                Self::Summoned => MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST),
                Self::NearActive | Self::Edge | Self::Whisper => {
                    MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY)
                }
            }
        }
    }

    pub fn origin(self, monitor: &Monitor, (w, h): (i32, i32), margin: i32) -> (i32, i32) {
        let work = monitor.work;
        let right = work.right - w - margin;
        let middle = work.left + (work.right - work.left - w) / 2;
        let origin = match self {
            Self::Corner => (right, work.bottom - h - margin),
            Self::Edge => (middle, work.bottom - h),
            Self::Whisper => (right, work.top + margin),
            Self::Summoned => (middle, work.top + (work.bottom - work.top - h) / 4),
            Self::NearActive => {
                // SAFETY: no preconditions.
                let active = unsafe { GetForegroundWindow() };
                match win::window_rect(active).filter(|r| r.right - r.left > w) {
                    // Clear of the title bar and its buttons.
                    Some(r) => (r.right - w - margin, r.top + 4 * margin),
                    None => (right, work.top + margin),
                }
            }
        };
        clamp(origin, (w, h), &work)
    }

    /// Grow or shrink away from whichever screen edge the panel hangs from.
    pub fn resized(self, old: &RECT, (w, h): (i32, i32), work: &RECT) -> (i32, i32) {
        let origin = match self {
            Self::Corner => (old.right - w, old.bottom - h),
            Self::Edge => ((old.left + old.right - w) / 2, old.bottom - h),
            Self::NearActive | Self::Whisper => (old.right - w, old.top),
            Self::Summoned => (old.left, old.top),
        };
        clamp(origin, (w, h), work)
    }
}

pub fn clamp((x, y): (i32, i32), (w, h): (i32, i32), work: &RECT) -> (i32, i32) {
    (x.min(work.right - w).max(work.left), y.min(work.bottom - h).max(work.top))
}

/// Nudged up or down so it doesn't appear under the pointer and catch a click.
pub fn avoid_pointer((x, y): (i32, i32), (w, h): (i32, i32), work: &RECT, margin: i32) -> (i32, i32) {
    let pointer = win::cursor();
    if !win::contains(&RECT { left: x, top: y, right: x + w, bottom: y + h }, pointer) {
        return (x, y);
    }
    let above = pointer.y - h - margin;
    let y = if above >= work.top { above } else { pointer.y + margin };
    clamp((x, y), (w, h), work)
}
