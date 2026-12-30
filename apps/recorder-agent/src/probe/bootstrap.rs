use std::{env, path::Path, process::Command};

use anyhow::{bail, Context};

const AMD_SDK_READY_EXIT_CODE: i32 = 0;
const AMD_SDK_BOOTSTRAP_REQUIRED_EXIT_CODE: i32 = 10;
const AMD_SDK_BUNDLED_ASSETS_MISSING_EXIT_CODE: i32 = 11;
const AMD_SDK_ADMINISTRATOR_REQUIRED_EXIT_CODE: i32 = 12;
const ADMINISTRATOR_REQUIRED_MESSAGE: &str =
    "administrator rights are needed for CPU temperature; restart the recorder from an administrator terminal";

const PROBE_PROJECT_ARGS: [&str; 4] =
    ["run", "--project", "apps/hardware-probe/PCUCHardwareProbe.csproj", "--"];

/// 只有通过 `dotnet` 启动时才需要项目路径，独立的探针程序直接接收参数。
pub fn build_probe_args<'a>(probe_command: &str, args: &[&'a str]) -> Vec<&'a str> {
    let uses_dotnet = Path::new(probe_command)
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("dotnet"));
    let prefix: &[&str] = if uses_dotnet { &PROBE_PROJECT_ARGS } else { &[] };
    prefix.iter().chain(args).copied().collect()
}
pub trait AmdSdkBootstrapRunner {
    fn check_amd_sdk(&mut self, probe_command: &str, args: &[&str]) -> anyhow::Result<i32>;
    fn bootstrap_amd_sdk_elevated(&mut self, probe_command: &str, args: &[&str]) -> anyhow::Result<i32>;
}

pub fn ensure_amd_sdk_ready(
    cpu_brand: &str,
    probe_command: &str,
    runner: &mut impl AmdSdkBootstrapRunner,
) -> anyhow::Result<()> {
    if !is_amd_cpu(cpu_brand) {
        return Ok(());
    }

    let status_args = build_probe_args(probe_command, &["--check-amd-sdk"]);
    let bootstrap_args = build_probe_args(probe_command, &["--bootstrap-amd-sdk"]);
    match runner.check_amd_sdk(probe_command, &status_args)? {
        AMD_SDK_READY_EXIT_CODE => Ok(()),
        AMD_SDK_BOOTSTRAP_REQUIRED_EXIT_CODE => {
            let bootstrap_exit_code = runner.bootstrap_amd_sdk_elevated(probe_command, &bootstrap_args)?;
            if bootstrap_exit_code != AMD_SDK_READY_EXIT_CODE {
                bail!("elevated AMD Ryzen Master SDK bootstrap failed with exit code {bootstrap_exit_code}");
            }

            match runner.check_amd_sdk(probe_command, &status_args)? {
                AMD_SDK_READY_EXIT_CODE => Ok(()),
                AMD_SDK_BUNDLED_ASSETS_MISSING_EXIT_CODE => {
                    bail!("bundled AMD Ryzen Master SDK assets are missing")
                }
                AMD_SDK_ADMINISTRATOR_REQUIRED_EXIT_CODE => bail!(ADMINISTRATOR_REQUIRED_MESSAGE),
                other => bail!("AMD Ryzen Master SDK remained unavailable after bootstrap (status code {other})"),
            }
        }
        AMD_SDK_BUNDLED_ASSETS_MISSING_EXIT_CODE => {
            bail!("bundled AMD Ryzen Master SDK assets are missing")
        }
        AMD_SDK_ADMINISTRATOR_REQUIRED_EXIT_CODE => bail!(ADMINISTRATOR_REQUIRED_MESSAGE),
        other => bail!("AMD Ryzen Master SDK status check failed with exit code {other}"),
    }
}

pub fn current_cpu_brand_hint() -> String {
    for key in ["PCUC_CPU_BRAND_OVERRIDE", "PROCESSOR_IDENTIFIER", "PROCESSOR_NAME"] {
        if let Ok(value) = env::var(key) {
            if !value.trim().is_empty() {
                return value;
            }
        }
    }

    String::new()
}

pub fn is_amd_cpu(cpu_brand: &str) -> bool {
    cpu_brand.contains("AMD") || cpu_brand.contains("AuthenticAMD")
}

/// 系统环境变量里 Intel 写作 `Intel64 Family 6 …, GenuineIntel`。
pub fn is_intel_cpu(cpu_brand: &str) -> bool {
    cpu_brand.contains("Intel")
}

#[derive(Default)]
pub struct SystemAmdSdkBootstrapRunner;

impl AmdSdkBootstrapRunner for SystemAmdSdkBootstrapRunner {
    fn check_amd_sdk(&mut self, probe_command: &str, args: &[&str]) -> anyhow::Result<i32> {
        run_command(probe_command, args).context("failed to check AMD Ryzen Master SDK bootstrap status")
    }

    fn bootstrap_amd_sdk_elevated(&mut self, probe_command: &str, args: &[&str]) -> anyhow::Result<i32> {
        run_elevated_command(probe_command, args).context("failed to run elevated AMD Ryzen Master SDK bootstrap")
    }
}

fn run_command(command: &str, args: &[&str]) -> anyhow::Result<i32> {
    let status = Command::new(command)
        .args(args)
        .status()
        .with_context(|| format!("failed to run command `{command}`"))?;

    Ok(status.code().unwrap_or(-1))
}

#[cfg(windows)]
fn run_elevated_command(command: &str, args: &[&str]) -> anyhow::Result<i32> {
    let escaped_command = escape_powershell_single_quoted(command);
    let escaped_args = args
        .iter()
        .map(|value| format!("'{}'", escape_powershell_single_quoted(value)))
        .collect::<Vec<_>>()
        .join(", ");

    let script = format!(
        "$process = Start-Process -FilePath '{escaped_command}' -ArgumentList @({escaped_args}) -Verb RunAs -Wait -PassThru; exit $process.ExitCode"
    );

    let status = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script.as_str(),
        ])
        .status()
        .context("failed to launch elevated PowerShell bootstrap process")?;

    Ok(status.code().unwrap_or(-1))
}

#[cfg(not(windows))]
fn run_elevated_command(_command: &str, _args: &[&str]) -> anyhow::Result<i32> {
    Err(anyhow::anyhow!("elevated AMD Ryzen Master SDK bootstrap is only supported on Windows"))
}

#[cfg(windows)]
fn escape_powershell_single_quoted(value: &str) -> String {
    value.replace('\'', "''")
}
