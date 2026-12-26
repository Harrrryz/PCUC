pub mod runtime_status;

use std::{collections::BTreeMap, net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::Context;
use axum::serve;
use chrono::{DateTime, Utc};
use sysinfo::System;
use tokio::{
    net::TcpListener,
    sync::{mpsc, watch},
    time::{interval_at, Instant, MissedTickBehavior},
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
    hardware::{
        topology::{detect_topology, CpuTopology},
        whea::{parse_hardware_errors, query_event_xml, HardwareError},
    },
    probe::{
        bootstrap::{self as probe_bootstrap, SystemAmdSdkBootstrapRunner},
        status::{has_valid_cpu_temperature, resolve_probe_status, ProbeBatchOutcome},
        task::{spawn_probe_task, ProbeTaskEvent},
    },
    session::{
        models::make_window_event,
        storage::{
            insert_event,
            insert_process_sample_with_app_group,
            delete_sessions_ended_before,
            insert_telemetry_batch,
            insert_session,
            mark_session_ended,
            recover_incomplete_sessions,
            update_session_probe_status,
        },
        tuning::TuningProfile,
        tuning_storage::{
            insert_cpu_cores,
            insert_hardware_errors,
            load_last_incomplete_session,
            save_tuning_profile,
        },
    },
    support::logging::{log_error, log_info, log_warn},
};

const PROCESS_RESOURCE_TOP_N: usize = 5;
const HARDWARE_ERROR_POLL_INTERVAL: Duration = Duration::from_secs(10);
/// 严重错误可能在死机重启后才写入日志，因此补录时多看一段时间。
const CRASH_HARDWARE_ERROR_WINDOW_MINUTES: i64 = 30;

pub async fn run(config: AppConfig) -> anyhow::Result<()> {
    let db_path = PathBuf::from(&config.db_path);
    let runtime_status = new_runtime_status(&config);
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.api_port))).await?;
    // 先完成建库和升级再开放接口，避免读到转换中的数据。
    let conn = open_database(&db_path)?;
    let router_db_path = db_path.clone();
    let router_runtime_status = runtime_status.clone();
    tokio::spawn(async move {
        if let Err(error) = serve(listener, build_router(router_db_path, router_runtime_status)).await {
            log_error("api", &format!("http server stopped: {error:#}"));
        }
    });

    let topology = detect_topology();
    if let Err(error) = recover_crash_hardware_errors(&conn, &topology) {
        log_warn("whea", &format!("failed to recover hardware errors: {error:#}"));
    }
    recover_incomplete_sessions(&conn)?;
    if let Some(retain_days) = config.retain_days {
        let cutoff = Utc::now() - chrono::Duration::days(i64::from(retain_days));
        let deleted = delete_sessions_ended_before(&conn, &cutoff.to_rfc3339())?;
        if deleted > 0 {
            log_info("db", &format!("已清理 {deleted} 次超过 {retain_days} 天的录制"));
        }
    }

    let session_id = Uuid::new_v4().to_string();
    let started_at = Utc::now();
    insert_session(&conn, &session_id, &started_at.to_rfc3339())?;
    insert_cpu_cores(&conn, &session_id, &topology.cores)?;
    if let Some(path) = &config.tuning_profile_path {
        match load_tuning_profile_file(path) {
            Ok(profile) => save_tuning_profile(&conn, &session_id, &profile)?,
            Err(error) => log_warn("tuning", &format!("BIOS 设置备注未载入: {error:#}")),
        }
    }

    if config.print_events {
        log_info("recorder", &format!("session started: {session_id}"));
    }

    let mut probe_shutdown_tx = None;
    let mut probe_task = None;
    let mut probe_events_rx = None;
    let mut probe_sample_count = 0usize;
    let cpu_brand = probe_bootstrap::current_cpu_brand_hint();
    let expects_cpu_temperature = probe_bootstrap::is_amd_cpu(&cpu_brand);
    let mut cpu_temperature_missing = false;

    if config.enable_probe {
        let mut bootstrap_runner = SystemAmdSdkBootstrapRunner;
        if let Err(error) = probe_bootstrap::ensure_amd_sdk_ready(&cpu_brand, &config.probe_command, &mut bootstrap_runner) {
            log_warn("bootstrap", &format!("AMD SDK bootstrap unavailable: {error:#}"));
        }

        let probe_interval_ms = config.probe_interval_ms.to_string();
        let probe_args = probe_bootstrap::build_probe_args(
            &config.probe_command,
            &["--interval-ms", probe_interval_ms.as_str()],
        );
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

    // 定时器和 Ctrl+C 监听都放在循环外，避免被探针事件反复重置。
    let poll_interval = Duration::from_millis(config.poll_interval_ms.max(1));
    let mut poll_timer = interval_at(Instant::now() + poll_interval, poll_interval);
    poll_timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut hardware_errors_rx =
        spawn_hardware_error_watcher(started_at, topology.clone());
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);

    loop {
        tokio::select! {
            _ = &mut ctrl_c => {
                if let Some(shutdown_tx) = probe_shutdown_tx.take() {
                    let _ = shutdown_tx.send(true);
                }
                if let Some(task) = probe_task.take() {
                    let _ = task.await;
                }

                match read_hardware_errors(started_at, Utc::now(), &topology) {
                    Ok(errors) => record_hardware_errors(&conn, &session_id, &errors)?,
                    Err(error) => log_warn("whea", &format!("{error:#}")),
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

                        let was_missing = cpu_temperature_missing;
                        cpu_temperature_missing =
                            expects_cpu_temperature && !has_valid_cpu_temperature(&envelope.samples);
                        if cpu_temperature_missing && !was_missing {
                            log_warn("probe", "未读到有效的 CPU 温度，硬件探针标记为 degraded");
                        }

                        probe_sample_count += envelope.samples.len();
                        insert_telemetry_batch(
                            &conn,
                            &session_id,
                            &envelope.timestamp_utc,
                            &envelope.samples,
                        )?;

                        if probe_sample_count > 0 {
                            let status = resolve_probe_status(if cpu_temperature_missing {
                                ProbeBatchOutcome::MissingCpuTemperature
                            } else {
                                ProbeBatchOutcome::IngestedSamples {
                                    sample_count: probe_sample_count,
                                }
                            });
                            set_hardware_probe_status(&runtime_status, status).await;
                            update_session_probe_status(&conn, &session_id, status)?;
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
            Some(errors) = hardware_errors_rx.recv() => {
                record_hardware_errors(&conn, &session_id, &errors)?;
            }
            _ = poll_timer.tick() => {
                let now = Utc::now().to_rfc3339();
                let current = take_process_snapshot(&mut system);
                let transaction = conn.unchecked_transaction()?;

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

                transaction.commit()?;
                previous = current;
            }
        }
    }
}

fn load_tuning_profile_file(path: &str) -> anyhow::Result<TuningProfile> {
    let content = std::fs::read_to_string(path).with_context(|| format!("无法读取 {path}"))?;
    let profile = serde_json::from_str::<TuningProfile>(content.trim_start_matches('\u{feff}'))
        .with_context(|| format!("{path} 格式不正确"))?;
    profile.validate().map_err(anyhow::Error::msg)?;
    Ok(profile)
}

fn read_hardware_errors(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    topology: &CpuTopology,
) -> anyhow::Result<Vec<HardwareError>> {
    Ok(parse_hardware_errors(&query_event_xml(start, end)?, topology))
}

fn record_hardware_errors(
    conn: &rusqlite::Connection,
    session_id: &str,
    errors: &[HardwareError],
) -> anyhow::Result<()> {
    let inserted = insert_hardware_errors(conn, session_id, errors)?;
    if inserted > 0 {
        log_warn("whea", &format!("检测到 {inserted} 条新的硬件错误 (WHEA)"));
    }
    Ok(())
}

fn recover_crash_hardware_errors(
    conn: &rusqlite::Connection,
    topology: &CpuTopology,
) -> anyhow::Result<()> {
    let Some((session_id, started_at_utc, last_active_at_utc)) = load_last_incomplete_session(conn)? else {
        return Ok(());
    };
    let start = DateTime::parse_from_rfc3339(&started_at_utc)?.with_timezone(&Utc);
    let last_active_at = DateTime::parse_from_rfc3339(&last_active_at_utc)?.with_timezone(&Utc);
    let end = (last_active_at + chrono::Duration::minutes(CRASH_HARDWARE_ERROR_WINDOW_MINUTES))
        .min(Utc::now());
    record_hardware_errors(conn, &session_id, &read_hardware_errors(start, end, topology)?)
}

fn spawn_hardware_error_watcher(
    started_at: DateTime<Utc>,
    topology: CpuTopology,
) -> mpsc::UnboundedReceiver<Vec<HardwareError>> {
    let (errors_tx, errors_rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut timer = interval_at(
            Instant::now() + HARDWARE_ERROR_POLL_INTERVAL,
            HARDWARE_ERROR_POLL_INTERVAL,
        );
        loop {
            timer.tick().await;
            let topology = topology.clone();
            let result = tokio::task::spawn_blocking(move || {
                read_hardware_errors(started_at, Utc::now(), &topology)
            })
            .await;
            match result {
                Ok(Ok(errors)) if errors.is_empty() => {}
                Ok(Ok(errors)) => {
                    if errors_tx.send(errors).is_err() {
                        return;
                    }
                }
                Ok(Err(error)) => {
                    log_warn("whea", &format!("hardware error watcher stopped: {error:#}"));
                    return;
                }
                Err(_) => return,
            }
        }
    });
    errors_rx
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
