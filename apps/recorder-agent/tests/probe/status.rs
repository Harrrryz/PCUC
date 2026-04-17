use recorder_agent::probe::status::{resolve_probe_status, ProbeBatchOutcome};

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
