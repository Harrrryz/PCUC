use anyhow::Context;
use pcuc_contracts::ProbeEnvelope;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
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
        .spawn()
        .context("failed to spawn hardware probe")
}

pub async fn read_probe_lines(mut child: Child, limit: usize) -> anyhow::Result<Vec<ProbeEnvelope>> {
    let stdout = child.stdout.take().context("probe stdout missing")?;
    let mut reader = BufReader::new(stdout).lines();
    let mut envelopes = Vec::new();

    while let Some(line) = reader.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }

        envelopes.push(parse_probe_line(&line)?);
        if envelopes.len() >= limit {
            break;
        }
    }

    let _ = child.kill().await;

    Ok(envelopes)
}
