use recorder_agent::probe::client::{parse_probe_line, pump_probe_lines, spawn_probe};

#[test]
fn parses_probe_line() {
    let line = r#"{"timestamp_utc":"2026-04-16T20:00:00Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":67.5,"unit":"C"}]}"#;

    let envelope = parse_probe_line(line).unwrap();

    assert_eq!(envelope.source, "hardware-probe");
    assert_eq!(envelope.samples[0].key, "cpu.package.temp");
}

#[tokio::test]
async fn pumps_probe_lines_until_process_exit() {
    let script = r#"
import sys
import time

print('{"timestamp_utc":"2026-04-16T20:00:00Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":67.5,"unit":"C"}]}')
sys.stdout.flush()
time.sleep(0.1)
print('{"timestamp_utc":"2026-04-16T20:00:01Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":68.5,"unit":"C"}]}')
sys.stdout.flush()
"#;

    let mut child = spawn_probe("python3", &["-c", script]).await.unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut values = Vec::new();

    let envelope_count = pump_probe_lines(stdout, |envelope| {
        values.push(envelope.samples[0].value);
        Ok(())
    })
    .await
    .unwrap();

    let exit_status = child.wait().await.unwrap();

    assert!(exit_status.success());
    assert_eq!(envelope_count, 2);
    assert_eq!(values, vec![67.5, 68.5]);
}
