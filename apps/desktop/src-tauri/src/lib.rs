/// 关闭了开机自动运行，或者录制器意外退出时，打开窗口就启动它；已经在运行时不会重复启动。
#[cfg(windows)]
fn start_recorder() {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // 没有安装任务时会失败，界面会提示录制器没有运行。
    let _ = std::process::Command::new("schtasks.exe")
        .args(["/run", "/tn", "PCUC Live Recorder"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    start_recorder();
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
