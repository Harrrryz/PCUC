use std::{collections::BTreeMap, net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::Context;
use axum::serve;
use chrono::Utc;
use sysinfo::System;
use tokio::{net::TcpListener, time::sleep};
use uuid::Uuid;

use crate::{
    api::build_router,
    config::AppConfig,
    db::open_database,
    events::{
        process_diff::diff_processes,
        process_watcher::take_process_snapshot,
        window_watcher::current_window_title,
    },
    models::make_window_event,
    probe_client,
    storage::{insert_event, insert_metric_sample, insert_session, mark_session_ended},
};

pub async fn run(config: AppConfig) -> anyhow::Result<()> {
    let db_path = PathBuf::from(&config.db_path);
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.api_port))).await?;
    let router_db_path = db_path.clone();
    tokio::spawn(async move {
        let _ = serve(listener, build_router(router_db_path)).await;
    });

    let conn = open_database(&db_path)?;

    let session_id = Uuid::new_v4().to_string();
    let started_at_utc = Utc::now().to_rfc3339();
    insert_session(&conn, &session_id, &started_at_utc)?;

    if config.print_events {
        println!("session started: {session_id}");
    }

    if config.enable_probe {
        let probe_interval_ms = config.probe_interval_ms.to_string();
        let probe_args = [
            "run",
            "--project",
            "apps/hardware-probe/PCUCHardwareProbe.csproj",
            "--",
            "--interval-ms",
            probe_interval_ms.as_str(),
        ];

        match probe_client::spawn_probe(&config.probe_command, &probe_args).await {
            Ok(child) => {
                match probe_client::read_probe_lines(child, config.probe_batch_count).await {
                    Ok(envelopes) => {
                        for envelope in envelopes {
                            if config.print_events {
                                println!("probe sample batch: {}", envelope.samples.len());
                            }

                            for sample in envelope.samples {
                                insert_metric_sample(
                                    &conn,
                                    &session_id,
                                    &envelope.timestamp_utc,
                                    &sample.key,
                                    sample.value,
                                    &sample.unit,
                                    &sample.quality_flag,
                                )?;
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("hardware probe stream failed: {error:#}");
                    }
                }
            }
            Err(error) => {
                eprintln!("hardware probe unavailable: {error:#}");
            }
        }
    }

    let mut system = System::new_all();
    let mut previous = BTreeMap::new();
    let mut last_window_title = String::new();

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                let ended_at_utc = Utc::now().to_rfc3339();
                mark_session_ended(&conn, &session_id, &ended_at_utc)?;
                if config.print_events {
                    println!("session ended: {session_id}");
                }
                return Ok(());
            }
            _ = sleep(Duration::from_millis(config.poll_interval_ms)) => {
                let now = Utc::now().to_rfc3339();
                let current = take_process_snapshot(&mut system);

                for event in diff_processes(&now, &previous, &current) {
                    persist_event(&conn, &session_id, &event)?;
                    if config.print_events {
                        println!("event: {:?}", event);
                    }
                }

                let title = current_window_title();
                if title != last_window_title {
                    let event = make_window_event(&now, title.clone());
                    persist_event(&conn, &session_id, &event)?;

                    if config.print_events {
                        println!("foreground window changed: {title}");
                    }

                    last_window_title = title;
                }

                previous = current;
            }
        }
    }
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
