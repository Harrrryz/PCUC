//! 普通权限的工作进程：下载工具、运行测试，并把进度逐行写到标准输出。

use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};

use anyhow::Context;
use sysinfo::{ProcessRefreshKind, System};

use crate::support::language::{set_language, tr};
use crate::tr_format;
use crate::stability::{
    corecycler::{build_config, LogParser, DELAY_BETWEEN_CORES_SECONDS},
    tools::{resolve_tool, tools_directory},
    TestPlan, Tool, WorkerEvent, WorkerJob, WorkerRequest,
};
use crate::support::child_processes::end_children_with_this_process;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// 超过预计时间这么久还没结束，视为卡住。
const EXTRA_SECONDS: u32 = 300;
const EXTRA_SECONDS_PER_CORE: u32 = 60;
const CORECYCLER_CONFIG: &str = "config.ini";
const CORECYCLER_DEFAULT_CONFIG: &str = r"configs\default.config.ini";
/// 从用户自己的 CoreCycler 里只复制测试要用的部分，不含能修改偏移的工具。
const CORECYCLER_PARTS: [&str; 6] =
    ["script-corecycler.ps1", "LICENSE", "configs", "helpers", r"tools\APICID.exe", r"test_programs\p95"];

struct Download {
    url: &'static str,
    /// 用于显示进度。
    bytes: u64,
    /// 为空时改为检查数字签名。
    sha256: Option<&'static str>,
}

impl Tool {
    fn download(self) -> Download {
        match self {
            Self::Cinebench => Download {
                url: "https://installer.maxon.net/cinebench/CinebenchR23.zip",
                bytes: 261_956_799,
                sha256: None,
            },
            Self::Corecycler => Download {
                url: "https://github.com/sp00n/corecycler/releases/download/v0.11.0.3/CoreCycler-v0.11.0.3.7z",
                bytes: 45_400_000,
                sha256: Some("721ed2948b51a2fc7c60289ecb7cbf62057b22d54c4ba5dc70ac5a107fcc1a63"),
            },
        }
    }
}

fn emit(event: &WorkerEvent) -> anyhow::Result<()> {
    let mut output = std::io::stdout().lock();
    writeln!(output, "{}", serde_json::to_string(event)?)?;
    output.flush()?;
    Ok(())
}

pub fn run() -> anyhow::Result<()> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let WorkerRequest { language, job } = serde_json::from_str(&line).context("invalid worker job")?;
    set_language(language);
    end_children_with_this_process()?;
    // 录制器停止测试或退出时会关闭标准输入。
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });

    let result = match job {
        WorkerJob::Test { plan, cinebench, corecycler } => run_test(&plan, cinebench, corecycler),
        WorkerJob::Download { tool } => download(tool),
    };
    match result {
        Ok(()) => emit(&WorkerEvent::Finished),
        Err(error) => emit(&WorkerEvent::Failed { message: format!("{error:#}") }),
    }
}

fn run_test(plan: &TestPlan, cinebench: Option<PathBuf>, corecycler: Option<PathBuf>) -> anyhow::Result<()> {
    keep_awake();
    for (process, name) in [("Cinebench.exe", "Cinebench"), ("prime95.exe", "Prime95")] {
        anyhow::ensure!(!is_running(process), tr_format!("{name} is running. Close it first.", "{name} 正在运行，请先关掉它"));
    }
    if let Some(seconds) = plan.multi_seconds {
        run_cinebench(&cinebench.context(tr("Cinebench R23 not found", "没有找到 Cinebench R23"))?, seconds)?;
    }
    if !plan.cores.is_empty() {
        run_corecycler(&corecycler.context(tr("CoreCycler not found", "没有找到 CoreCycler"))?, plan)?;
    }
    Ok(())
}

fn is_running(process_name: &str) -> bool {
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessRefreshKind::new());
    let is_running = system.processes().values().any(|process| process.name().eq_ignore_ascii_case(process_name));
    is_running
}

fn run_cinebench(program: &Path, seconds: u32) -> anyhow::Result<()> {
    emit(&WorkerEvent::MultiStarted)?;
    let mut child = Command::new(program)
        .args(["g_CinebenchCpuXTest=true".to_string(), format!("g_CinebenchMinimumTestDuration={seconds}")])
        .current_dir(program.parent().unwrap_or(program))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context(tr("Couldn't start Cinebench", "无法启动 Cinebench"))?;
    let output = child.stdout.take().context("Cinebench has no output")?;
    let (lines_tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
            if lines_tx.send(String::from_utf8_lossy(&line).into_owned()).is_err() {
                return;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(u64::from(seconds + EXTRA_SECONDS));
    let mut score = None;
    loop {
        match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => score = parse_score(&line).or(score),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                anyhow::bail!(tr("Cinebench took too long to finish", "Cinebench 太久没有结束"));
            }
        }
    }
    child.wait()?;
    let value = score.context(tr("Cinebench didn't finish, so there is no score", "Cinebench 没有跑完，没有分数"))?;
    emit(&WorkerEvent::Score { value })
}

/// 最后一行形如 `CB 27813.23 (0.00)`。
pub fn parse_score(line: &str) -> Option<f64> {
    let score = line.trim().strip_prefix("CB ")?.split_whitespace().next()?.parse::<f64>().ok()?;
    (score > 0.0).then_some(score)
}

fn run_corecycler(script: &Path, plan: &TestPlan) -> anyhow::Result<()> {
    let script = prepare_corecycler(script)?;
    let directory = script.parent().context("CoreCycler has no directory")?;
    let default_config = fs::read_to_string(directory.join(CORECYCLER_DEFAULT_CONFIG))
        .context(tr("Couldn't read CoreCycler's default settings", "读不到 CoreCycler 的默认配置"))?;
    fs::write(
        directory.join(CORECYCLER_CONFIG),
        build_config(&default_config, &plan.cores, plan.core_seconds),
    )?;

    let started_at = SystemTime::now();
    let mut child = powershell()
        .args([OsStr::new("-File"), script.as_os_str()])
        .current_dir(directory)
        .spawn()
        .context(tr("Couldn't start CoreCycler", "无法启动 CoreCycler"))?;
    let seconds_per_core = plan.core_seconds + DELAY_BETWEEN_CORES_SECONDS + EXTRA_SECONDS_PER_CORE;
    let seconds = plan.cores.len() as u32 * seconds_per_core + EXTRA_SECONDS;
    let deadline = Instant::now() + Duration::from_secs(u64::from(seconds));

    let mut log = LogTail::new(directory.join("logs"), started_at);
    let mut parser = LogParser::default();
    let mut finished = BTreeSet::new();
    loop {
        // 先看是否已退出再读日志，保证读到最后几行。
        let has_exited = child.try_wait()?.is_some();
        for line in log.read_new_lines()? {
            let Some(event) = parser.parse(&line) else {
                continue;
            };
            match &event {
                WorkerEvent::Failed { message } => {
                    // 出现致命错误后它会一直等人按回车。
                    let _ = child.kill();
                    anyhow::bail!("{message}");
                }
                WorkerEvent::CorePassed { core } | WorkerEvent::CoreError { core, .. } => {
                    finished.insert(*core);
                }
                _ => {}
            }
            emit(&event)?;
        }
        if has_exited {
            break;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            anyhow::bail!(tr("CoreCycler took too long to finish", "CoreCycler 太久没有结束"));
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    anyhow::ensure!(plan.cores.iter().all(|core| finished.contains(core)), tr("CoreCycler ended early", "CoreCycler 提前结束了"));
    Ok(())
}

/// 用户自己的 CoreCycler 不直接用，复制一份再改配置。
fn prepare_corecycler(script: &Path) -> anyhow::Result<PathBuf> {
    let own_directory = tools_directory().context(tr("The user folder wasn't found", "找不到用户目录"))?;
    if script.starts_with(&own_directory) {
        return Ok(script.to_path_buf());
    }
    let source = script.parent().context("CoreCycler has no directory")?;
    let target = own_directory.join("corecycler-copy");
    let partial = own_directory.join("corecycler-copy.partial");
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    for part in CORECYCLER_PARTS {
        copy_recursively(&source.join(part), &partial.join(part))
            .with_context(|| tr_format!("Couldn't copy {part} from CoreCycler", "复制 CoreCycler 的 {part} 失败"))?;
    }
    fs::create_dir_all(partial.join("logs"))?;
    replace_directory(&partial, &target)?;
    Ok(target.join("script-corecycler.ps1"))
}

/// 内容齐全后才换上，避免中途断电留下不完整的程序。
fn replace_directory(partial: &Path, target: &Path) -> std::io::Result<()> {
    if target.exists() {
        fs::remove_dir_all(target)?;
    }
    fs::rename(partial, target)
}

fn copy_recursively(source: &Path, target: &Path) -> std::io::Result<()> {
    if source.is_dir() {
        fs::create_dir_all(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_recursively(&entry.path(), &target.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, target).map(|_| ())
}

/// 跟随这次运行产生的日志文件，只返回完整的行。
struct LogTail {
    directory: PathBuf,
    started_at: SystemTime,
    file: Option<fs::File>,
    pending: Vec<u8>,
}

impl LogTail {
    fn new(directory: PathBuf, started_at: SystemTime) -> Self {
        Self { directory, started_at, file: None, pending: Vec::new() }
    }

    fn read_new_lines(&mut self) -> anyhow::Result<Vec<String>> {
        if self.file.is_none() {
            self.file = self.find_log().map(fs::File::open).transpose()?;
        }
        let Some(file) = &mut self.file else {
            return Ok(Vec::new());
        };
        // 每次都从上次的位置继续，文件仍在增长。
        file.seek(SeekFrom::Current(0))?;
        file.read_to_end(&mut self.pending)?;
        let complete = self.pending.iter().rposition(|byte| *byte == b'\n').map_or(0, |index| index + 1);
        let lines = self.pending.drain(..complete).collect::<Vec<_>>();
        Ok(String::from_utf8_lossy(&lines).lines().map(str::to_string).collect())
    }

    fn find_log(&self) -> Option<PathBuf> {
        fs::read_dir(&self.directory).ok()?.flatten().find_map(|entry| {
            let is_log = entry.file_name().to_string_lossy().starts_with("CoreCycler_");
            let is_new = entry.metadata().ok()?.created().ok()? >= self.started_at;
            (is_log && is_new).then(|| entry.path())
        })
    }
}

fn download(tool: Tool) -> anyhow::Result<()> {
    let Download { url, bytes, sha256 } = tool.download();
    let root = tools_directory().context(tr("The user folder wasn't found", "找不到用户目录"))?;
    let target = root.join(tool.id());
    let partial = root.join(format!("{}.partial", tool.id()));
    let archive = root.join(format!("{}.download", tool.id()));
    fs::create_dir_all(&root)?;
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }

    emit(&WorkerEvent::Downloading { percent: 0 })?;
    let mut child = system_command("curl.exe")
        .args(["--fail", "--location", "--silent", "--proto", "=https", "--output"])
        .arg(&archive)
        .arg(url)
        .spawn()
        .context(tr("Couldn't start the download", "无法开始下载"))?;
    let mut reported = 0;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let size = fs::metadata(&archive).map_or(0, |metadata| metadata.len());
        let percent = (size * 100 / bytes).min(99) as u8;
        if percent > reported {
            reported = percent;
            emit(&WorkerEvent::Downloading { percent })?;
        }
        std::thread::sleep(POLL_INTERVAL);
    };
    anyhow::ensure!(status.success(), tr("Download failed. Check your network and try again.", "下载失败，请检查网络后重试"));

    if let Some(expected) = sha256 {
        let actual = powershell_output("(Get-FileHash -LiteralPath $env:PCUC_FILE -Algorithm SHA256).Hash", &archive)?;
        anyhow::ensure!(actual.eq_ignore_ascii_case(expected), tr("Stopped: the downloaded file doesn't match the official one", "下载的文件和官方的不一致，已停止"));
    }
    fs::create_dir_all(&partial)?;
    // 有的压缩包带没有名字的条目，解压会报错但文件完整，所以看文件是否齐全。
    let extracted = system_command("tar.exe").arg("-xf").arg(&archive).arg("-C").arg(&partial).status()?;
    let program = resolve_tool(tool, &partial)
        .with_context(|| tr_format!("The program wasn't found after extracting ({extracted})", "解压后没有找到需要的程序（{extracted}）"))?;
    if sha256.is_none() {
        let signer = powershell_output(
            "$s = Get-AuthenticodeSignature -LiteralPath $env:PCUC_FILE; if ($s.Status -eq 'Valid') { $s.SignerCertificate.Subject }",
            &program,
        )?;
        anyhow::ensure!(signer.contains("O=MAXON Computer GmbH"), tr("Stopped: the downloaded program isn't signed by Maxon", "下载的程序没有 Maxon 的数字签名，已停止"));
    }

    let program = target.join(program.strip_prefix(&partial)?);
    replace_directory(&partial, &target)?;
    fs::remove_file(&archive)?;
    emit(&WorkerEvent::Downloaded { path: program })
}

/// 路径通过环境变量传入，不拼进脚本里。
fn powershell_output(script: &str, file: &Path) -> anyhow::Result<String> {
    let output = powershell()
        .args(["-Command", script])
        .env("PCUC_FILE", file)
        .stdout(Stdio::piped())
        .spawn()
        .and_then(Child::wait_with_output)?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn powershell() -> Command {
    let mut command = system_command(r"WindowsPowerShell\v1.0\powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass"]);
    // 从 PowerShell 7 继承的模块路径会让自带的命令加载失败。
    command.env_remove("PSModulePath");
    command
}

fn system_command(program: &str) -> Command {
    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let mut command = Command::new(format!(r"{system_root}\System32\{program}"));
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    command
}

/// 测试可能要一个多小时，期间不让电脑自动睡眠。
fn keep_awake() {
    #[cfg(windows)]
    // SAFETY: 只设置当前线程的状态，进程退出后自动失效。
    unsafe {
        use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
    }
}
