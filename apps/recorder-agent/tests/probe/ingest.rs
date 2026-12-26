use recorder_agent::probe::client::{parse_probe_line, pump_probe_lines};

#[test]
fn parses_probe_line() {
    let line = r#"{"timestamp_utc":"2026-04-16T20:00:00Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":67.5,"unit":"C"}]}"#;

    let envelope = parse_probe_line(line).unwrap();

    assert_eq!(envelope.source, "hardware-probe");
    assert_eq!(envelope.samples[0].key, "cpu.package.temp");
}

#[tokio::test]
async fn pumps_probe_lines_and_reports_invalid_ones_without_stopping() {
    let output = concat!(
        r#"{"timestamp_utc":"2026-04-16T20:00:00Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":67.5,"unit":"C"}]}"#,
        "\nnot-json\n\n",
        r#"{"timestamp_utc":"2026-04-16T20:00:01Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":68.5,"unit":"C"}]}"#,
        "\n",
    );
    let mut values = Vec::new();
    let mut invalid_count = 0;

    let envelope_count = pump_probe_lines(output.as_bytes(), |line| {
        match line {
            Ok(envelope) => values.push(envelope.samples[0].value),
            Err(_) => invalid_count += 1,
        }
        Ok(())
    })
    .await
    .unwrap();

    assert_eq!(envelope_count, 2);
    assert_eq!(values, vec![67.5, 68.5]);
    assert_eq!(invalid_count, 1);
}
