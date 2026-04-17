use recorder_agent::probe_client::parse_probe_line;

#[test]
fn parses_probe_line() {
    let line = r#"{"timestamp_utc":"2026-04-16T20:00:00Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":67.5,"unit":"C"}]}"#;

    let envelope = parse_probe_line(line).unwrap();

    assert_eq!(envelope.source, "hardware-probe");
    assert_eq!(envelope.samples[0].key, "cpu.package.temp");
}
