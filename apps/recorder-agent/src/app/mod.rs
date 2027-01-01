pub mod runtime_status;

use std::{collections::BTreeMap, net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::Context;
use axum::serve;
use chrono::{DateTime, Utc};
use tokio::{
    net::TcpListener,
    sync::{mpsc, watch},
    time::{interval_at, Instant, MissedTickBehavior},
};

use crate::{
    api::build_router_with_shutdown,
    app::runtime_status::{RecorderRuntimeStatus, SharedRecorderRuntimeStatus},
    config::AppConfig,
    db::open_database,
    events::{
        foreground_tracker::ForegroundTracker,
        gpu_usage::GpuUsageMonitor,
        process_diff::diff_processes,
        process_exits::{CountedCpu, ProcessExitMonitor},
        process_scan::ProcessScanner,
        process_watcher::{select_app_samples, AppIdentityCache, ProcessSnapshot},
        window_watcher::{
            current_foreground_window,
            has_interactive_desktop,
            ForegroundWindowSnapshot,
        },
    },
    hardware::{
        topology::{detect_topology, CpuTopology},
        whea::{has_unexpected_restart, parse_hardware_errors, query_event_xml, HardwareError},
    },
    probe::{
        bootstrap::{self as probe_bootstrap, SystemAmdSdkBootstrapRunner},
        core_offsets::read_core_offsets,
        status::{has_valid_cpu_temperature, resolve_probe_status, ProbeBatchOutcome},
        task::{spawn_probe_task, ProbeTaskEvent},
    },
    session::{
        live::{
            end_foreground_activity,
            finish_recording,
            load_live_state,
            prepare_live_session,
            prune_live_session,
            LIVE_MAX_BYTES,
            LIVE_RETENTION_HOURS,
            LIVE_SESSION_ID,
        },
        models::make_window_event,
        storage::{
            insert_event,
            insert_app_sample,
            delete_sessions_ended_before,
            insert_telemetry_batch,
            recover_incomplete_sessions,
            update_session_probe_status,
        },
        tuning::TuningProfile,
        tuning_storage::{
            insert_hardware_errors,
            load_last_incomplete_session,
            load_tuning_profile,
            save_tuning_profile,
        },
    },
    stability::storage::{load_unfinished_test, recover_test},
    support::{
        child_processes::end_children_with_this_process,
        logging::{log_error, log_info, log_warn},
    },
    taskbar::{settings::load_settings as load_taskbar_settings, Taskbar, TaskbarView},
};

const PROCESS_RESOURCE_TOP_N: usize = 5;
const PROCESS_EXIT_SESSION: &str = "PCUC Process Exits";
const LIVE_PRUNE_INTERVAL: Duration = Duration::from_secs(60);
const HARDWARE_ERROR_POLL_INTERVAL: Duration = Duration::from_secs(10);
/// 严重错误可能在死机重启后才写入日志，因此补录时多看一段时间。
const CRASH_HARDWARE_ERROR_WINDOW_MINUTES: i64 = 30;

/// 只提供已有录制的读取接口，不采集也不新增录制。
pub async fn serve_recordings(config: AppConfig) -> anyhow::Result<()> {
    let db_path = PathBuf::from(&config.db_path);
    anyhow::ensure!(db_path.is_file(), "database not found: {}", db_path.display());
    let listener = bind_api(config.api_port).await?;
    drop(open_database(&db_path)?);

    let (shutdown_tx, mut shutdown_rx) = mpsc::channel(1);
    let router = build_router_with_shutdown(db_path, new_runtime_status(&config), Some(shutdown_tx));
    log_info("api", &format!("view only: http://127.0.0.1:{}", config.api_port));
    tokio::select! {
        result = serve(listener, router) => result?,
        _ = tokio::signal::ctrl_c() => {}
        _ = shutdown_rx.recv() => {}
    }
    Ok(())
}

async fn bind_api(port: u16) -> anyhow::Result<TcpListener> {
    TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))
        .await
        .with_context(|| format!("port {port} is not available; another program may be using it"))
}

pub async fn run(config: AppConfig) -> anyhow::Result<()> {
    // 录制器崩溃后如果探针还在运行，会一直占着端口，导致录制器无法重新启动。
    if let Err(error) = end_children_with_this_process() {
        log_warn("recorder", &format!("child processes will not exit with the recorder: {error:#}"));
    }
    let db_path = PathBuf::from(&config.db_path);
    let runtime_status = new_runtime_status(&config);
    let listener = bind_api(config.api_port).await?;
    // 先完成建库和升级再开放接口，避免读到转换中的数据。
    let conn = open_database(&db_path)?;
    let router_db_path = db_path.clone();
    let (stop_tx, mut stop_rx) = mpsc::channel(1);
    let router = build_router_with_shutdown(router_db_path, runtime_status.clone(), Some(stop_tx));
    tokio::spawn(async move {
        if let Err(error) = serve(listener, router).await {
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
            log_info("db", &format!("deleted {deleted} recordings older than {retain_days} days"));
        }
    }

    let session_id = LIVE_SESSION_ID.to_string();
    let started_at = Utc::now();
    let recovered = prepare_live_session(&conn, &started_at.to_rfc3339(), &topology.cores)?;
    if let Some(recovered) = &recovered {
        log_info("recorder", &format!("saved the interrupted recording: {recovered}"));
    }
    recover_interrupted_test(&conn, recovered.as_deref())?;
    prune_live(&conn)?;
    if config.print_events {
        log_info("recorder", "live logging started");
    }

    let mut probe_shutdown_tx = None;
    let mut probe_task = None;
    let mut probe_events_rx = None;
    let mut probe_sample_count = 0usize;
    let cpu_brand = probe_bootstrap::current_cpu_brand_hint();
    let is_amd = probe_bootstrap::is_amd_cpu(&cpu_brand);
    let expects_cpu_temperature = is_amd || probe_bootstrap::is_intel_cpu(&cpu_brand);
    let mut cpu_temperature_missing = false;
    let mut detected_offsets = None;

    if config.enable_probe {
        let mut bootstrap_runner = SystemAmdSdkBootstrapRunner;
        if let Err(error) = probe_bootstrap::ensure_amd_sdk_ready(&cpu_brand, &config.probe_command, &mut bootstrap_runner) {
            log_warn("bootstrap", &format!("AMD SDK bootstrap unavailable: {error:#}"));
        }
        if is_amd {
            detected_offsets = read_core_offsets(&config.probe_command, &topology.cores)
                .await
                .inspect_err(|error| log_warn("tuning", &format!("core offsets not available: {error:#}")))
                .ok();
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

    let file_profile = config.tuning_profile_path.as_deref().and_then(|path| {
        load_tuning_profile_file(path)
            .inspect_err(|error| log_warn("tuning", &format!("BIOS notes not loaded: {error:#}")))
            .ok()
    });
    let profile = TuningProfile::resolve(
        load_tuning_profile(&conn, &session_id)?,
        file_profile,
        detected_offsets,
        &started_at.to_rfc3339(),
    );
    save_tuning_profile(&conn, &session_id, &profile)?;

    if cfg!(windows) && !has_interactive_desktop() {
        log_warn("window", "this session has no desktop access (started over SSH?), so window information is unavailable; start with -Desktop");
    }

    let mut process_scanner = ProcessScanner::default();
    let mut previous = BTreeMap::new();
    let mut previous_poll = Instant::now();
    let mut app_identities = AppIdentityCache::default();
    let gpu_monitor = GpuUsageMonitor::start();
    let mut counted_cpu = CountedCpu::default();
    let exit_monitor = ProcessExitMonitor::start(PROCESS_EXIT_SESSION)
        .inspect_err(|error| log_warn("process", &format!("programs that run very briefly will be missed: {error:#}")))
        .ok();
    let mut foreground_tracker = ForegroundTracker::default();
    let mut taskbar = Taskbar::start(config.api_port)
        .inspect_err(|error| log_warn("taskbar", &format!("numbers on the taskbar not available: {error:#}")))
        .ok();

    // 定时器和 Ctrl+C 监听都放在循环外，避免被探针事件反复重置。
    let poll_interval = Duration::from_millis(config.poll_interval_ms.max(1));
    let mut poll_timer = interval_at(Instant::now() + poll_interval, poll_interval);
    poll_timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut prune_timer = interval_at(Instant::now() + LIVE_PRUNE_INTERVAL, LIVE_PRUNE_INTERVAL);
    let mut is_paused = load_live_state(&conn)?.is_paused;
    let mut hardware_errors_rx =
        spawn_hardware_error_watcher(started_at, topology.clone());
    let stop_requested = async {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            Some(()) = stop_rx.recv() => {}
        }
    };
    tokio::pin!(stop_requested);

    loop {
        tokio::select! {
            _ = &mut stop_requested => {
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
                if let Some(saved) = finish_recording(&conn, Some(&ended_at_utc), "completed")? {
                    log_info("recorder", &format!("recording saved: {saved}"));
                }
                end_foreground_activity(&conn, &ended_at_utc)?;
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

                        show_on_taskbar(&conn, taskbar.as_mut(), &envelope.samples)?;
                        let was_missing = cpu_temperature_missing;
                        cpu_temperature_missing =
                            expects_cpu_temperature && !has_valid_cpu_temperature(&envelope.samples);
                        if cpu_temperature_missing && !was_missing {
                            log_warn("probe", "no valid CPU temperature; hardware probe marked as degraded");
                        }

                        probe_sample_count += envelope.samples.len();
                        if !is_paused {
                            insert_telemetry_batch(
                                &conn,
                                &session_id,
                                &envelope.timestamp_utc,
                                &envelope.samples,
                            )?;
                        }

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
                        show_on_taskbar(&conn, taskbar.as_mut(), &[])?;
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
            _ = prune_timer.tick() => prune_live(&conn)?,
            _ = poll_timer.tick() => {
                let polled_at = Utc::now();
                let now = polled_at.to_rfc3339();
                let current = match process_scanner.scan() {
                    Ok(current) => current,
                    Err(error) => {
                        log_warn("process", &format!("process scan failed: {error:#}"));
                        continue;
                    }
                };
                let elapsed = previous_poll.elapsed();
                previous_poll += elapsed;
                counted_cpu.observe(&current, &previous, elapsed);
                let exited = exit_monitor.as_ref().map(ProcessExitMonitor::drain).unwrap_or_default();
                let was_paused = is_paused;
                is_paused = load_live_state(&conn)?.is_paused;
                if is_paused {
                    if !was_paused {
                        end_foreground_activity(&conn, &now)?;
                        foreground_tracker = ForegroundTracker::default();
                    }
                    previous = current;
                    continue;
                }
                let transaction = conn.unchecked_transaction()?;

                for event in diff_processes(&now, &previous, &current) {
                    persist_event(&conn, &session_id, &event)?;
                    if config.print_events {
                        log_info("events", &format!("event: {:?}", event));
                    }
                }

                let foreground_window = current_foreground_window();
                let mut event = build_foreground_window_event(&now, &foreground_window, &current);
                let changed_at = foreground_window
                    .is_app_window
                    .then(|| {
                        foreground_tracker.observe(polled_at, &event.process_name, event.pid, &event.details)
                    })
                    .flatten();
                if let Some(changed_at) = changed_at {
                    event.timestamp_utc = changed_at.to_rfc3339();
                    persist_event(&conn, &session_id, &event)?;

                    if config.print_events {
                        log_info(
                            "window",
                            &format!("foreground window changed: {}", foreground_window.title),
                        );
                    }

                }

                // 已经退出的程序只算进这次的占用，不当作还在运行。
                let mut busy = current.clone();
                counted_cpu.add_missed(&mut busy, exited, elapsed);
                app_identities.retain_running(&busy);
                for sample in select_app_samples(
                    &busy,
                    PROCESS_RESOURCE_TOP_N,
                    PROCESS_RESOURCE_TOP_N,
                    gpu_monitor.latest().as_ref(),
                    |pid, process| app_identities.resolve(pid, process),
                ) {
                    insert_app_sample(&conn, &session_id, &now, &sample)?;
                }
                transaction.commit()?;
                previous = current;
            }
        }
    }
}

fn show_on_taskbar(
    conn: &rusqlite::Connection,
    taskbar: Option<&mut Taskbar>,
    samples: &[pcuc_contracts::MetricSample],
) -> anyhow::Result<()> {
    if let Some(taskbar) = taskbar {
        taskbar.show(TaskbarView::new(&load_taskbar_settings(conn)?.items, samples));
    }
    Ok(())
}

fn prune_live(conn: &rusqlite::Connection) -> anyhow::Result<()> {
    let cutoff = Utc::now() - chrono::Duration::hours(LIVE_RETENTION_HOURS);
    prune_live_session(conn, &cutoff.to_rfc3339(), LIVE_MAX_BYTES)
}

fn load_tuning_profile_file(path: &str) -> anyhow::Result<TuningProfile> {
    let content = std::fs::read_to_string(path).with_context(|| format!("cannot read {path}"))?;
    let profile = serde_json::from_str::<TuningProfile>(content.trim_start_matches('\u{feff}'))
        .with_context(|| format!("{path} is not in the right format"))?;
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
        log_warn("whea", &format!("{inserted} new hardware or GPU driver errors"));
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

/// 测试没有结束录制器就停了：电脑意外重启算死机，否则只是中断。
fn recover_interrupted_test(conn: &rusqlite::Connection, session_id: Option<&str>) -> anyhow::Result<()> {
    let Some((test_id, started_at_utc)) = load_unfinished_test(conn)? else {
        return Ok(());
    };
    let started_at = DateTime::parse_from_rfc3339(&started_at_utc)?.with_timezone(&Utc);
    let has_crashed = has_unexpected_restart(started_at, Utc::now()).unwrap_or_else(|error| {
        log_warn("stability", &format!("cannot tell whether the last test crashed: {error:#}"));
        false
    });
    recover_test(conn, test_id, has_crashed, session_id)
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
