//! What the user is doing: away, fullscreen, presenting, Do Not Disturb.

use remindeer_core::engine::Env;
use std::ffi::c_void;
use std::mem::{size_of, transmute};
use std::ptr::null;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::*;

/// WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED. Windows has no documented way to read Do Not Disturb,
/// so this is best effort, and if it stops answering we carry on as if it were off.
const QUIET_HOURS_STATE: u64 = 0x0D83_063E_A3BF_1C75;

type QueryWnf =
    unsafe extern "system" fn(*const u64, *const c_void, *const c_void, *mut u32, *mut c_void, *mut u32) -> i32;

pub struct Sensor {
    query_wnf: Option<QueryWnf>,
}

impl Sensor {
    pub fn new() -> Self {
        let ntdll = crate::win::wide("ntdll.dll");
        // SAFETY: ntdll is always loaded, and this is the export's signature.
        let query_wnf = unsafe {
            GetProcAddress(GetModuleHandleW(ntdll.as_ptr()), c"NtQueryWnfStateData".as_ptr().cast())
                .map(|f| transmute::<unsafe extern "system" fn() -> isize, QueryWnf>(f))
        };
        Self { query_wnf }
    }

    fn do_not_disturb(&self) -> Option<bool> {
        let query = self.query_wnf?;
        let (mut stamp, mut value, mut size) = (0_u32, 0_u32, 4_u32);
        // SAFETY: the buffer is 4 bytes, as declared, and the optional arguments are null.
        let status =
            unsafe { query(&QUIET_HOURS_STATE, null(), null(), &mut stamp, (&raw mut value).cast(), &mut size) };
        (status == 0 && size == 4).then_some(value != 0)
    }

    pub fn sense(&self, away_after_minutes: u32, locked: bool) -> Env {
        let mut quns: QUERY_USER_NOTIFICATION_STATE = QUNS_ACCEPTS_NOTIFICATIONS;
        // SAFETY: valid out-pointer; on failure the default stays.
        unsafe { SHQueryUserNotificationState(&mut quns) };
        Env {
            away: idle_seconds() >= away_after_minutes * 60 || quns == QUNS_NOT_PRESENT,
            locked,
            fullscreen: matches!(quns, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_APP),
            presenting: quns == QUNS_PRESENTATION_MODE,
            dnd: quns == QUNS_QUIET_TIME || self.do_not_disturb().unwrap_or(false),
            ..Env::default()
        }
    }
}

pub fn idle_seconds() -> u32 {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: cbSize is set. The wrapping subtraction handles the 49-day tick rollover.
    unsafe {
        if GetLastInputInfo(&mut info) == 0 { 0 } else { GetTickCount().wrapping_sub(info.dwTime) / 1000 }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_windows_build_reports_do_not_disturb() {
        assert!(super::Sensor::new().do_not_disturb().is_some());
    }
}
