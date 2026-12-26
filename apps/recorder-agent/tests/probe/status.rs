use pcuc_contracts::MetricSample;
use recorder_agent::probe::status::{
    has_valid_cpu_temperature, resolve_probe_status, ProbeBatchOutcome,
};

fn sample(key: &str, value: f64, quality_flag: &str) -> MetricSample {
    MetricSample {
        key: key.into(),
        value,
        unit: "C".into(),
        quality_flag: quality_flag.into(),
    }
}

#[test]
fn marks_probe_as_degraded_when_cpu_temperature_is_missing() {
    let status = resolve_probe_status(ProbeBatchOutcome::MissingCpuTemperature);

    assert_eq!(status, "degraded");
}

#[test]
fn accepts_valid_cpu_temperature_from_either_source() {
    assert!(has_valid_cpu_temperature(&[sample("cpu.package.temp", 51.0, "valid")]));
    assert!(has_valid_cpu_temperature(&[sample(
        "raw.temperature.core_(tctl_tdie)",
        54.6,
        "valid"
    )]));
}

#[test]
fn rejects_batches_without_usable_cpu_temperature() {
    assert!(!has_valid_cpu_temperature(&[
        sample("raw.temperature.core_(tctl_tdie)", 0.0, "invalid_zero"),
        sample("gpu.core.temp", 42.0, "valid"),
    ]));
}

#[test]
fn marks_probe_as_disabled_when_sampling_is_off() {
    let status = resolve_probe_status(ProbeBatchOutcome::Disabled);

    assert_eq!(status, "disabled");
}

#[test]
fn marks_probe_as_healthy_when_samples_are_ingested() {
    let status = resolve_probe_status(ProbeBatchOutcome::IngestedSamples { sample_count: 3 });

    assert_eq!(status, "healthy");
}

#[test]
fn marks_probe_as_degraded_when_no_samples_are_ingested() {
    let status = resolve_probe_status(ProbeBatchOutcome::IngestedSamples { sample_count: 0 });

    assert_eq!(status, "degraded");
}

#[test]
fn marks_probe_as_degraded_when_probe_fails() {
    let status = resolve_probe_status(ProbeBatchOutcome::Failed);

    assert_eq!(status, "degraded");
}
