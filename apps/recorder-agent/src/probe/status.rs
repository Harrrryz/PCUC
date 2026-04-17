pub enum ProbeBatchOutcome {
    Disabled,
    IngestedSamples { sample_count: usize },
    Failed,
}

pub fn resolve_probe_status(outcome: ProbeBatchOutcome) -> &'static str {
    match outcome {
        ProbeBatchOutcome::Disabled => "disabled",
        ProbeBatchOutcome::IngestedSamples { sample_count } if sample_count > 0 => "healthy",
        ProbeBatchOutcome::IngestedSamples { .. } | ProbeBatchOutcome::Failed => "degraded",
    }
}
