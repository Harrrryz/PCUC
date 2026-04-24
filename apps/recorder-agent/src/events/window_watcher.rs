use std::collections::BTreeSet;

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    UI::WindowsAndMessaging::{
        EnumWindows,
        GetForegroundWindow,
        GetWindowTextW,
        GetWindowThreadProcessId,
        IsWindowVisible,
    },
};

#[cfg(windows)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundWindowSnapshot {
    pub title: String,
    pub pid: Option<u32>,
}

#[cfg(not(windows))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundWindowSnapshot {
    pub title: String,
    pub pid: Option<u32>,
}

#[cfg(windows)]
pub fn current_foreground_window() -> ForegroundWindowSnapshot {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return ForegroundWindowSnapshot {
            title: "unknown".into(),
            pid: None,
        };
    }

    let mut buffer = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    let mut pid = 0_u32;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }

    ForegroundWindowSnapshot {
        title: String::from_utf16_lossy(&buffer[..len as usize]),
        pid: if pid == 0 { None } else { Some(pid) },
    }
}

#[cfg(windows)]
pub fn current_window_title() -> String {
    current_foreground_window().title
}

#[cfg(windows)]
pub fn visible_window_pids() -> Option<BTreeSet<u32>> {
    unsafe extern "system" fn collect_visible_window_pids(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return BOOL(1);
        }

        let mut pid = 0_u32;
        unsafe {
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }

        if pid != 0 {
            let visible_pids = unsafe { &mut *(lparam.0 as *mut BTreeSet<u32>) };
            visible_pids.insert(pid);
        }

        BOOL(1)
    }

    let mut visible_pids = BTreeSet::new();
    let callback_state = LPARAM((&mut visible_pids as *mut BTreeSet<u32>) as isize);

    if unsafe { EnumWindows(Some(collect_visible_window_pids), callback_state) }.is_err() {
        return None;
    }

    Some(visible_pids)
}

#[cfg(not(windows))]
pub fn current_foreground_window() -> ForegroundWindowSnapshot {
    ForegroundWindowSnapshot {
        title: "unsupported-non-windows".into(),
        pid: None,
    }
}

#[cfg(not(windows))]
pub fn current_window_title() -> String {
    current_foreground_window().title
}

#[cfg(not(windows))]
pub fn visible_window_pids() -> Option<BTreeSet<u32>> {
    None
}
