use pcuc_contracts::{MetricSample, ProbeEnvelope, SessionSummary};

#[test]
fn metric_sample_roundtrip() {
    let envelope = ProbeEnvelope {
        timestamp_utc: "2026-04-16T20:00:00Z".into(),
        source: "hardware-probe".into(),
        samples: vec![MetricSample {
            key: "cpu.package.temp".into(),
            value: 67.5,
            unit: "C".into(),
            quality_flag: "valid".into(),
        }],
    };

    let json = serde_json::to_string(&envelope).unwrap();
    assert!(json.contains("\"hardware-probe\""));
    assert!(json.contains("\"cpu.package.temp\""));

    let decoded: ProbeEnvelope = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.samples[0].unit, "C");
    assert_eq!(decoded.samples[0].quality_flag, "valid");
}

#[test]
fn metric_sample_defaults_quality_flag_when_missing_from_json() {
    let json = r#"{
        "timestamp_utc": "2026-04-16T20:00:00Z",
        "source": "hardware-probe",
        "samples": [
            {
                "key": "cpu.package.temp",
                "value": 67.5,
                "unit": "C"
            }
        ]
    }"#;

    let decoded: ProbeEnvelope = serde_json::from_str(json).unwrap();
    assert_eq!(decoded.samples[0].quality_flag, "valid");
}

#[test]
fn session_summary_roundtrip_includes_probe_status_and_end_reason() {
    let summary = SessionSummary {
        session_id: "session-1".into(),
        started_at_utc: "2026-04-16T20:00:00Z".into(),
        ended_at_utc: Some("2026-04-16T20:05:00Z".into()),
        probe_status: "degraded".into(),
        end_reason: "completed".into(),
    };

    let json = serde_json::to_string(&summary).unwrap();
    assert!(json.contains("\"probe_status\":\"degraded\""));
    assert!(json.contains("\"end_reason\":\"completed\""));

    let decoded: SessionSummary = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.probe_status, "degraded");
    assert_eq!(decoded.end_reason, "completed");
}
