#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod deer;
mod events;
mod hotkey;
mod panel;
mod sense;
mod store;
mod theme;
mod tray;
mod ui;
mod views;
mod win;

use events::Event;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{NINF_KEY, NIN_SELECT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "RemindeerMain";
const SUMMON: u32 = WM_APP + 2;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn main() {
    let store = match store::Store::locate() {
        Ok(store) => store,
        Err(message) => return win::fatal(&message),
    };
    log_panics(store.dir.join("crash.log"));

    // One copy per data folder.
    let title = format!("Remindeer-{:016x}", fnv(&store.dir.to_string_lossy().to_lowercase()));
    // SAFETY: strings outlive their calls; the mutex is deliberately held for the life of the process.
    unsafe {
        let mutex = CreateMutexW(null(), 0, win::wide(&format!("Local\\{title}")).as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let running = FindWindowW(win::wide(CLASS).as_ptr(), win::wide(&title).as_ptr());
            if !running.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(running, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(running, SUMMON, 0, 0);
            }
            return;
        }
    }

    let loaded = match store.load() {
        Ok(loaded) => loaded,
        Err(message) => return win::fatal(&message),
    };
    panel::register();
    let Some(hwnd) = create_window(&title) else { return win::fatal("Windows wouldn't create a window.") };

    let mut app = app::App::start(hwnd, store, loaded);
    run(&mut app);
    app.shutdown();
    drop(app);
    // SAFETY: hwnd is ours, and nothing uses it any more.
    unsafe {
        WTSUnRegisterSessionNotification(hwnd);
        DestroyWindow(hwnd);
    }
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, b| (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// There is no console, so this is the only trace a crash leaves.
fn log_panics(path: std::path::PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::write(&path, format!("Remindeer {} crashed: {info}\n", env!("CARGO_PKG_VERSION")));
    }));
}

fn create_window(title: &str) -> Option<HWND> {
    let class = win::wide(CLASS);
    // Hidden but top-level: message-only windows don't get TaskbarCreated or power broadcasts.
    // SAFETY: strings outlive their calls and the procedure is static.
    unsafe {
        TASKBAR_CREATED.store(RegisterWindowMessageW(win::wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = win::instance();
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            win::wide(title).as_ptr(),
            WS_POPUP,
            0, 0, 0, 0,
            null_mut(), null_mut(), win::instance(), null(),
        );
        if hwnd.is_null() {
            return None;
        }
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        Some(hwnd)
    }
}

fn run(app: &mut app::App) {
    loop {
        while let Some(event) = events::pop() {
            app.handle(event);
        }
        // SAFETY: the standard message loop, with a valid MSG.
        unsafe {
            let mut msg: MSG = zeroed();
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            let root = GetAncestor(msg.hwnd, GA_ROOT);
            let is_panel = !root.is_null() && GetWindowLongPtrW(root, GWL_EXSTYLE) & WS_EX_CONTROLPARENT as isize != 0;
            if is_panel {
                if msg.message == WM_KEYDOWN
                    && shortcut(root, msg.hwnd, msg.wParam as u16, msg.lParam, app.is_card(root))
                {
                    continue;
                }
                if IsDialogMessageW(root, &msg) != 0 {
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Keys that IsDialogMessage doesn't handle the way we want.
fn shortcut(root: HWND, focus: HWND, key: u16, flags: LPARAM, card: bool) -> bool {
    let choosing = card && !win::has_class(focus, "edit");
    let held_down = flags & (1 << 30) != 0;
    let event = match key {
        VK_ESCAPE => Event::Escape(root),
        // Holding Enter must not answer whatever comes up next.
        VK_RETURN if held_down => return true,
        VK_RETURN if win::has_class(focus, "button") => {
            // SAFETY: BM_CLICK takes no pointers.
            unsafe { SendMessageW(focus, BM_CLICK, 0, 0) };
            return true;
        }
        VK_RETURN => Event::Enter(root),
        VK_1..=VK_3 if choosing => Event::Choose(root, usize::from(key - VK_1)),
        VK_UP if choosing => Event::Step(root, -1),
        VK_DOWN if choosing => Event::Step(root, 1),
        _ => return false,
    };
    events::push(root, event);
    true
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE || msg == WM_DESTROY {
        // Without this, a polite close would leave a process with no window and no tray icon.
        // SAFETY: no preconditions.
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    let event = match msg {
        WM_HOTKEY => Some(Event::Hotkey),
        WM_TIMER => Some(Event::Timer),
        SUMMON => Some(Event::Summoned),
        WM_TIMECHANGE | WM_POWERBROADCAST | WM_SETTINGCHANGE => Some(Event::Recheck),
        WM_WTSSESSION_CHANGE => match wp as u32 {
            WTS_SESSION_LOCK => Some(Event::Locked),
            WTS_SESSION_UNLOCK => Some(Event::Unlocked),
            _ => None,
        },
        tray::CALLBACK => match (lp & 0xFFFF) as u32 {
            // Version 4 packs the anchor point into wParam.
            WM_CONTEXTMENU => Some(Event::TrayMenu(i32::from(wp as u16 as i16), i32::from((wp >> 16) as u16 as i16))),
            code if code == NIN_SELECT || code == (NIN_SELECT | NINF_KEY) => Some(Event::TrayClick),
            _ => None,
        },
        _ if msg == TASKBAR_CREATED.load(Ordering::Relaxed) => Some(Event::TaskbarCreated),
        _ => None,
    };
    if let Some(event) = event {
        events::push(hwnd, event);
    }
    // SAFETY: forwarding exactly what we received.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
