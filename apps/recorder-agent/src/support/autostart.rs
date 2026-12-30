//! 登录后自动运行由安装程序登记的计划任务负责，这里只启用或停用它的触发条件；
//! 停用后打开软件窗口时仍会用同一个任务启动录制器。

use std::process::{Command, Output};

use anyhow::ensure;

const TASK_NAME: &str = "PCUC Live Recorder";

/// 没有登记任务时为空，例如从源码直接运行。
pub fn is_enabled() -> anyhow::Result<Option<bool>> {
    let output = run("schtasks.exe", &["/query", "/tn", TASK_NAME, "/xml"])?;
    // 输出可能是 UTF-16；要找的内容都是英文字母，去掉零字节即可。
    let text = output.stdout.into_iter().filter(|byte| *byte != 0).collect::<Vec<_>>();
    Ok(if output.status.success() { parse_logon_trigger(&String::from_utf8_lossy(&text)) } else { None })
}

/// 需要管理员权限。
pub fn set_enabled(is_enabled: bool) -> anyhow::Result<()> {
    let value = if is_enabled { "$true" } else { "$false" };
    let script = format!(
        "$ErrorActionPreference = 'Stop'; $task = Get-ScheduledTask -TaskName '{TASK_NAME}'; \
         $task.Triggers | ForEach-Object {{ $_.Enabled = {value} }}; Set-ScheduledTask -InputObject $task | Out-Null"
    );
    let output = run("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", &script])?;
    ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    Ok(())
}

pub fn parse_logon_trigger(task_xml: &str) -> Option<bool> {
    let (_, rest) = task_xml.split_once("<LogonTrigger")?;
    let trigger = rest.split_once("</LogonTrigger>").map_or(rest, |(trigger, _)| trigger);
    // 没有写明时就是启用。
    Some(!trigger.contains("<Enabled>false</Enabled>"))
}

fn run(program: &str, arguments: &[&str]) -> anyhow::Result<Output> {
    let mut command = Command::new(program);
    command.args(arguments);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // 从 PowerShell 7 启动时会带上它的模块目录，Windows 自带的 PowerShell 用不了。
        command.creation_flags(CREATE_NO_WINDOW).env_remove("PSModulePath");
    }
    Ok(command.output()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whether_the_task_runs_at_sign_in() {
        let task = |enabled: &str| {
            format!("<Settings><Enabled>true</Enabled></Settings><Triggers><LogonTrigger>{enabled}<UserId>a</UserId></LogonTrigger></Triggers>")
        };
        assert_eq!(parse_logon_trigger(&task("")), Some(true));
        assert_eq!(parse_logon_trigger(&task("<Enabled>true</Enabled>")), Some(true));
        assert_eq!(parse_logon_trigger(&task("<Enabled>false</Enabled>")), Some(false));
        assert_eq!(parse_logon_trigger("<Triggers />"), None);
    }
}
