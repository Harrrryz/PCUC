use pcuc_contracts::{MetricSample, ProbeEnvelope};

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
