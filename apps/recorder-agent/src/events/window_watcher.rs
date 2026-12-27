use std::collections::BTreeSet;

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, HANDLE, HWND, LPARAM},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    System::StationsAndDesktops::{
        GetProcessWindowStation,
        GetUserObjectInformationW,
        UOI_FLAGS,
        USEROBJECTFLAGS,
    },
    UI::WindowsAndMessaging::{
        EnumWindows,
        GetForegroundWindow,
        GetWindowLongPtrW,
        GetWindowTextLengthW,
        GetWindowTextW,
        GetWindowThreadProcessId,
        IsWindowVisible,
        GWL_EXSTYLE,
        WS_EX_TOOLWINDOW,
    },
};

#[cfg(windows)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundWindowSnapshot {
    pub title: String,
    pub pid: Option<u32>,
    /// 隐藏窗口偶尔会抢到前台，用户并没有切换过去。
    pub is_app_window: bool,
}

#[cfg(not(windows))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundWindowSnapshot {
    pub title: String,
    pub pid: Option<u32>,
    /// 隐藏窗口偶尔会抢到前台，用户并没有切换过去。
    pub is_app_window: bool,
}

#[cfg(windows)]
pub fn current_foreground_window() -> ForegroundWindowSnapshot {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return ForegroundWindowSnapshot {
            title: "unknown".into(),
            pid: None,
            is_app_window: false,
        };
    }

    let is_app_window = unsafe { is_app_window(hwnd) };
    let mut buffer = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    let mut pid = 0_u32;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }

    ForegroundWindowSnapshot {
        title: String::from_utf16_lossy(&buffer[..len as usize]),
        pid: if pid == 0 { None } else { Some(pid) },
        is_app_window,
    }
}

#[cfg(windows)]
pub fn current_window_title() -> String {
    current_foreground_window().title
}

/// 当前进程能否看到用户桌面；通过 SSH 或服务启动时运行在没有桌面的后台会话里。
#[cfg(windows)]
pub fn has_interactive_desktop() -> bool {
    const WSF_VISIBLE: u32 = 1;

    let mut flags = USEROBJECTFLAGS::default();
    unsafe {
        GetProcessWindowStation().is_ok_and(|station| {
            GetUserObjectInformationW(
                HANDLE(station.0),
                UOI_FLAGS,
                Some((&mut flags as *mut USEROBJECTFLAGS).cast()),
                std::mem::size_of::<USEROBJECTFLAGS>() as u32,
                None,
            )
            .is_ok()
        }) && flags.dwFlags & WSF_VISIBLE != 0
    }
}

#[cfg(not(windows))]
pub fn has_interactive_desktop() -> bool {
    false
}

/// 排除没有标题、被系统隐藏的窗口和悬浮工具窗口，只保留用户能看到的软件窗口。
#[cfg(windows)]
unsafe fn is_app_window(hwnd: HWND) -> bool {
    if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
        return false;
    }
    if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW.0 as isize != 0 {
        return false;
    }

    let mut cloaked = 0_u32;
    let result = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        (&mut cloaked as *mut u32).cast(),
        std::mem::size_of::<u32>() as u32,
    );
    result.is_err() || cloaked == 0
}

/// 看不到桌面时返回 `None`，表示未知，而不是“没有窗口”。
#[cfg(windows)]
pub fn visible_window_pids() -> Option<BTreeSet<u32>> {
    if !has_interactive_desktop() {
        return None;
    }

    unsafe extern "system" fn collect_visible_window_pids(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !unsafe { is_app_window(hwnd) } {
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
        is_app_window: false,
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
