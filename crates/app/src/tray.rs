//! Notification-area icon and its menu.

use crate::deer::{self, Mood};
use crate::win;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CALLBACK: u32 = WM_APP + 1;

#[derive(Debug, Clone, Copy)]
pub enum Command {
    WhatNow,
    Add,
    List,
    Stats,
    Settings,
    Quit,
}

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
    /// (mascot, attention)
    look: Option<(bool, bool)>,
    tip: String,
    added: bool,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Self {
        Self { hwnd, icon: null_mut(), look: None, tip: String::new(), added: false }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        // SAFETY: all-zero is valid for this structure.
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.hwnd;
        data.uID = 1;
        data
    }

    pub fn show(&mut self, mascot: bool, attention: bool, tip: &str) {
        let look_changed = self.look != Some((mascot, attention));
        if self.added && !look_changed && self.tip == tip {
            return;
        }
        let old_icon = self.icon;
        if look_changed {
            self.icon = make_icon(if mascot { Mood::Calm } else { Mood::Plain }, attention);
            self.look = Some((mascot, attention));
        }
        tip.clone_into(&mut self.tip);

        let mut data = self.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon = self.icon;
        win::copy_wide(&mut data.szTip, tip);
        // SAFETY: data is fully initialized, and the old icon is unused once replaced.
        unsafe {
            // An add can time out and still have worked, after which only a modify succeeds.
            let was_added = self.added;
            let modified = Shell_NotifyIconW(NIM_MODIFY, &data) != 0;
            // Fails while Explorer restarts; the next tick or TaskbarCreated retries.
            self.added = modified || Shell_NotifyIconW(NIM_ADD, &data) != 0;
            if self.added && (!modified || !was_added) {
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &data);
            }
            if look_changed && !old_icon.is_null() {
                DestroyIcon(old_icon);
            }
        }
    }

    pub fn taskbar_recreated(&mut self) {
        self.added = false;
    }

    pub fn balloon(&self, text: &str) {
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_WARNING;
        win::copy_wide(&mut data.szInfoTitle, "Remindeer");
        win::copy_wide(&mut data.szInfo, text);
        // SAFETY: data is fully initialized.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    pub fn menu(&self, x: i32, y: i32, hotkey: &str) -> Option<Command> {
        let items = [
            Some((Command::WhatNow, "What now?".to_owned())),
            Some((Command::Add, format!("Add task\t{hotkey}"))),
            Some((Command::List, "All tasks".to_owned())),
            Some((Command::Stats, "Stats".to_owned())),
            None,
            Some((Command::Settings, "Settings".to_owned())),
            Some((Command::Quit, "Quit".to_owned())),
        ];
        // SAFETY: the menu is destroyed before returning. SetForegroundWindow and the WM_NULL post
        // are what's documented for a tray menu to close when clicking elsewhere.
        let chosen = unsafe {
            let menu = CreatePopupMenu();
            for (i, item) in items.iter().enumerate() {
                match item {
                    Some((_, label)) => AppendMenuW(menu, MF_STRING, i + 1, win::wide(label).as_ptr()),
                    None => AppendMenuW(menu, MF_SEPARATOR, 0, null()),
                };
            }
            SetForegroundWindow(self.hwnd);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenu(menu, flags, x, y, 0, self.hwnd, null());
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            chosen
        };
        let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
        items.get(index)?.as_ref().map(|(command, _)| *command)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: removing an absent icon fails harmlessly.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data());
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}

fn make_icon(mood: Mood, attention: bool) -> HICON {
    // SAFETY: both bitmaps match their buffers, and CreateIconIndirect copies them.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let side = size as usize;
        let pixels = deer::render(side, mood, attention);
        let color = CreateBitmap(size, size, 1, 32, pixels.as_ptr().cast());
        let mask_bits = vec![0_u8; side.div_ceil(16) * 2 * side];
        let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr().cast());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}
