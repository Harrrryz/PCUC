use recorder_agent::probe::bootstrap::{ensure_amd_sdk_ready, AmdSdkBootstrapRunner};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Check(Vec<String>),
    ElevatedBootstrap(Vec<String>),
}

struct FakeRunner {
    calls: Vec<Call>,
    check_results: Vec<i32>,
    bootstrap_results: Vec<i32>,
}

impl FakeRunner {
    fn new(check_results: Vec<i32>, bootstrap_results: Vec<i32>) -> Self {
        Self {
            calls: Vec::new(),
            check_results,
            bootstrap_results,
        }
    }
}

impl AmdSdkBootstrapRunner for FakeRunner {
    fn check_amd_sdk(&mut self, probe_command: &str, args: &[&str]) -> anyhow::Result<i32> {
        self.calls.push(Call::Check(
            std::iter::once(probe_command.to_string())
                .chain(args.iter().map(|value| value.to_string()))
                .collect(),
        ));

        Ok(self.check_results.remove(0))
    }

    fn bootstrap_amd_sdk_elevated(&mut self, probe_command: &str, args: &[&str]) -> anyhow::Result<i32> {
        self.calls.push(Call::ElevatedBootstrap(
            std::iter::once(probe_command.to_string())
                .chain(args.iter().map(|value| value.to_string()))
                .collect(),
        ));

        Ok(self.bootstrap_results.remove(0))
    }
}

#[test]
fn skips_bootstrap_for_non_amd_cpu() {
    let mut runner = FakeRunner::new(vec![], vec![]);

    ensure_amd_sdk_ready("Intel(R) Core(TM) Ultra 9", "dotnet", &mut runner).unwrap();

    assert!(runner.calls.is_empty());
}

#[test]
fn accepts_ready_status_without_elevation() {
    let mut runner = FakeRunner::new(vec![0], vec![]);

    ensure_amd_sdk_ready("AMD Ryzen 9 9900X", "dotnet", &mut runner).unwrap();

    assert_eq!(
        runner.calls,
        vec![Call::Check(vec![
            "dotnet".into(),
            "run".into(),
            "--project".into(),
            "apps/hardware-probe/PCUCHardwareProbe.csproj".into(),
            "--".into(),
            "--check-amd-sdk".into(),
        ])]
    );
}

#[test]
fn runs_elevated_bootstrap_once_when_status_requires_it() {
    let mut runner = FakeRunner::new(vec![10, 0], vec![0]);

    ensure_amd_sdk_ready("AMD Ryzen 9 9900X", "dotnet", &mut runner).unwrap();

    assert_eq!(
        runner.calls,
        vec![
            Call::Check(vec![
                "dotnet".into(),
                "run".into(),
                "--project".into(),
                "apps/hardware-probe/PCUCHardwareProbe.csproj".into(),
                "--".into(),
                "--check-amd-sdk".into(),
            ]),
            Call::ElevatedBootstrap(vec![
                "dotnet".into(),
                "run".into(),
                "--project".into(),
                "apps/hardware-probe/PCUCHardwareProbe.csproj".into(),
                "--".into(),
                "--bootstrap-amd-sdk".into(),
            ]),
            Call::Check(vec![
                "dotnet".into(),
                "run".into(),
                "--project".into(),
                "apps/hardware-probe/PCUCHardwareProbe.csproj".into(),
                "--".into(),
                "--check-amd-sdk".into(),
            ]),
        ]
    );
}

#[test]
fn returns_error_when_bundled_sdk_assets_are_missing() {
    let mut runner = FakeRunner::new(vec![11], vec![]);

    let error = ensure_amd_sdk_ready("AMD Ryzen 9 9900X", "dotnet", &mut runner).unwrap_err();

    assert!(error.to_string().contains("bundled AMD Ryzen Master SDK assets"));
}
