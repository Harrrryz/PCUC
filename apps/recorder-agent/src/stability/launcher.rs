use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

use anyhow::Context;

use crate::support::language::{current_language, tr};
use crate::stability::{WorkerJob, WorkerRequest, WORKER_ARGUMENT};

/// 关闭 `input` 就会停止工作进程；`output` 读完表示它已经退出。
pub struct Worker {
    pub input: Box<dyn Write + Send>,
    pub output: Box<dyn Read + Send>,
}

pub fn start_worker(job: &WorkerJob) -> anyhow::Result<Worker> {
    let mut worker = if is_elevated() { start_as_desktop_user()? } else { start_directly()? };
    let request = WorkerRequest { language: current_language(), job: job.clone() };
    writeln!(worker.input, "{}", serde_json::to_string(&request)?)?;
    worker.input.flush()?;
    Ok(worker)
}

fn start_directly() -> anyhow::Result<Worker> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg(WORKER_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context(tr("Couldn't start the test process", "无法启动测试进程"))?;
    Ok(Worker {
        input: Box::new(child.stdin.take().context("worker has no input")?),
        output: Box::new(child.stdout.take().context("worker has no output")?),
    })
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(not(windows))]
fn start_as_desktop_user() -> anyhow::Result<Worker> {
    start_directly()
}

#[cfg(windows)]
pub use windows_impl::is_elevated;
#[cfg(windows)]
use windows_impl::start_as_desktop_user;

#[cfg(windows)]
mod windows_impl {
    use std::{
        fs::File,
        mem::size_of,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    };

    use anyhow::Context;
    use windows::{
        core::{HSTRING, PWSTR},
        Win32::{
            Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT},
            Security::{
                DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TokenElevation, TokenPrimary,
                SECURITY_ATTRIBUTES, TOKEN_ACCESS_MASK, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID,
                TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY,
            },
            System::{
                Pipes::CreatePipe,
                Threading::{
                    CreateProcessWithTokenW, GetCurrentProcess, OpenProcess, OpenProcessToken, CREATE_NO_WINDOW,
                    CREATE_PROCESS_LOGON_FLAGS, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
                    STARTF_USESTDHANDLES, STARTUPINFOW,
                },
            },
            UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
        },
    };

    use super::Worker;
    use crate::{stability::WORKER_ARGUMENT, support::language::tr};

    /// 接管句柄，离开作用域时自动关闭。
    fn own(handle: HANDLE) -> OwnedHandle {
        // SAFETY: 调用方刚从系统得到这个句柄，没有别处会关闭它。
        unsafe { OwnedHandle::from_raw_handle(handle.0) }
    }

    fn raw(handle: &OwnedHandle) -> HANDLE {
        HANDLE(handle.as_raw_handle())
    }

    fn open_token(process: HANDLE, access: TOKEN_ACCESS_MASK) -> windows::core::Result<OwnedHandle> {
        let mut token = HANDLE::default();
        unsafe { OpenProcessToken(process, access, &mut token)? };
        Ok(own(token))
    }

    fn is_token_elevated(token: &OwnedHandle) -> windows::core::Result<bool> {
        let mut elevation = TOKEN_ELEVATION::default();
        let mut length = 0;
        unsafe {
            GetTokenInformation(
                raw(token),
                TokenElevation,
                Some((&raw mut elevation).cast()),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut length,
            )?;
        }
        Ok(elevation.TokenIsElevated != 0)
    }

    pub fn is_elevated() -> bool {
        open_token(unsafe { GetCurrentProcess() }, TOKEN_QUERY)
            .and_then(|token| is_token_elevated(&token))
            .unwrap_or(false)
    }

    /// 桌面本身以普通权限运行，借用它的身份启动工作进程。
    fn desktop_user_token() -> anyhow::Result<OwnedHandle> {
        let mut process_id = 0;
        unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut process_id)) };
        anyhow::ensure!(process_id != 0, tr("Can't start the test: nobody is signed in to the desktop", "没有登录桌面，无法开始测试"));
        let process = own(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id)? });
        let token = open_token(raw(&process), TOKEN_DUPLICATE | TOKEN_QUERY)?;
        anyhow::ensure!(!is_token_elevated(&token)?, tr("Can't start the test without administrator rights, because the desktop itself runs as administrator", "桌面以管理员权限运行，无法用普通权限开始测试"));

        let mut primary = HANDLE::default();
        unsafe {
            DuplicateTokenEx(
                raw(&token),
                TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID,
                None,
                SecurityImpersonation,
                TokenPrimary,
                &mut primary,
            )?;
        }
        Ok(own(primary))
    }

    /// 返回读端和写端，`inherited` 指定的一端交给子进程。
    fn create_pipe(is_read_inherited: bool) -> anyhow::Result<(OwnedHandle, OwnedHandle)> {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            bInheritHandle: true.into(),
            ..Default::default()
        };
        let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
        unsafe { CreatePipe(&mut read, &mut write, Some(&attributes), 0)? };
        let (read, write) = (own(read), own(write));
        let kept = if is_read_inherited { &write } else { &read };
        unsafe { SetHandleInformation(raw(kept), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))? };
        Ok((read, write))
    }

    pub fn start_as_desktop_user() -> anyhow::Result<Worker> {
        let token = desktop_user_token()?;
        let (child_input, input) = create_pipe(true)?;
        let (output, child_output) = create_pipe(false)?;
        let program = std::env::current_exe()?;
        let mut command_line = format!("\"{}\" {WORKER_ARGUMENT}", program.display())
            .encode_utf16()
            .chain([0])
            .collect::<Vec<_>>();
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: raw(&child_input),
            hStdOutput: raw(&child_output),
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessWithTokenW(
                raw(&token),
                CREATE_PROCESS_LOGON_FLAGS(0),
                &HSTRING::from(program.as_os_str()),
                PWSTR(command_line.as_mut_ptr()),
                CREATE_NO_WINDOW,
                None,
                None,
                &startup,
                &mut process,
            )
            .context(tr("Couldn't start the test process without administrator rights", "无法用普通权限启动测试进程"))?;
        }
        drop((own(process.hProcess), own(process.hThread)));
        Ok(Worker { input: Box::new(File::from(input)), output: Box::new(File::from(output)) })
    }
}
