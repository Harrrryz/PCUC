//! 图标要有一个窗口来接收点击，所以单独开一个线程处理消息。

use std::{
    cell::RefCell,
    ffi::c_void,
    path::Path,
    process::Command,
    sync::{mpsc, Arc, Mutex},
    thread::JoinHandle,
};

use anyhow::Context;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{CreateBitmap, DeleteObject},
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
        },
        UI::{
            HiDpi::{
                GetDpiForWindow, GetSystemMetricsForDpi, SetThreadDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW},
            WindowsAndMessaging::{
                ChangeWindowMessageFilterEx, CreateIconIndirect, CreateWindowExW, DefWindowProcW, DestroyIcon,
                DestroyWindow, DispatchMessageW, EnumWindows, FindWindowW, GetMessageW, GetWindowThreadProcessId, IsIconic,
                IsWindowVisible, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
                SetForegroundWindow, ShowWindow, HICON, ICONINFO, MSG, MSGFLT_ALLOW, SM_CXSMICON, SW_RESTORE, WM_APP,
                WM_CLOSE, WM_DESTROY, WM_LBUTTONUP, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSW, WS_OVERLAPPED,
            },
        },
    },
};

use super::{icon::draw_text, TaskbarItem, TaskbarView, Tone};
use crate::{events::process_scan::query_exe_path, support::logging::log_warn};

const UPDATE_MESSAGE: u32 = WM_APP + 1;
const ICON_MESSAGE: u32 = WM_APP + 2;
const APP_EXE: &str = "PCUC.exe";

pub struct Taskbar {
    view: Arc<Mutex<TaskbarView>>,
    window: isize,
    thread: Option<JoinHandle<()>>,
}

impl Taskbar {
    pub fn start(api_port: u16) -> anyhow::Result<Self> {
        let view = Arc::new(Mutex::new(TaskbarView::default()));
        let (window_tx, window_rx) = mpsc::channel();
        let shared = view.clone();
        let thread = std::thread::spawn(move || run_window(shared, api_port, &window_tx));
        let window = window_rx.recv().context("the taskbar thread ended early")??;
        Ok(Self { view, window, thread: Some(thread) })
    }

    pub fn show(&mut self, view: TaskbarView) {
        let mut current = self.view.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = view;
        drop(current);
        self.post(UPDATE_MESSAGE);
    }

    fn post(&self, message: u32) {
        let _ = unsafe { PostMessageW(HWND(self.window as *mut c_void), message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Taskbar {
    /// 不主动移除的话，图标会留到鼠标经过时才消失。
    fn drop(&mut self) {
        self.post(WM_CLOSE);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Shown {
    text: String,
    color: u32,
    size: i32,
    tooltip: String,
}

struct Tray {
    view: Arc<Mutex<TaskbarView>>,
    window: HWND,
    api_port: u16,
    /// 资源管理器重启后会广播这条消息，图标要重新添加。
    taskbar_created: u32,
    /// 和 `TaskbarItem::ALL` 一一对应；为空表示没有显示。
    shown: [Option<Shown>; TaskbarItem::ALL.len()],
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

fn run_window(view: Arc<Mutex<TaskbarView>>, api_port: u16, window_tx: &mpsc::Sender<anyhow::Result<isize>>) {
    // 按屏幕实际的缩放比例画，否则数字会糊。
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let window = match create_window() {
        Ok(window) => window,
        Err(error) => {
            let _ = window_tx.send(Err(error));
            return;
        }
    };
    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    // 录制器有管理员权限，默认收不到资源管理器发来的广播。
    let _ = unsafe { ChangeWindowMessageFilterEx(window, taskbar_created, MSGFLT_ALLOW, None) };
    TRAY.set(Some(Tray { view, window, api_port, taskbar_created, shown: [const { None }; TaskbarItem::ALL.len()] }));
    let _ = window_tx.send(Ok(window.0 as isize));

    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        unsafe { DispatchMessageW(&message) };
    }
}

fn create_window() -> anyhow::Result<HWND> {
    let class_name = w!("PCUC Taskbar");
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class =
            WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance.into(), lpszClassName: class_name, ..Default::default() };
        RegisterClassW(&class);
        // 只收消息的窗口收不到广播，所以用一个从不显示的普通窗口。
        Ok(CreateWindowExW(Default::default(), class_name, class_name, WS_OVERLAPPED, 0, 0, 0, 0, None, None, instance, None)?)
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        ICON_MESSAGE => {
            if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                let port = TRAY.with(|tray| tray.try_borrow().ok()?.as_ref().map(|tray| tray.api_port));
                open_app(port.unwrap_or_default());
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            with_tray(|tray| tray.remove_all());
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(window) };
            return LRESULT(0);
        }
        // 切换深浅色后要换文字颜色。
        UPDATE_MESSAGE | WM_SETTINGCHANGE => with_tray(Tray::refresh),
        _ => with_tray(|tray| {
            if message == tray.taskbar_created {
                tray.shown = Default::default();
                tray.refresh();
            }
        }),
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// 更新图标时系统可能又发来消息，这时直接跳过，不能重复借用。
fn with_tray(action: impl FnOnce(&mut Tray)) {
    TRAY.with(|tray| {
        if let Ok(mut tray) = tray.try_borrow_mut() {
            if let Some(tray) = tray.as_mut() {
                action(tray);
            }
        }
    });
}

impl Tray {
    fn refresh(&mut self) {
        let view = self.view.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        let is_light = is_light_taskbar();
        let size = icon_size();
        for (index, item) in TaskbarItem::ALL.into_iter().enumerate() {
            let Some(number) = view.numbers.iter().find(|number| number.item == item) else {
                self.remove(index);
                continue;
            };
            let color = tone_color(number.tone, is_light);
            let is_same_icon = self.shown[index]
                .as_ref()
                .is_some_and(|shown| shown.text == number.text && shown.color == color && shown.size == size);
            if is_same_icon && self.shown[index].as_ref().is_some_and(|shown| shown.tooltip == view.tooltip) {
                continue;
            }
            let icon = if is_same_icon {
                None
            } else {
                match create_icon(&number.text, size, color) {
                    Ok(icon) => Some(icon),
                    Err(error) => {
                        log_warn("taskbar", &format!("cannot draw the number: {error:#}"));
                        continue;
                    }
                }
            };
            let mut data = self.icon_data(index);
            data.uFlags = NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = ICON_MESSAGE;
            if let Some(icon) = icon {
                data.uFlags |= NIF_ICON;
                data.hIcon = icon;
            }
            let last = data.szTip.len() - 1;
            for (target, letter) in data.szTip[..last].iter_mut().zip(view.tooltip.encode_utf16()) {
                *target = letter;
            }
            let action = if self.shown[index].is_some() { NIM_MODIFY } else { NIM_ADD };
            let is_done = unsafe { Shell_NotifyIconW(action, &data) }.as_bool();
            if let Some(icon) = icon {
                // 系统已经复制了一份。
                let _ = unsafe { DestroyIcon(icon) };
            }
            // 刚登录时任务栏可能还没准备好，下次更新再添加。
            self.shown[index] = is_done.then(|| Shown {
                text: number.text.clone(),
                color,
                size,
                tooltip: view.tooltip.clone(),
            });
        }
    }

    fn icon_data(&self, index: usize) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: index as u32 + 1,
            ..Default::default()
        }
    }

    fn remove(&mut self, index: usize) {
        if self.shown[index].take().is_some() {
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.icon_data(index)) };
        }
    }

    fn remove_all(&mut self) {
        (0..self.shown.len()).for_each(|index| self.remove(index));
    }
}

/// CPU 用任务栏本来的文字颜色；显卡的颜色和软件里的曲线一致。
fn tone_color(tone: Tone, is_light: bool) -> u32 {
    match (tone, is_light) {
        (Tone::Cpu, true) => 0x1D1D1F,
        (Tone::Cpu, false) => 0xFFFFFF,
        (Tone::Gpu, true) => 0xC2500F,
        (Tone::Gpu, false) => 0xFF9A5C,
        (Tone::Hot, true) => 0xC4201C,
        (Tone::Hot, false) => 0xFF6B66,
    }
}

fn is_light_taskbar() -> bool {
    let mut value = 0_u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status.is_ok() && value != 0
}

fn icon_size() -> i32 {
    const DEFAULT_DPI: u32 = 96;
    unsafe {
        let dpi = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).map_or(0, |taskbar| GetDpiForWindow(taskbar));
        GetSystemMetricsForDpi(SM_CXSMICON, if dpi == 0 { DEFAULT_DPI } else { dpi }).max(16)
    }
}

fn create_icon(text: &str, size: i32, color: u32) -> anyhow::Result<HICON> {
    let pixels = draw_text(text, size, color)?;
    // 颜色里已经有透明度，遮罩全部留空；每行按 16 位对齐。
    let mask = vec![0_u8; ((size + 15) / 16 * 2 * size) as usize];
    unsafe {
        let color_bitmap = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr().cast()));
        let mask_bitmap = CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask_bitmap,
            hbmColor: color_bitmap,
            ..Default::default()
        });
        let _ = DeleteObject(color_bitmap);
        let _ = DeleteObject(mask_bitmap);
        Ok(icon?)
    }
}

/// 窗口已经打开就切过去，否则启动软件；没有安装窗口程序时用浏览器打开。
fn open_app(api_port: u16) {
    if let Some(window) = find_app_window() {
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        }
        return;
    }
    let app = std::env::current_exe().ok().and_then(|path| Some(path.parent()?.join(APP_EXE))).filter(|path| path.is_file());
    let mut explorer = Command::new("explorer.exe");
    match app {
        Some(app) => explorer.arg(app),
        None => explorer.arg(format!("http://127.0.0.1:{api_port}")),
    };
    // 由资源管理器启动，窗口就不会带上录制器的管理员权限。
    if let Err(error) = explorer.spawn() {
        log_warn("taskbar", &format!("cannot open the app: {error}"));
    }
}

fn find_app_window() -> Option<HWND> {
    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        let is_app = unsafe { IsWindowVisible(window) }.as_bool()
            && query_exe_path(pid)
                .is_some_and(|path| Path::new(&path).file_name().is_some_and(|name| name.eq_ignore_ascii_case(APP_EXE)));
        if is_app {
            // SAFETY: 指向下面的局部变量，枚举期间一直有效。
            unsafe { *(found.0 as *mut Option<HWND>) = Some(window) };
        }
        (!is_app).into()
    }

    let mut found = None;
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut found as *mut Option<HWND> as isize)) };
    found
}
