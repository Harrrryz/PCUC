use pcuc_contracts::MetricSample;

const CPU_TEMPERATURE_KEYS: [&str; 2] = ["cpu.package.temp", "raw.temperature.core_(tctl_tdie)"];

pub enum ProbeBatchOutcome {
    Disabled,
    IngestedSamples { sample_count: usize },
    MissingCpuTemperature,
    Failed,
}

pub fn resolve_probe_status(outcome: ProbeBatchOutcome) -> &'static str {
    match outcome {
        ProbeBatchOutcome::Disabled => "disabled",
        ProbeBatchOutcome::IngestedSamples { sample_count } if sample_count > 0 => "healthy",
        ProbeBatchOutcome::IngestedSamples { .. }
        | ProbeBatchOutcome::MissingCpuTemperature
        | ProbeBatchOutcome::Failed => "degraded",
    }
}

pub fn has_valid_cpu_temperature(samples: &[MetricSample]) -> bool {
    samples.iter().any(|sample| {
        CPU_TEMPERATURE_KEYS.contains(&sample.key.as_str())
            && sample.quality_flag == "valid"
            && sample.value > 0.0
    })
}
