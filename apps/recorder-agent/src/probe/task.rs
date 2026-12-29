use std::time::Duration;

use pcuc_contracts::ProbeEnvelope;
use tokio::{
    sync::{mpsc, watch, Notify},
    task::JoinHandle,
    time::{sleep, Instant},
};

use crate::{
    probe::client::{pump_probe_lines, spawn_probe},
    support::logging::{log_error, log_warn},
};

const INITIAL_RESTART_DELAY: Duration = Duration::from_secs(1);
const MAX_RESTART_DELAY: Duration = Duration::from_secs(30);
const STABLE_RUN_DURATION: Duration = Duration::from_secs(60);

static RESTART_REQUESTED: Notify = Notify::const_new();

/// 新装的驱动要重新启动探针才能用上。
pub fn restart_probe() {
    RESTART_REQUESTED.notify_waiters();
}

pub enum ProbeTaskEvent {
    Envelope(ProbeEnvelope),
    Degraded,
}

#[derive(PartialEq, Eq)]
enum ProbeRunOutcome {
    Shutdown,
    Exited,
}

pub fn spawn_probe_task(
    probe_command: String,
    probe_args: Vec<String>,
    event_tx: mpsc::UnboundedSender<ProbeTaskEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut restart_delay = INITIAL_RESTART_DELAY;

        loop {
            let started_at = Instant::now();
            let outcome =
                run_probe_once(&probe_command, &probe_args, &event_tx, &mut shutdown_rx).await;
            if outcome == ProbeRunOutcome::Shutdown {
                return;
            }
            if event_tx.send(ProbeTaskEvent::Degraded).is_err() {
                return;
            }

            if started_at.elapsed() >= STABLE_RUN_DURATION {
                restart_delay = INITIAL_RESTART_DELAY;
            }
            log_warn(
                "probe",
                &format!("hardware probe stopped; restarting in {}s", restart_delay.as_secs()),
            );

            tokio::select! {
                _ = sleep(restart_delay) => {}
                _ = shutdown_rx.changed() => return,
            }
            restart_delay = (restart_delay * 2).min(MAX_RESTART_DELAY);
        }
    })
}

async fn run_probe_once(
    probe_command: &str,
    probe_args: &[String],
    event_tx: &mpsc::UnboundedSender<ProbeTaskEvent>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> ProbeRunOutcome {
    let args = probe_args.iter().map(String::as_str).collect::<Vec<_>>();
    let mut child = match spawn_probe(probe_command, &args).await {
        Ok(child) => child,
        Err(error) => {
            log_warn("probe", &format!("hardware probe unavailable: {error:#}"));
            return ProbeRunOutcome::Exited;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        log_error("probe", "probe stdout missing");
        let _ = child.kill().await;
        return ProbeRunOutcome::Exited;
    };

    let mut previous_line_invalid = false;
    let pump = pump_probe_lines(stdout, |line| {
        let event = match line {
            Ok(envelope) => {
                previous_line_invalid = false;
                ProbeTaskEvent::Envelope(envelope)
            }
            Err(error) => {
                if !previous_line_invalid {
                    log_warn("probe", &format!("skipped invalid probe output: {error:#}"));
                }
                previous_line_invalid = true;
                ProbeTaskEvent::Degraded
            }
        };
        event_tx
            .send(event)
            .map_err(|_| anyhow::anyhow!("probe receiver dropped"))
    });

    let outcome = tokio::select! {
        result = pump => {
            if let Err(error) = result {
                log_error("probe", &format!("hardware probe stream failed: {error:#}"));
            }
            ProbeRunOutcome::Exited
        }
        _ = shutdown_rx.changed() => ProbeRunOutcome::Shutdown,
        _ = RESTART_REQUESTED.notified() => ProbeRunOutcome::Exited,
    };

    // 输出流结束不代表进程已退出，统一终止，避免无限等待。
    let _ = child.kill().await;
    outcome
}
