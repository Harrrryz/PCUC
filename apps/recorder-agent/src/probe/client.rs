use anyhow::Context;
use pcuc_contracts::ProbeEnvelope;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::{Child, Command},
};

pub fn parse_probe_line(line: &str) -> anyhow::Result<ProbeEnvelope> {
    serde_json::from_str(line).context("invalid probe json")
}

pub async fn spawn_probe(command: &str, args: &[&str]) -> anyhow::Result<Child> {
    Command::new(command)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .context("failed to spawn hardware probe")
}

/// 逐行读取探针输出；无法解析的行以 `Err` 交给回调，不会中断后续读取。
pub async fn pump_probe_lines<R, F>(stdout: R, mut on_line: F) -> anyhow::Result<usize>
where
    R: AsyncRead + Unpin,
    F: FnMut(anyhow::Result<ProbeEnvelope>) -> anyhow::Result<()>,
{
    let mut reader = BufReader::new(stdout).lines();
    let mut envelope_count = 0usize;

    while let Some(line) = reader.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }

        let envelope = parse_probe_line(&line);
        envelope_count += usize::from(envelope.is_ok());
        on_line(envelope)?;
    }

    Ok(envelope_count)
}
