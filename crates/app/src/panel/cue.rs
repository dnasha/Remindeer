//! Placeholders in the theme's color. Windows paints them dark grey, which disappears on a dark field.
//!
//! The native cue is still set, as that's what screen readers read.

use super::{draw, Canvas, Visual};
use std::cell::RefCell;
use std::mem::zeroed;
use std::ptr::null;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{EM_GETMARGINS, EM_SETCUEBANNER};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const ID: usize = 1;

pub(super) fn attach(edit: HWND) {
    // SAFETY: the procedure is static and detaches itself when the control goes.
    unsafe { SetWindowSubclass(edit, Some(proc), ID, 0) };
}

unsafe extern "system" fn proc(edit: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: the arguments are valid for `msg`, and are forwarded as they came.
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(edit, Some(proc), ID);
        }
        let result = DefSubclassProc(edit, msg, wp, lp);
        match msg {
            WM_PAINT if GetWindowTextLengthW(edit) == 0 => {
                let dc = GetDC(edit);
                paint(edit, dc);
                ReleaseDC(edit, dc);
            }
            WM_PRINTCLIENT if GetWindowTextLengthW(edit) == 0 => paint(edit, wp as HDC),
            // For these the control can draw the cue without a WM_PAINT.
            WM_SETFOCUS | WM_KILLFOCUS | EM_SETCUEBANNER => {
                InvalidateRect(edit, null(), 1);
            }
            _ => {}
        }
        result
    }
}

fn paint(edit: HWND, dc: HDC) {
    // SAFETY: the parent is a panel, whose user data is null or its live canvas, as in its procedure.
    // The borrow is shared and nothing here re-enters the panel.
    unsafe {
        let Some(canvas) = (GetWindowLongPtrW(GetParent(edit), GWLP_USERDATA) as *const RefCell<Canvas>)
            .as_ref()
            .and_then(|canvas| canvas.try_borrow().ok())
        else {
            return;
        };
        let found = canvas.visuals.iter().find_map(|visual| match visual {
            Visual::Edit { hwnd, cue, .. } if *hwnd == edit => Some(cue),
            _ => None,
        });
        let Some(cue) = found else { return };
        let margin = SendMessageW(edit, EM_GETMARGINS, 0, 0) & 0xFFFF;
        let font = SendMessageW(edit, WM_GETFONT, 0, 0) as HFONT;
        let mut r: RECT = zeroed();
        GetClientRect(edit, &mut r);
        HideCaret(edit);
        draw::fill(dc, &r, canvas.theme.field);
        r.left += margin as i32;
        draw::draw_text(dc, cue, r, font, canvas.theme.dim, DT_SINGLELINE);
        GdiFlush(); // as for buttons
        ShowCaret(edit);
    }
}
