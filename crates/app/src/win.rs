//! Small safe wrappers over the Win32 calls used in several places.

use remindeer_core::time::{self, Locale, Stamp};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SYSTEMTIME};
use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SSHORTDATE, LOCALE_STIMEFORMAT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::SystemServices::{
    HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn wide(text: &str) -> Vec<u16> {
    text.chars().filter(|c| *c != '\0').collect::<String>().encode_utf16().chain([0]).collect()
}

/// Copies into a fixed, NUL-terminated field without splitting a surrogate pair.
pub fn copy_wide(field: &mut [u16], text: &str) {
    let mut used = 0;
    for c in text.chars() {
        if used + c.len_utf16() >= field.len() {
            break;
        }
        used += c.encode_utf16(&mut field[used..]).len();
    }
    field[used] = 0;
}

pub fn instance() -> *mut core::ffi::c_void {
    // SAFETY: a null name returns this module's handle.
    unsafe { GetModuleHandleW(null()) }
}

/// Gives back what the heaps cache. After Stats that's about half a megabyte of the 5 MB budget.
pub fn release_memory() {
    let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    // SAFETY: the structure and its size match. A null heap means all of them.
    unsafe {
        HeapSetInformation(
            null_mut(),
            HeapOptimizeResources,
            (&raw const info).cast(),
            size_of::<HEAP_OPTIMIZE_RESOURCES_INFORMATION>(),
        )
    };
}

pub fn now() -> Stamp {
    // SAFETY: SYSTEMTIME is plain data that GetLocalTime fills in.
    let t = unsafe {
        let mut t: SYSTEMTIME = zeroed();
        GetLocalTime(&mut t);
        t
    };
    time::at(t.wYear.into(), t.wMonth.into(), t.wDay.into(), t.wHour.into(), t.wMinute.into()) + i64::from(t.wSecond)
}

fn locale_text(kind: u32) -> String {
    let mut buffer = [0_u16; 80];
    // SAFETY: the buffer and its length match. A null name means the user's locale.
    let len = unsafe { GetLocaleInfoEx(null(), kind, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..(len - 1).max(0) as usize])
}

pub fn locale() -> Locale {
    let date = locale_text(LOCALE_SSHORTDATE);
    Locale {
        day_first: matches!((date.find('d'), date.find('M')), (Some(d), Some(m)) if d < m),
        h24: locale_text(LOCALE_STIMEFORMAT).contains('H'),
    }
}

pub fn reg_dword(path: &str, name: &str) -> Option<u32> {
    let (mut value, mut size) = (0_u32, 4_u32);
    // SAFETY: the out-buffer is 4 bytes, as declared.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (status == 0).then_some(value)
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "Remindeer";

fn run_command() -> Option<String> {
    Some(format!("\"{}\"", std::env::current_exe().ok()?.to_str()?))
}

/// True only if the entry points at this exe.
pub fn starts_with_windows() -> bool {
    let mut buffer = [0_u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: size is the buffer's length in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(RUN_NAME).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let stored = String::from_utf16_lossy(&buffer);
    status == 0 && run_command().is_some_and(|c| stored.trim_end_matches('\0').eq_ignore_ascii_case(&c))
}

/// Only called when the user flips that setting.
pub fn set_starts_with_windows(on: bool) -> bool {
    let (key, name) = (wide(RUN_KEY), wide(RUN_NAME));
    // SAFETY: every string is NUL-terminated and the byte count includes the terminator.
    unsafe {
        if on {
            let Some(command) = run_command().map(|c| wide(&c)) else { return false };
            let bytes = (command.len() * 2) as u32;
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), bytes) == 0
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) == 0
        }
    }
}

pub fn fatal(message: &str) {
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(null_mut(), wide(message).as_ptr(), wide("Remindeer").as_ptr(), MB_OK | MB_ICONERROR);
    }
}

pub fn cursor() -> POINT {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: valid out-pointer.
    unsafe { GetCursorPos(&mut point) };
    point
}

pub fn contains(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

pub fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: valid out-pointer; a dead handle just fails.
    (unsafe { GetWindowRect(hwnd, &mut rect) } != 0).then_some(rect)
}

pub fn has_class(hwnd: HWND, name: &str) -> bool {
    let mut class = [0_u16; 32];
    // SAFETY: the buffer and its length match; a dead handle just fails.
    let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    String::from_utf16_lossy(&class[..len.max(0) as usize]).eq_ignore_ascii_case(name)
}

pub struct Monitor {
    pub work: RECT,
    pub dpi: u32,
}

pub fn monitor(handle: HMONITOR) -> Monitor {
    // SAFETY: cbSize is set, and the out-pointers are valid.
    unsafe {
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(handle, &mut info) == 0 {
            info.rcWork = RECT { left: 0, top: 0, right: 1280, bottom: 720 };
        }
        let (mut x, mut y) = (96, 96);
        if GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) != 0 {
            x = 96;
        }
        Monitor { work: info.rcWork, dpi: x }
    }
}
