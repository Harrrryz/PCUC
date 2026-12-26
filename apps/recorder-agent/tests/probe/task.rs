use std::{fs, path::Path, time::Duration};

use recorder_agent::probe::task::{spawn_probe_task, ProbeTaskEvent};
use tempfile::tempdir;
use tokio::{
    sync::{mpsc, watch},
    time::timeout,
};

const VALID_LINE: &str = r#"{"timestamp_utc":"2026-04-16T20:00:00Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":67.5,"unit":"C"}]}"#;

fn write_probe(directory: &Path, output: &str, stay_alive: bool) -> (String, Vec<String>) {
    let output_path = directory.join("output.txt");
    fs::write(&output_path, output).unwrap();

    if cfg!(windows) {
        let script_path = directory.join("probe.cmd");
        let wait = if stay_alive { "ping -n 6 127.0.0.1 >nul\r\n" } else { "" };
        fs::write(
            &script_path,
            format!("@echo off\r\ntype \"{}\"\r\n{wait}", output_path.display()),
        )
        .unwrap();
        (script_path.to_string_lossy().to_string(), vec![])
    } else {
        let wait = if stay_alive { "; sleep 5" } else { "" };
        (
            "sh".to_string(),
            vec!["-c".to_string(), format!("cat '{}'{wait}", output_path.display())],
        )
    }
}

#[tokio::test]
async fn restarts_probe_after_it_exits() {
    let directory = tempdir().unwrap();
    let (command, args) = write_probe(directory.path(), &format!("{VALID_LINE}\n"), false);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let task = spawn_probe_task(command, args, event_tx, shutdown_rx);

    let mut kinds = Vec::new();
    while kinds.len() < 3 {
        let event = timeout(Duration::from_secs(10), event_rx.recv()).await.unwrap().unwrap();
        kinds.push(matches!(event, ProbeTaskEvent::Envelope(_)));
    }

    assert_eq!(kinds, vec![true, false, true]);
    shutdown_tx.send(true).unwrap();
    timeout(Duration::from_secs(3), task).await.unwrap().unwrap();
}

#[tokio::test]
async fn keeps_reading_after_invalid_line_and_stops_promptly() {
    let directory = tempdir().unwrap();
    let (command, args) =
        write_probe(directory.path(), &format!("not-json\n{VALID_LINE}\n"), true);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let task = spawn_probe_task(command, args, event_tx, shutdown_rx);

    let first = timeout(Duration::from_secs(10), event_rx.recv()).await.unwrap().unwrap();
    let second = timeout(Duration::from_secs(10), event_rx.recv()).await.unwrap().unwrap();
    assert!(matches!(first, ProbeTaskEvent::Degraded));
    assert!(matches!(second, ProbeTaskEvent::Envelope(_)));

    shutdown_tx.send(true).unwrap();
    timeout(Duration::from_secs(3), task).await.unwrap().unwrap();
}
