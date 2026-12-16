//! Window procedures only queue events. The app handles them from the message loop, so nothing
//! that Win32 calls re-entrantly ever needs the app's state.

use std::cell::RefCell;
use std::collections::VecDeque;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_NULL};

#[derive(Debug, Clone, Copy)]
pub enum Event {
    Hotkey,
    Timer,
    /// Clock change, resume or settings change: look again.
    Recheck,
    Locked,
    Unlocked,
    TrayClick,
    TrayMenu(i32, i32),
    TaskbarCreated,
    /// Another copy was launched.
    Summoned,
    Click(HWND, u16),
    Changed(HWND),
    Enter(HWND),
    Escape(HWND),
    /// A number key picked that option.
    Choose(HWND, usize),
    /// Up or down.
    Step(HWND, isize),
    /// The new DPI, and the rectangle Windows suggests: left, top, right, bottom.
    Dpi(HWND, u32, [i32; 4]),
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

pub fn push(hwnd: HWND, event: Event) {
    QUEUE.with(|queue| queue.borrow_mut().push_back(event));
    // SAFETY: posting an empty message has no preconditions. It wakes GetMessage for events that
    // came from sent, rather than posted, messages.
    unsafe { PostMessageW(hwnd, WM_NULL, 0, 0) };
}

pub fn pop() -> Option<Event> {
    QUEUE.with(|queue| queue.borrow_mut().pop_front())
}
