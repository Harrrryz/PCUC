pub mod runtime_status;

use std::{collections::BTreeMap, net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::Context;
use axum::serve;
use chrono::Utc;
use sysinfo::System;
use tokio::{
    net::TcpListener,
    sync::{mpsc, watch},
    task::JoinHandle,
    time::sleep,
};
use uuid::Uuid;

use crate::{
    api::build_router,
    app::runtime_status::{RecorderRuntimeStatus, SharedRecorderRuntimeStatus},
    config::AppConfig,
    db::open_database,
    events::{
        process_diff::diff_processes,
        process_watcher::{select_process_samples, take_process_snapshot, ProcessSnapshot},
        window_watcher::{current_foreground_window, ForegroundWindowSnapshot},
    },
    probe::{
        bootstrap::{self as probe_bootstrap, SystemAmdSdkBootstrapRunner},
        client as probe_client,
        status::{resolve_probe_status, ProbeBatchOutcome},
    },
    session::{
        models::make_window_event,
        storage::{
            insert_event,
            insert_process_sample_with_app_group,
            insert_telemetry_sample,
            insert_session,
            mark_session_ended,
            recover_incomplete_sessions,
            update_session_probe_status,
        },
    },
    support::logging::{log_error, log_info, log_warn},
};

const PROCESS_RESOURCE_TOP_N: usize = 5;

pub async fn run(config: AppConfig) -> anyhow::Result<()> {
    let db_path = PathBuf::from(&config.db_path);
    let runtime_status = new_runtime_status(&config);
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.api_port))).await?;
    let router_db_path = db_path.clone();
    let router_runtime_status = runtime_status.clone();
    tokio::spawn(async move {
        if let Err(error) = serve(listener, build_router(router_db_path, router_runtime_status)).await {
            log_error("api", &format!("http server stopped: {error:#}"));
        }
    });

    let conn = open_database(&db_path)?;
    let recovered_at_utc = Utc::now().to_rfc3339();
    recover_incomplete_sessions(&conn, &recovered_at_utc)?;

    let session_id = Uuid::new_v4().to_string();
    let started_at_utc = Utc::now().to_rfc3339();
    insert_session(&conn, &session_id, &started_at_utc)?;

    if config.print_events {
        log_info("recorder", &format!("session started: {session_id}"));
    }

    let mut probe_shutdown_tx = None;
    let mut probe_task = None;
    let mut probe_events_rx = None;
    let mut probe_sample_count = 0usize;

    if config.enable_probe {
        let cpu_brand = probe_bootstrap::current_cpu_brand_hint();
        let mut bootstrap_runner = SystemAmdSdkBootstrapRunner;
        if let Err(error) = probe_bootstrap::ensure_amd_sdk_ready(&cpu_brand, &config.probe_command, &mut bootstrap_runner) {
            log_warn("bootstrap", &format!("AMD SDK bootstrap unavailable: {error:#}"));
        }

        let probe_interval_ms = config.probe_interval_ms.to_string();
        let probe_args = [
            "run",
            "--project",
            "apps/hardware-probe/PCUCHardwareProbe.csproj",
            "--",
            "--interval-ms",
            probe_interval_ms.as_str(),
        ];
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        probe_shutdown_tx = Some(shutdown_tx);
        probe_events_rx = Some(event_rx);
        probe_task = Some(spawn_probe_task(
            config.probe_command.clone(),
            probe_args.iter().map(|value| value.to_string()).collect(),
            event_tx,
            shutdown_rx,
        ));
    } else {
        set_hardware_probe_status(&runtime_status, "disabled").await;
        update_session_probe_status(
            &conn,
            &session_id,
            resolve_probe_status(ProbeBatchOutcome::Disabled),
        )?;
    }

    let mut system = System::new_all();
    let mut previous = BTreeMap::new();
    let mut last_foreground_window = None::<ForegroundWindowSnapshot>;

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                if let Some(shutdown_tx) = probe_shutdown_tx.take() {
                    let _ = shutdown_tx.send(true);
                }
                if let Some(task) = probe_task.take() {
                    let _ = task.await;
                }

                let ended_at_utc = Utc::now().to_rfc3339();
                mark_session_ended(&conn, &session_id, &ended_at_utc, "completed")?;
                if config.print_events {
                    log_info("recorder", &format!("session ended: {session_id}"));
                }
                return Ok(());
            }
            maybe_probe_event = async {
                match &mut probe_events_rx {
                    Some(receiver) => receiver.recv().await,
                    None => None,
                }
            }, if probe_events_rx.is_some() => {
                match maybe_probe_event {
                    Some(ProbeTaskEvent::Envelope(envelope)) => {
                        if config.print_events {
                            log_info("probe", &format!("probe sample batch: {}", envelope.samples.len()));
                        }

                        for sample in envelope.samples {
                            probe_sample_count += 1;
                            insert_telemetry_sample(
                                &conn,
                                &session_id,
                                &envelope.timestamp_utc,
                                &sample.key,
                                sample.value,
                                &sample.unit,
                                &sample.quality_flag,
                            )?;
                        }

                        if probe_sample_count > 0 {
                            set_hardware_probe_status(&runtime_status, "healthy").await;
                            update_session_probe_status(
                                &conn,
                                &session_id,
                                resolve_probe_status(ProbeBatchOutcome::IngestedSamples {
                                    sample_count: probe_sample_count,
                                }),
                            )?;
                        }
                    }
                    Some(ProbeTaskEvent::Degraded) => {
                        log_warn("probe", "hardware probe degraded");
                        set_hardware_probe_status(&runtime_status, "degraded").await;
                        update_session_probe_status(
                            &conn,
                            &session_id,
                            resolve_probe_status(ProbeBatchOutcome::Failed),
                        )?;
                    }
                    None => {
                        probe_events_rx = None;
                    }
                }
            }
            _ = sleep(Duration::from_millis(config.poll_interval_ms)) => {
                let now = Utc::now().to_rfc3339();
                let current = take_process_snapshot(&mut system);

                for event in diff_processes(&now, &previous, &current) {
                    persist_event(&conn, &session_id, &event)?;
                    if config.print_events {
                        log_info("events", &format!("event: {:?}", event));
                    }
                }

                let foreground_window = current_foreground_window();
                if last_foreground_window.as_ref() != Some(&foreground_window) {
                    let event = build_foreground_window_event(&now, &foreground_window, &current);
                    persist_event(&conn, &session_id, &event)?;

                    if config.print_events {
                        log_info(
                            "window",
                            &format!("foreground window changed: {}", foreground_window.title),
                        );
                    }

                    last_foreground_window = Some(foreground_window);
                }

                for sample in select_process_samples(
                    &current,
                    PROCESS_RESOURCE_TOP_N,
                    PROCESS_RESOURCE_TOP_N,
                ) {
                    insert_process_sample_with_app_group(
                        &conn,
                        &session_id,
                        &now,
                        &sample.process_name,
                        sample.pid,
                        sample.exe_path.as_deref(),
                        sample.parent_pid,
                        sample.has_window,
                        sample.cpu_percent,
                        sample.rss_bytes,
                        &sample.sample_reason,
                        sample.app_group_key.as_deref(),
                        sample.app_group_label.as_deref(),
                    )?;
                }

                previous = current;
            }
        }
    }
}

fn new_runtime_status(config: &AppConfig) -> SharedRecorderRuntimeStatus {
    std::sync::Arc::new(tokio::sync::RwLock::new(RecorderRuntimeStatus::from_config(config)))
}

async fn set_hardware_probe_status(runtime_status: &SharedRecorderRuntimeStatus, status: &str) {
    runtime_status.write().await.set_hardware_probe_status(status);
}

fn persist_event(
    conn: &rusqlite::Connection,
    session_id: &str,
    event: &pcuc_contracts::EventRecord,
) -> anyhow::Result<()> {
    insert_event(
        conn,
        session_id,
        &event.timestamp_utc,
        &format!("{:?}", event.event_type),
        &event.process_name,
        event.pid,
        &event.details,
    )
    .with_context(|| format!("failed to persist event for pid {}", event.pid))
}

fn build_foreground_window_event(
    timestamp_utc: &str,
    foreground_window: &ForegroundWindowSnapshot,
    process_snapshot: &BTreeMap<u32, ProcessSnapshot>,
) -> pcuc_contracts::EventRecord {
    make_window_event(
        timestamp_utc,
        foreground_window.title.clone(),
        resolve_foreground_process_name(process_snapshot, foreground_window.pid),
        foreground_window.pid,
    )
}

fn resolve_foreground_process_name(
    process_snapshot: &BTreeMap<u32, ProcessSnapshot>,
    pid: Option<u32>,
) -> Option<String> {
    pid.and_then(|value| {
        process_snapshot
            .get(&value)
            .map(|process| process.process_name.clone())
    })
}

enum ProbeTaskEvent {
    Envelope(pcuc_contracts::ProbeEnvelope),
    Degraded,
}

fn spawn_probe_task(
    probe_command: String,
    probe_args: Vec<String>,
    event_tx: mpsc::UnboundedSender<ProbeTaskEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        if let Err(error) = run_probe_task(
            &probe_command,
            &probe_args,
            event_tx,
            &mut shutdown_rx,
        )
        .await
        {
            log_error("probe", &format!("hardware probe task failed: {error:#}"));
        }
    })
}

async fn run_probe_task(
    probe_command: &str,
    probe_args: &[String],
    event_tx: mpsc::UnboundedSender<ProbeTaskEvent>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let probe_args_refs = probe_args.iter().map(String::as_str).collect::<Vec<_>>();

    let mut child = match probe_client::spawn_probe(probe_command, &probe_args_refs).await {
        Ok(child) => child,
        Err(error) => {
            log_warn("probe", &format!("hardware probe unavailable: {error:#}"));
            let _ = event_tx.send(ProbeTaskEvent::Degraded);
            return Ok(());
        }
    };

    let stdout = child.stdout.take().context("probe stdout missing")?;
    let pump_future = probe_client::pump_probe_lines(stdout, |envelope| {
        event_tx
            .send(ProbeTaskEvent::Envelope(envelope))
            .map_err(|_| anyhow::anyhow!("probe receiver dropped"))
    });

    tokio::pin!(pump_future);

    let stopped_by_shutdown = tokio::select! {
        result = &mut pump_future => {
            if let Err(error) = result {
                log_error("probe", &format!("hardware probe stream failed: {error:#}"));
            }
            false
        }
        changed = shutdown_rx.changed() => {
            if changed.is_ok() {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
            true
        }
    };

    if !stopped_by_shutdown {
        let _ = child.wait().await;
        log_warn("probe", "hardware probe exited; recorder downgraded");
        let _ = event_tx.send(ProbeTaskEvent::Degraded);
    }

    Ok(())
}
