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
        .spawn()
        .context("failed to spawn hardware probe")
}

pub async fn pump_probe_lines<R, F>(stdout: R, mut on_envelope: F) -> anyhow::Result<usize>
where
    R: AsyncRead + Unpin,
    F: FnMut(ProbeEnvelope) -> anyhow::Result<()>,
{
    let mut reader = BufReader::new(stdout).lines();
    let mut envelope_count = 0usize;

    while let Some(line) = reader.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }

        on_envelope(parse_probe_line(&line)?)?;
        envelope_count += 1;
    }

    Ok(envelope_count)
}

pub async fn read_probe_lines(mut child: Child, limit: usize) -> anyhow::Result<Vec<ProbeEnvelope>> {
    let stdout = child.stdout.take().context("probe stdout missing")?;
    let mut envelopes = Vec::new();
    let _ = pump_probe_lines(stdout, |envelope| {
        envelopes.push(envelope);
        if envelopes.len() >= limit {
            return Err(anyhow::anyhow!("probe line limit reached"));
        }

        Ok(())
    })
    .await;

    let _ = child.kill().await;

    Ok(envelopes)
}
