use recorder_agent::session::{
    models::{make_session_summary, Device, PersistedProcessSample, PersistedTelemetrySample, SessionTimeline},
    review::{
        build_analysis_bundle,
        build_app_lane_collection,
        build_ranking_panel,
        build_review_overview,
        build_review_window,
        find_usage_increases,
        ReviewTimeRange,
    },
};
use pcuc_contracts::{EventRecord, EventType};

fn sample_timeline() -> SessionTimeline {
    SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "R23.exe".to_string(),
                pid: 1001,
                details: "manual launch".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:15Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "foreground-window".to_string(),
                pid: 0,
                details: "Cinebench R23".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:45Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "foreground-window".to_string(),
                pid: 0,
                details: "桌面".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:01:40Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "R23.exe".to_string(),
                pid: 1001,
                details: "manual exit".to_string(),
            },
        ],
        telemetry: vec![
            PersistedTelemetrySample {
                timestamp_utc: "2026-04-16T20:00:02Z".to_string(),
                key: "cpu.package.temp".to_string(),
                value: 65.2,
                unit: "C".to_string(),
                quality_flag: "valid".to_string(),
            },
            PersistedTelemetrySample {
                timestamp_utc: "2026-04-16T20:00:12Z".to_string(),
                key: "cpu.package.temp".to_string(),
                value: 78.4,
                unit: "C".to_string(),
                quality_flag: "valid".to_string(),
            },
            PersistedTelemetrySample {
                timestamp_utc: "2026-04-16T20:00:22Z".to_string(),
                key: "gpu.package.power".to_string(),
                value: 112.6,
                unit: "W".to_string(),
                quality_flag: "valid".to_string(),
            },
        ],
    }
}

fn sample_session() -> pcuc_contracts::SessionSummary {
    make_session_summary(
        "session-1".to_string(),
        "2026-04-16T20:00:00Z".to_string(),
        Some("2026-04-16T20:02:00Z".to_string()),
        "healthy".to_string(),
        "completed".to_string(),
    )
}

fn sample_process_samples() -> Vec<PersistedProcessSample> {
    vec![
        PersistedProcessSample {
            timestamp_utc: "2026-04-16T20:00:05Z".to_string(),
            process_name: "R23.exe".to_string(),
            pid: 1001,
            exe_path: Some("C:/Bench/R23.exe".to_string()),
            parent_pid: Some(500),
            has_window: Some(true),
            cpu_percent: 74.8,
            rss_bytes: 536_870_912,
            sample_reason: "top_cpu".to_string(),
        app_group_key: None,
        app_group_label: None,
        process_count: None,
        gpu_percent: None,
        gpu_engine: None,
        gpu_memory_bytes: None,
        },
        PersistedProcessSample {
            timestamp_utc: "2026-04-16T20:00:08Z".to_string(),
            process_name: "chrome.exe".to_string(),
            pid: 2222,
            exe_path: Some("C:/Program Files/Google/Chrome/chrome.exe".to_string()),
            parent_pid: Some(501),
            has_window: Some(true),
            cpu_percent: 8.5,
            rss_bytes: 1_073_741_824,
            sample_reason: "top_memory".to_string(),
        app_group_key: None,
        app_group_label: None,
        process_count: None,
        gpu_percent: None,
        gpu_engine: None,
        gpu_memory_bytes: None,
        },
    ]
}

fn expected_machine_cpu_percent(raw_cpu_percent: f64) -> String {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let normalized = (raw_cpu_percent / logical_processor_count as f64).clamp(0.0, 100.0);
    format!("{normalized:.1} %")
}

#[test]
fn builds_review_overview_from_existing_timeline_data() {
    let overview = build_review_overview(&sample_session(), &sample_timeline());

    assert_eq!(overview.session_id, "session-1");
    assert_eq!(overview.bounds.start_at_utc, "2026-04-16T20:00:00Z");
    assert_eq!(overview.bounds.end_at_utc, "2026-04-16T20:02:00Z");
    assert_eq!(
        overview.minimap_metric.as_ref().map(|metric| metric.key.as_str()),
        Some("cpu.package.temp")
    );
    assert!(overview
        .metric_summaries
        .iter()
        .any(|summary| summary.key == "gpu.package.power"));
}

#[test]
fn ignores_invalid_zero_temperature_samples_in_review_overview_and_window() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![],
        telemetry: vec![
            PersistedTelemetrySample {
                timestamp_utc: "2026-04-16T20:00:02Z".to_string(),
                key: "raw.temperature.core_(tctl_tdie)".to_string(),
                value: 0.0,
                unit: "C".to_string(),
                quality_flag: "invalid_zero".to_string(),
            },
            PersistedTelemetrySample {
                timestamp_utc: "2026-04-16T20:00:12Z".to_string(),
                key: "gpu.package.power".to_string(),
                value: 112.6,
                unit: "W".to_string(),
                quality_flag: "valid".to_string(),
            },
        ],
    };

    let overview = build_review_overview(&session, &timeline);
    assert_eq!(
        overview.minimap_metric.as_ref().map(|metric| metric.key.as_str()),
        Some("gpu.package.power")
    );
    assert!(!overview
        .metric_summaries
        .iter()
        .any(|summary| summary.key == "raw.temperature.core_(tctl_tdie)"));

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());
    assert!(!window
        .metric_series
        .iter()
        .any(|series| series.key == "raw.temperature.core_(tctl_tdie)"));
    assert!(!window
        .metric_summaries
        .iter()
        .any(|summary| summary.key == "raw.temperature.core_(tctl_tdie)"));
}

#[test]
fn ignores_legacy_zero_tctl_tdie_temperature_samples_without_quality_flag_help() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![],
        telemetry: vec![
            PersistedTelemetrySample {
                timestamp_utc: "2026-04-16T20:00:02Z".to_string(),
                key: "raw.temperature.core_(tctl_tdie)".to_string(),
                value: 0.0,
                unit: "Unknown".to_string(),
                quality_flag: "valid".to_string(),
            },
            PersistedTelemetrySample {
                timestamp_utc: "2026-04-16T20:00:12Z".to_string(),
                key: "gpu.package.power".to_string(),
                value: 112.6,
                unit: "W".to_string(),
                quality_flag: "valid".to_string(),
            },
        ],
    };

    let overview = build_review_overview(&session, &timeline);
    assert_eq!(
        overview.minimap_metric.as_ref().map(|metric| metric.key.as_str()),
        Some("gpu.package.power")
    );
    assert!(!overview
        .metric_summaries
        .iter()
        .any(|summary| summary.key == "raw.temperature.core_(tctl_tdie)"));
}

#[test]
fn builds_review_window_with_visible_metrics_markers_and_anomaly_spans() {
    let window = build_review_window(
        &sample_session(),
        &sample_timeline(),
        &ReviewTimeRange {
            start_at_utc: Some("2026-04-16T20:00:00Z".to_string()),
            end_at_utc: Some("2026-04-16T20:01:00Z".to_string()),
        },
    );

    assert_eq!(window.bounds.start_at_utc, "2026-04-16T20:00:00Z");
    assert_eq!(window.bounds.end_at_utc, "2026-04-16T20:01:00Z");
    assert_eq!(window.markers.len(), 3);
    assert_eq!(window.markers[0].kind, "start");
    assert_eq!(window.markers[0].label, "R23.exe started");
    assert_eq!(window.markers[1].kind, "focus");
    assert_eq!(window.markers[1].label, "Cinebench R23");
    assert_eq!(window.anomaly_spans.len(), 1);
    assert_eq!(window.anomaly_spans[0].label, "CPU temperature rise");
}

#[test]
fn builds_review_window_assigns_unique_marker_ids_when_events_share_identity() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Code.exe".to_string(),
                pid: 2001,
                details: "manual launch".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "Code.exe".to_string(),
                pid: 2001,
                details: "summary.txt - PCUC - Visual Studio Code".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());
    let mut marker_ids = window
        .markers
        .iter()
        .map(|marker| marker.id.as_str())
        .collect::<Vec<_>>();
    let marker_count = marker_ids.len();

    marker_ids.sort_unstable();
    marker_ids.dedup();

    assert_eq!(window.markers.len(), 2);
    assert_eq!(marker_ids.len(), marker_count);
}

#[test]
fn builds_review_window_collapses_initial_snapshot_start_bursts_into_existing_markers() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Code.exe".to_string(),
                pid: 2001,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Code.exe".to_string(),
                pid: 2002,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Feishu.exe".to_string(),
                pid: 3001,
                details: "process appeared in snapshot".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());

    assert_eq!(window.markers.len(), 2);
    assert_eq!(window.markers[0].kind, "start");
    assert_eq!(window.markers[0].label, "Code.exe already running ×2");
    assert_eq!(window.markers[0].pid, None);
    assert_eq!(window.markers[0].details, "Already running when the recording started (2 instances).");
    assert_eq!(window.markers[1].label, "Feishu.exe already running");
    assert_eq!(window.markers[1].pid, Some(3001));
    assert_eq!(window.markers[1].details, "Already running when the recording started.");
}

#[test]
fn builds_review_window_keeps_later_snapshot_starts_as_launch_markers() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Code.exe".to_string(),
                pid: 2001,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Code.exe".to_string(),
                pid: 2002,
                details: "process appeared in snapshot".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());

    assert_eq!(window.markers.len(), 2);
    assert_eq!(window.markers[0].label, "Code.exe already running");
    assert_eq!(window.markers[1].label, "Code.exe started");
    assert_eq!(window.markers[1].pid, Some(2002));
    assert_eq!(window.markers[1].details, "process appeared in snapshot");
}

#[test]
fn builds_review_window_filters_initial_snapshot_existing_markers_to_focused_processes() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "AppleMusic.exe".to_string(),
                pid: 2001,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "AMPLibraryAgent.exe".to_string(),
                pid: 3001,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "AppleMusic.exe".to_string(),
                pid: 2001,
                details: "Apple Music".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());

    assert_eq!(window.markers.len(), 2);
    assert_eq!(window.markers[0].label, "AppleMusic.exe already running");
    assert_eq!(window.markers[1].label, "AppleMusic.exe");
    assert!(window
        .markers
        .iter()
        .all(|marker| marker.process_name != "AMPLibraryAgent.exe"));
}

#[test]
fn builds_review_window_keeps_initial_snapshot_existing_markers_when_no_real_focus_identity_exists() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "degraded".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "AppleMusic.exe".to_string(),
                pid: 2001,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "AMPLibraryAgent.exe".to_string(),
                pid: 3001,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "foreground-window".to_string(),
                pid: 0,
                details: "unsupported-non-windows".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());

    assert_eq!(window.markers.len(), 2);
    let mut labels = window
        .markers
        .iter()
        .map(|marker| marker.label.as_str())
        .collect::<Vec<_>>();
    labels.sort_unstable();

    assert_eq!(labels, vec!["AMPLibraryAgent.exe already running", "AppleMusic.exe already running"]);
}

#[test]
fn builds_review_window_filters_unfocused_runtime_snapshot_churn_from_default_track() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Code.exe".to_string(),
                pid: 2001,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:02Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "Code.exe".to_string(),
                pid: 2001,
                details: "summary.txt - PCUC - Visual Studio Code".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:03Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "docker.exe".to_string(),
                pid: 3001,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:04Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "docker.exe".to_string(),
                pid: 3001,
                details: "process disappeared from snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:05Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Code.exe".to_string(),
                pid: 2002,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "Code.exe".to_string(),
                pid: 2002,
                details: "process disappeared from snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:07Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "Code.exe".to_string(),
                pid: 2001,
                details: "process disappeared from snapshot".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());
    let labels = window
        .markers
        .iter()
        .map(|marker| marker.label.as_str())
        .collect::<Vec<_>>();

    assert_eq!(labels, vec!["Code.exe already running", "Code.exe", "Code.exe exited"]);
    assert!(window
        .markers
        .iter()
        .all(|marker| marker.process_name != "docker.exe"));
    assert!(window
        .markers
        .iter()
        .all(|marker| !(marker.process_name == "Code.exe" && marker.pid == Some(2002))));
}

#[test]
fn builds_analysis_bundle_from_current_review_projection() {
    let session = sample_session();
    let timeline = sample_timeline();
    let overview = build_review_overview(&session, &timeline);
    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());
    let app_lanes = build_app_lane_collection(
        &session,
        &timeline,
        &sample_process_samples(),
        &ReviewTimeRange::default(),
    );
    let rankings = build_ranking_panel(
        &session,
        &timeline,
        &sample_process_samples(),
        &ReviewTimeRange::default(),
    );

    let bundle = build_analysis_bundle(&session, &overview, &window, &app_lanes, &rankings);

    assert_eq!(bundle.session_summary.session_id, "session-1");
    assert_eq!(bundle.metric_summary.items[0].key, "cpu.package.temp");
    assert_eq!(bundle.anomaly_candidates[0].label, "CPU temperature rise");
    assert!(bundle
        .anomaly_candidates[0]
        .evidence_ref_ids
        .contains(&"metric-summary:cpu.package.temp".to_string()));
    assert!(bundle
        .evidence_refs
        .iter()
        .any(|reference| reference.kind == "marker" && reference.label == "R23.exe started"));
}

#[test]
fn builds_review_window_omits_placeholder_focus_markers_from_default_track() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "chrome.exe".to_string(),
                pid: 2001,
                details: "manual launch".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "foreground-window".to_string(),
                pid: 0,
                details: "unsupported-non-windows".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "foreground-window".to_string(),
                pid: 0,
                details: "Chrome".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());

    assert_eq!(window.markers.len(), 2);
    assert_eq!(window.markers[0].label, "chrome.exe started");
    assert_eq!(window.markers[1].kind, "focus");
    assert_eq!(window.markers[1].label, "Chrome");
    assert!(window
        .markers
        .iter()
        .all(|marker| marker.label != "unsupported-non-windows"));
}

#[test]
fn builds_review_window_filters_shell_overlays_and_normalizes_focus_markers_to_process_identity() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "任务切换".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "Code.exe".to_string(),
                pid: 200,
                details: "timeline.json - PCUC - Visual Studio Code".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:30Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "AppleMusic.exe".to_string(),
                pid: 300,
                details: "Apple Music".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());

    assert_eq!(window.markers.len(), 2);
    assert_eq!(window.markers[0].label, "Code.exe");
    assert_eq!(window.markers[1].label, "AppleMusic.exe");
    assert!(window.markers.iter().all(|marker| marker.label != "任务切换"));
    assert!(window
        .markers
        .iter()
        .all(|marker| marker.label != "timeline.json - PCUC - Visual Studio Code"));
    assert!(window.markers.iter().all(|marker| marker.label != "Apple Music"));
}

#[test]
fn builds_review_window_and_app_lanes_filter_explorer_system_tray_overflow() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "系统托盘溢出窗口。".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "Code.exe".to_string(),
                pid: 200,
                details: "timeline.json - PCUC - Visual Studio Code".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());
    let lanes = build_app_lane_collection(&session, &timeline, &[], &ReviewTimeRange::default());

    assert_eq!(window.markers.len(), 1);
    assert_eq!(window.markers[0].label, "Code.exe");
    assert!(window
        .markers
        .iter()
        .all(|marker| marker.details != "系统托盘溢出窗口。"));
    assert!(lanes
        .lanes
        .iter()
        .all(|lane| !(lane.kind == "focus" && lane.label == "explorer.exe")));
    assert!(lanes
        .lanes
        .iter()
        .any(|lane| lane.kind == "focus" && lane.label == "Code.exe"));
}

#[test]
fn builds_app_lanes_does_not_mark_explorer_process_app_like_from_shell_overlay_focus_events() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "shell host".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "系统托盘溢出窗口。".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "shell host exit".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let lanes = build_app_lane_collection(&session, &timeline, &[], &ReviewTimeRange::default());
    let explorer_process_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.kind == "process" && lane.label == "explorer.exe")
        .expect("explorer.exe process lane");

    assert_ne!(explorer_process_lane.is_app_like, Some(true));
    assert!(lanes
        .lanes
        .iter()
        .all(|lane| !(lane.kind == "focus" && lane.label == "explorer.exe")));
}

#[test]
fn builds_review_window_and_app_lanes_filter_explorer_empty_title_focus() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "Code.exe".to_string(),
                pid: 200,
                details: "process appeared in snapshot".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "Code.exe".to_string(),
                pid: 200,
                details: "summary.txt - PCUC - Visual Studio Code".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());
    let lanes = build_app_lane_collection(&session, &timeline, &[], &ReviewTimeRange::default());
    let explorer_process_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.kind == "process" && lane.label == "explorer.exe")
        .expect("explorer.exe process lane");

    assert_eq!(
        window
            .markers
            .iter()
            .map(|marker| marker.label.as_str())
            .collect::<Vec<_>>(),
        vec!["Code.exe already running", "Code.exe"]
    );
    assert!(window
        .markers
        .iter()
        .all(|marker| marker.process_name != "explorer.exe"));
    assert_ne!(explorer_process_lane.is_app_like, Some(true));
    assert!(lanes
        .lanes
        .iter()
        .all(|lane| !(lane.kind == "focus" && lane.label == "explorer.exe")));
}

#[test]
fn builds_app_lanes_does_not_mark_explorer_process_app_like_from_shell_samples_only() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "shell host".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "任务切换".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "shell host exit".to_string(),
            },
        ],
        telemetry: vec![],
    };
    let process_samples = vec![PersistedProcessSample {
        timestamp_utc: "2026-04-16T20:00:12Z".to_string(),
        process_name: "explorer.exe".to_string(),
        pid: 100,
        exe_path: Some("C:/Windows/explorer.exe".to_string()),
        parent_pid: Some(1),
        has_window: Some(true),
        cpu_percent: 12.5,
        rss_bytes: 134_217_728,
        sample_reason: "top_cpu".to_string(),
        app_group_key: None,
        app_group_label: None,
        process_count: None,
        gpu_percent: None,
        gpu_engine: None,
        gpu_memory_bytes: None,
    }];

    let lanes = build_app_lane_collection(&session, &timeline, &process_samples, &ReviewTimeRange::default());
    let explorer_process_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.kind == "process" && lane.label == "explorer.exe")
        .expect("explorer.exe process lane");

    assert_ne!(explorer_process_lane.is_app_like, Some(true));
    assert!(lanes
        .lanes
        .iter()
        .all(|lane| !(lane.kind == "focus" && lane.label == "explorer.exe")));
}

#[test]
fn builds_app_lanes_assigns_unique_segment_ids_when_parallel_instances_share_bounds() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "chrome.exe".to_string(),
                pid: 2001,
                details: "tab a".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "chrome.exe".to_string(),
                pid: 2002,
                details: "tab b".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:30Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "chrome.exe".to_string(),
                pid: 2001,
                details: "tab a closed".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:30Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "chrome.exe".to_string(),
                pid: 2002,
                details: "tab b closed".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let lanes = build_app_lane_collection(&session, &timeline, &[], &ReviewTimeRange::default());
    let chrome_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.kind == "process" && lane.label == "chrome.exe")
        .expect("chrome.exe process lane");
    let mut segment_ids = chrome_lane
        .segments
        .iter()
        .map(|segment| segment.id.as_str())
        .collect::<Vec<_>>();
    let segment_count = segment_ids.len();

    segment_ids.sort_unstable();
    segment_ids.dedup();

    assert_eq!(chrome_lane.segments.len(), 2);
    assert_eq!(segment_ids.len(), segment_count);
}

#[test]
fn builds_app_lanes_limit_app_like_process_lanes_to_windowed_or_focused_instances() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "zen.exe".to_string(),
                pid: 2001,
                details: "main window".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "zen.exe".to_string(),
                pid: 2002,
                details: "renderer".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "zen.exe".to_string(),
                pid: 2003,
                details: "utility".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "zen.exe".to_string(),
                pid: 2001,
                details: "Zen Browser".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "zen.exe".to_string(),
                pid: 2002,
                details: "renderer exit".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:25Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "zen.exe".to_string(),
                pid: 2003,
                details: "utility exit".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:30Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "zen.exe".to_string(),
                pid: 2001,
                details: "main window exit".to_string(),
            },
        ],
        telemetry: vec![],
    };
    let process_samples = vec![
        PersistedProcessSample {
            timestamp_utc: "2026-04-16T20:00:05Z".to_string(),
            process_name: "zen.exe".to_string(),
            pid: 2001,
            exe_path: Some("C:/Program Files/Zen/zen.exe".to_string()),
            parent_pid: Some(500),
            has_window: Some(true),
            cpu_percent: 8.5,
            rss_bytes: 805_306_368,
            sample_reason: "top_cpu".to_string(),
        app_group_key: None,
        app_group_label: None,
        process_count: None,
        gpu_percent: None,
        gpu_engine: None,
        gpu_memory_bytes: None,
        },
        PersistedProcessSample {
            timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
            process_name: "zen.exe".to_string(),
            pid: 2002,
            exe_path: Some("C:/Program Files/Zen/zen.exe".to_string()),
            parent_pid: Some(2001),
            has_window: Some(false),
            cpu_percent: 4.0,
            rss_bytes: 134_217_728,
            sample_reason: "top_memory".to_string(),
        app_group_key: None,
        app_group_label: None,
        process_count: None,
        gpu_percent: None,
        gpu_engine: None,
        gpu_memory_bytes: None,
        },
    ];

    let lanes =
        build_app_lane_collection(&session, &timeline, &process_samples, &ReviewTimeRange::default());
    let zen_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.kind == "process" && lane.label == "zen.exe")
        .expect("zen.exe process lane");

    assert_eq!(zen_lane.is_app_like, Some(true));
    assert_eq!(zen_lane.instance_count, Some(1));
    assert_eq!(zen_lane.segments.len(), 1);
    assert_eq!(zen_lane.segments[0].start_at_utc, "2026-04-16T20:00:01Z");
    assert_eq!(zen_lane.segments[0].end_at_utc, "2026-04-16T20:00:30Z");
}

#[test]
fn builds_app_lanes_from_process_and_focus_segments() {
    let lanes = build_app_lane_collection(
        &sample_session(),
        &sample_timeline(),
        &sample_process_samples(),
        &ReviewTimeRange::default(),
    );

    let process_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.label == "R23.exe")
        .expect("expected process lane");
    assert_eq!(process_lane.kind, "process");
    assert_eq!(process_lane.segments.len(), 1);
    assert_eq!(process_lane.segments[0].state, "background");
    assert_eq!(process_lane.segments[0].start_at_utc, "2026-04-16T20:00:01Z");
    assert_eq!(process_lane.segments[0].end_at_utc, "2026-04-16T20:01:40Z");

    let focus_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.label == "Cinebench R23")
        .expect("expected focus lane");
    assert_eq!(focus_lane.kind, "focus");
    assert_eq!(focus_lane.segments[0].state, "in_focus");
    assert_eq!(focus_lane.segments[0].start_at_utc, "2026-04-16T20:00:15Z");
    assert_eq!(focus_lane.segments[0].end_at_utc, "2026-04-16T20:00:45Z");
}

#[test]
fn builds_app_lanes_by_grouping_same_app_instances_and_omitting_placeholder_focus_lanes() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "chrome.exe".to_string(),
                pid: 2001,
                details: "tab a".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:03Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "chrome.exe".to_string(),
                pid: 2002,
                details: "tab b".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "foreground-window".to_string(),
                pid: 0,
                details: "unsupported-non-windows".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:30Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "chrome.exe".to_string(),
                pid: 2001,
                details: "tab a closed".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:45Z".to_string(),
                event_type: EventType::ProcessExited,
                process_name: "chrome.exe".to_string(),
                pid: 2002,
                details: "tab b closed".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let lanes = build_app_lane_collection(&session, &timeline, &[], &ReviewTimeRange::default());

    assert_eq!(lanes.lanes.len(), 1);
    assert_eq!(lanes.lanes[0].label, "chrome.exe");
    assert_eq!(lanes.lanes[0].kind, "process");
    assert_eq!(lanes.lanes[0].segments.len(), 2);
    assert!(lanes
        .lanes
        .iter()
        .all(|lane| lane.label != "unsupported-non-windows"));
}

#[test]
fn builds_app_lanes_with_app_like_hints_from_windowed_samples_and_foreground_identity() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:01Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "chrome.exe".to_string(),
                pid: 2001,
                details: "tab a".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:02Z".to_string(),
                event_type: EventType::ProcessStarted,
                process_name: "service-host.exe".to_string(),
                pid: 3001,
                details: "background task".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "chrome.exe".to_string(),
                pid: 2001,
                details: "Chrome".to_string(),
            },
        ],
        telemetry: vec![],
    };
    let process_samples = vec![
        PersistedProcessSample {
            timestamp_utc: "2026-04-16T20:00:05Z".to_string(),
            process_name: "chrome.exe".to_string(),
            pid: 2001,
            exe_path: Some("C:/Program Files/Google/Chrome/chrome.exe".to_string()),
            parent_pid: Some(501),
            has_window: Some(true),
            cpu_percent: 41.5,
            rss_bytes: 805_306_368,
            sample_reason: "top_cpu".to_string(),
        app_group_key: None,
        app_group_label: None,
        process_count: None,
        gpu_percent: None,
        gpu_engine: None,
        gpu_memory_bytes: None,
        },
        PersistedProcessSample {
            timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
            process_name: "service-host.exe".to_string(),
            pid: 3001,
            exe_path: Some("C:/Windows/System32/service-host.exe".to_string()),
            parent_pid: Some(4),
            has_window: Some(false),
            cpu_percent: 12.0,
            rss_bytes: 268_435_456,
            sample_reason: "top_memory".to_string(),
        app_group_key: None,
        app_group_label: None,
        process_count: None,
        gpu_percent: None,
        gpu_engine: None,
        gpu_memory_bytes: None,
        },
    ];

    let lanes = build_app_lane_collection(
        &session,
        &timeline,
        &process_samples,
        &ReviewTimeRange::default(),
    );

    let chrome_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.label == "chrome.exe")
        .expect("chrome lane");
    assert_eq!(chrome_lane.is_app_like, Some(true));

    let service_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.label == "service-host.exe")
        .expect("service lane");
    assert_eq!(service_lane.is_app_like, Some(false));

    let focus_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.label == "chrome.exe")
        .expect("focus lane");
    assert_eq!(focus_lane.is_app_like, Some(true));
}

#[test]
fn builds_app_lanes_only_marks_focus_lanes_app_like_with_real_process_identity() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "foreground-window".to_string(),
                pid: 0,
                details: "Cinebench R23".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "chrome.exe".to_string(),
                pid: 2001,
                details: "Chrome".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let lanes = build_app_lane_collection(&session, &timeline, &[], &ReviewTimeRange::default());

    let placeholder_focus_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.label == "Cinebench R23")
        .expect("placeholder focus lane");
    assert_eq!(placeholder_focus_lane.kind, "focus");
    assert_eq!(placeholder_focus_lane.is_app_like, None);

    let resolved_focus_lane = lanes
        .lanes
        .iter()
        .find(|lane| lane.label == "chrome.exe")
        .expect("resolved focus lane");
    assert_eq!(resolved_focus_lane.kind, "focus");
    assert_eq!(resolved_focus_lane.is_app_like, Some(true));

    assert!(lanes.lanes.iter().all(|lane| lane.label != "Chrome"));
}

#[test]
fn builds_app_lanes_filters_shell_overlays_and_title_noise_from_focus_lanes() {
    let session = sample_session();
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "任务切换".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:12Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "Task Switching".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:14Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "Alt-Tab".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "Code.exe".to_string(),
                pid: 200,
                details: "timeline.json - PCUC - Visual Studio Code".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:30Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "WindowsTerminal.exe".to_string(),
                pid: 300,
                details: "PCUC".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:40Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "AppleMusic.exe".to_string(),
                pid: 400,
                details: "Apple Music".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let lanes = build_app_lane_collection(&session, &timeline, &[], &ReviewTimeRange::default());

    assert!(lanes.lanes.iter().all(|lane| lane.label != "任务切换"));
    assert!(lanes.lanes.iter().all(|lane| lane.label != "Task Switching"));
    assert!(lanes.lanes.iter().all(|lane| lane.label != "Alt-Tab"));
    assert!(lanes
        .lanes
        .iter()
        .all(|lane| lane.label != "timeline.json - PCUC - Visual Studio Code"));
    assert!(lanes.lanes.iter().all(|lane| lane.label != "PCUC"));
    assert!(lanes.lanes.iter().all(|lane| lane.label != "Apple Music"));

    assert!(lanes.lanes.iter().any(|lane| lane.kind == "focus" && lane.label == "Code.exe"));
    assert!(lanes
        .lanes
        .iter()
        .any(|lane| lane.kind == "focus" && lane.label == "WindowsTerminal.exe"));
    assert!(lanes
        .lanes
        .iter()
        .any(|lane| lane.kind == "focus" && lane.label == "AppleMusic.exe"));
}

#[test]
fn builds_rankings_with_honest_insufficient_data_states() {
    let rankings = build_ranking_panel(
        &sample_session(),
        &sample_timeline(),
        &[],
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups.len(), 5);
    assert_eq!(rankings.groups[0].id, "cpu");
    assert_eq!(rankings.groups[0].title, "Current CPU usage (whole CPU)");
    assert_eq!(rankings.groups[0].status, "insufficient_data");
    assert_eq!(rankings.groups[1].id, "memory");
    assert_eq!(rankings.groups[1].title, "Memory (working set)");
    assert_eq!(rankings.groups[1].status, "insufficient_data");
    assert_eq!(rankings.groups[2].id, "thermal");
    assert_eq!(rankings.groups[2].status, "available");
    assert_eq!(rankings.groups[2].entries[0].label, "R23.exe");
    assert_eq!(rankings.groups[3].id, "frequency");
    assert_eq!(rankings.groups[3].status, "insufficient_data");
    assert_eq!(rankings.groups[4].id, "gpu");
    assert_eq!(rankings.groups[4].status, "insufficient_data");
}

#[test]
fn builds_rankings_from_process_samples_when_available() {
    let rankings = build_ranking_panel(
        &sample_session(),
        &sample_timeline(),
        &sample_process_samples(),
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups[0].id, "cpu");
    assert_eq!(rankings.groups[0].status, "available");
    assert_eq!(rankings.groups[0].entries[0].label, "chrome.exe");
    assert_eq!(
        rankings.groups[0].entries[0].value_label,
        expected_machine_cpu_percent(8.5)
    );
    assert_eq!(
        rankings.groups[0].entries[0].reason,
        "Latest sample at the end of the period."
    );

    assert_eq!(rankings.groups[1].id, "memory");
    assert_eq!(rankings.groups[1].status, "available");
    assert_eq!(rankings.groups[1].entries[0].label, "chrome.exe");
    assert_eq!(rankings.groups[1].entries[0].value_label, "1.0 GiB");
    assert_eq!(
        rankings.groups[1].entries[0].reason,
        "Latest sample at the end of the period."
    );
}

#[test]
fn builds_rankings_from_latest_window_tail_samples_and_machine_cpu_percent() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let range = ReviewTimeRange {
        start_at_utc: Some("2026-04-16T20:00:00Z".to_string()),
        end_at_utc: Some("2026-04-16T20:01:00Z".to_string()),
    };
    let rankings = build_ranking_panel(
        &sample_session(),
        &sample_timeline(),
        &[
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:05Z".to_string(),
                process_name: "zeta.exe".to_string(),
                pid: 3003,
                exe_path: Some("C:/Tools/zeta.exe".to_string()),
                parent_pid: Some(500),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 220.0,
                rss_bytes: 2_147_483_648,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:50Z".to_string(),
                process_name: "zeta.exe".to_string(),
                pid: 3003,
                exe_path: Some("C:/Tools/zeta.exe".to_string()),
                parent_pid: Some(500),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 90.0,
                rss_bytes: 268_435_456,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:54Z".to_string(),
                process_name: "alpha.exe".to_string(),
                pid: 2002,
                exe_path: Some("C:/Tools/alpha.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 140.0,
                rss_bytes: 1_073_741_824,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:30Z".to_string(),
                process_name: "zeta.exe".to_string(),
                pid: 3003,
                exe_path: Some("C:/Tools/zeta.exe".to_string()),
                parent_pid: Some(500),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 250.0,
                rss_bytes: 3_221_225_472,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
        ],
        &range,
    );

    assert_eq!(rankings.groups[0].entries[0].label, "alpha.exe");
    assert_eq!(rankings.groups[0].entries[0].value_label, "100.0 %");
    assert_eq!(rankings.groups[0].entries[1].label, "zeta.exe");
    assert_eq!(rankings.groups[0].entries[1].value_label, "90.0 %");

    assert_eq!(rankings.groups[1].entries[0].label, "alpha.exe");
    assert_eq!(rankings.groups[1].entries[0].value_label, "1.0 GiB");
    assert_eq!(rankings.groups[1].entries[1].label, "zeta.exe");
    assert_eq!(rankings.groups[1].entries[1].value_label, "0.2 GiB");
}

#[test]
fn builds_rankings_by_aggregating_process_groups_and_including_non_windowed_resource_hogs() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let rankings = build_ranking_panel(
        &sample_session(),
        &sample_timeline(),
        &[
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:05Z".to_string(),
                process_name: "vmmemWSL".to_string(),
                pid: 3001,
                exe_path: Some("C:/Windows/System32/vmmemWSL.exe".to_string()),
                parent_pid: Some(4),
                has_window: Some(false),
                cpu_percent: 0.0,
                rss_bytes: 5 * 1024 * 1024 * 1024,
                sample_reason: "top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
                process_name: "Code.exe".to_string(),
                pid: 2222,
                exe_path: Some("C:/Program Files/Microsoft VS Code/Code.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 12.0,
                rss_bytes: 1_288_490_188,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
                process_name: "Code.exe".to_string(),
                pid: 2223,
                exe_path: Some("C:/Program Files/Microsoft VS Code/Code.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(false),
                cpu_percent: logical_processor_count as f64 * 8.0,
                rss_bytes: 858_993_459,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
                process_name: "chrome.exe".to_string(),
                pid: 2224,
                exe_path: Some("C:/Program Files/Google/Chrome/chrome.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 10.0,
                rss_bytes: 1_073_741_824,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
        ],
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups[0].status, "available");
    assert_eq!(rankings.groups[0].entries[0].label, "Code.exe ×2");
    assert_eq!(rankings.groups[0].entries[0].value_label, "20.0 %");
    assert_eq!(rankings.groups[0].entries[1].label, "chrome.exe");
    assert_eq!(rankings.groups[1].status, "available");
    assert_eq!(rankings.groups[1].entries[0].label, "vmmemWSL");
    assert_eq!(rankings.groups[1].entries[0].value_label, "5.0 GiB");
    assert_eq!(rankings.groups[1].entries[1].label, "Code.exe ×2");
    assert_eq!(rankings.groups[1].entries[1].value_label, "2.0 GiB");
}

#[test]
fn builds_rankings_excluding_process_instances_that_exit_before_window_end() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![EventRecord {
            timestamp_utc: "2026-04-16T20:00:30Z".to_string(),
            event_type: EventType::ProcessExited,
            process_name: "Code.exe".to_string(),
            pid: 2223,
            details: "process disappeared from snapshot".to_string(),
        }],
        telemetry: vec![],
    };

    let rankings = build_ranking_panel(
        &sample_session(),
        &timeline,
        &[
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:50Z".to_string(),
                process_name: "Code.exe".to_string(),
                pid: 2222,
                exe_path: Some("C:/Program Files/Microsoft VS Code/Code.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 12.0,
                rss_bytes: 1_073_741_824,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
                process_name: "Code.exe".to_string(),
                pid: 2223,
                exe_path: Some("C:/Program Files/Microsoft VS Code/Code.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(false),
                cpu_percent: logical_processor_count as f64 * 8.0,
                rss_bytes: 858_993_459,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:51Z".to_string(),
                process_name: "chrome.exe".to_string(),
                pid: 3333,
                exe_path: Some("C:/Program Files/Google/Chrome/chrome.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 10.0,
                rss_bytes: 536_870_912,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
        ],
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups[0].entries[0].label, "Code.exe");
    assert_eq!(rankings.groups[0].entries[0].value_label, "12.0 %");
    assert_eq!(rankings.groups[1].entries[0].label, "Code.exe");
    assert_eq!(rankings.groups[1].entries[0].value_label, "1.0 GiB");
}

#[test]
fn builds_cpu_rankings_ignoring_stale_tail_samples() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![],
        telemetry: vec![],
    };

    let rankings = build_ranking_panel(
        &sample_session(),
        &timeline,
        &[
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:10Z".to_string(),
                process_name: "stale.exe".to_string(),
                pid: 2222,
                exe_path: Some("C:/Tools/stale.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 20.0,
                rss_bytes: 1_073_741_824,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:52Z".to_string(),
                process_name: "fresh.exe".to_string(),
                pid: 3333,
                exe_path: Some("C:/Tools/fresh.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 9.0,
                rss_bytes: 536_870_912,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
        ],
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups[0].entries[0].label, "fresh.exe");
    assert_eq!(rankings.groups[0].entries[0].value_label, "9.0 %");
    assert_eq!(rankings.groups[1].entries[0].label, "stale.exe");
    assert_eq!(rankings.groups[1].entries[0].value_label, "1.0 GiB");
}

#[test]
fn builds_rankings_grouping_different_process_names_by_app_identity() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);

    let rankings = build_ranking_panel(
        &sample_session(),
        &sample_timeline(),
        &[
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:50Z".to_string(),
                process_name: "AppleMusic.exe".to_string(),
                pid: 96296,
                exe_path: Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AppleMusic.exe".to_string()),
                parent_pid: Some(15112),
                has_window: Some(true),
                cpu_percent: logical_processor_count as f64 * 9.0,
                rss_bytes: 159_563_776,
                sample_reason: "top_cpu,top_memory".to_string(),
                app_group_key: Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa".to_string()),
                app_group_label: Some("Apple Music".to_string()),
                process_count: None,
                gpu_percent: None,
                gpu_engine: None,
                gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:51Z".to_string(),
                process_name: "AMPLibraryAgent.exe".to_string(),
                pid: 74140,
                exe_path: Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AMPLibraryAgent.exe".to_string()),
                parent_pid: Some(2028),
                has_window: Some(false),
                cpu_percent: logical_processor_count as f64 * 3.0,
                rss_bytes: 120_586_240,
                sample_reason: "top_cpu,top_memory".to_string(),
                app_group_key: Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa".to_string()),
                app_group_label: Some("AMPLibraryAgent".to_string()),
                process_count: None,
                gpu_percent: None,
                gpu_engine: None,
                gpu_memory_bytes: None,
            },
        ],
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups[0].entries[0].label, "Apple Music ×2");
    assert_eq!(rankings.groups[0].entries[0].value_label, "12.0 %");
    assert_eq!(rankings.groups[1].entries[0].label, "Apple Music ×2");
}

#[test]
fn builds_cpu_rankings_preserving_app_group_label_when_primary_app_sample_is_stale() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);

    let rankings = build_ranking_panel(
        &sample_session(),
        &sample_timeline(),
        &[
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:30Z".to_string(),
                process_name: "AppleMusic.exe".to_string(),
                pid: 96296,
                exe_path: Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AppleMusic.exe".to_string()),
                parent_pid: Some(15112),
                has_window: Some(true),
                cpu_percent: 0.0,
                rss_bytes: 159_563_776,
                sample_reason: "top_memory".to_string(),
                app_group_key: Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa".to_string()),
                app_group_label: Some("Apple Music".to_string()),
                process_count: None,
                gpu_percent: None,
                gpu_engine: None,
                gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:01:51Z".to_string(),
                process_name: "AMPLibraryAgent.exe".to_string(),
                pid: 74140,
                exe_path: Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AMPLibraryAgent.exe".to_string()),
                parent_pid: Some(2028),
                has_window: Some(false),
                cpu_percent: logical_processor_count as f64 * 3.0,
                rss_bytes: 120_586_240,
                sample_reason: "top_cpu,top_memory".to_string(),
                app_group_key: Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa".to_string()),
                app_group_label: Some("AMPLibraryAgent".to_string()),
                process_count: None,
                gpu_percent: None,
                gpu_engine: None,
                gpu_memory_bytes: None,
            },
        ],
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups[0].entries[0].label, "Apple Music");
    assert_eq!(rankings.groups[0].entries[0].value_label, "3.0 %");
    assert_eq!(rankings.groups[1].entries[0].label, "Apple Music ×2");
}

#[test]
fn builds_rankings_excluding_shell_host_when_real_app_like_candidates_exist() {
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![EventRecord {
            timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
            event_type: EventType::ForegroundWindowChanged,
            process_name: "chrome.exe".to_string(),
            pid: 2222,
            details: "Docs - Chrome".to_string(),
        }],
        telemetry: vec![],
    };

    let rankings = build_ranking_panel(
        &sample_session(),
        &timeline,
        &[
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:05Z".to_string(),
                process_name: "explorer.exe".to_string(),
                pid: 100,
                exe_path: Some("C:/Windows/explorer.exe".to_string()),
                parent_pid: Some(4),
                has_window: Some(true),
                cpu_percent: 92.0,
                rss_bytes: 2_147_483_648,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
                process_name: "chrome.exe".to_string(),
                pid: 2222,
                exe_path: Some("C:/Program Files/Google/Chrome/chrome.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: 41.5,
                rss_bytes: 805_306_368,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
        ],
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups[0].status, "available");
    assert_eq!(rankings.groups[0].entries[0].label, "chrome.exe");
    assert!(rankings.groups[0]
        .entries
        .iter()
        .all(|entry| !entry.label.starts_with("explorer.exe")));
    assert_eq!(rankings.groups[1].status, "available");
    assert_eq!(rankings.groups[1].entries[0].label, "chrome.exe");
    assert!(rankings.groups[1]
        .entries
        .iter()
        .all(|entry| !entry.label.starts_with("explorer.exe")));
}

#[test]
fn builds_rankings_excluding_shell_host_when_explorer_focus_title_is_empty() {
    let timeline = SessionTimeline {
        session_id: "session-1".to_string(),
        probe_status: "healthy".to_string(),
        end_reason: "completed".to_string(),
        events: vec![
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:10Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "explorer.exe".to_string(),
                pid: 100,
                details: "".to_string(),
            },
            EventRecord {
                timestamp_utc: "2026-04-16T20:00:20Z".to_string(),
                event_type: EventType::ForegroundWindowChanged,
                process_name: "chrome.exe".to_string(),
                pid: 2222,
                details: "Docs - Chrome".to_string(),
            },
        ],
        telemetry: vec![],
    };

    let rankings = build_ranking_panel(
        &sample_session(),
        &timeline,
        &[
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:05Z".to_string(),
                process_name: "explorer.exe".to_string(),
                pid: 100,
                exe_path: Some("C:/Windows/explorer.exe".to_string()),
                parent_pid: Some(4),
                has_window: Some(true),
                cpu_percent: 92.0,
                rss_bytes: 2_147_483_648,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
            PersistedProcessSample {
                timestamp_utc: "2026-04-16T20:00:06Z".to_string(),
                process_name: "chrome.exe".to_string(),
                pid: 2222,
                exe_path: Some("C:/Program Files/Google/Chrome/chrome.exe".to_string()),
                parent_pid: Some(501),
                has_window: Some(true),
                cpu_percent: 41.5,
                rss_bytes: 805_306_368,
                sample_reason: "top_cpu,top_memory".to_string(),
            app_group_key: None,
            app_group_label: None,
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
            },
        ],
        &ReviewTimeRange::default(),
    );

    assert_eq!(rankings.groups[0].entries[0].label, "chrome.exe");
    assert_eq!(rankings.groups[1].entries[0].label, "chrome.exe");
    assert!(rankings.groups[0]
        .entries
        .iter()
        .all(|entry| !entry.label.starts_with("explorer.exe")));
    assert!(rankings.groups[1]
        .entries
        .iter()
        .all(|entry| !entry.label.starts_with("explorer.exe")));
}

fn telemetry_timeline(samples: &[(&str, &str, f64)]) -> SessionTimeline {
    SessionTimeline {
        events: vec![],
        telemetry: samples
            .iter()
            .map(|(timestamp_utc, key, value)| PersistedTelemetrySample {
                timestamp_utc: timestamp_utc.to_string(),
                key: key.to_string(),
                value: *value,
                unit: "C".to_string(),
                quality_flag: "valid".to_string(),
            })
            .collect(),
        ..sample_timeline()
    }
}

#[test]
fn ignores_idle_temperature_fluctuations() {
    let timeline = telemetry_timeline(&[
        ("2026-04-16T20:00:01Z", "cpu.package.temp", 51.9),
        ("2026-04-16T20:00:02Z", "cpu.package.temp", 56.4),
        ("2026-04-16T20:00:03Z", "cpu.package.temp", 52.1),
        // 缓慢升温超出 10 秒窗口，不算瞬时异常。
        ("2026-04-16T20:01:30Z", "cpu.package.temp", 70.0),
    ]);

    let window = build_review_window(&sample_session(), &timeline, &ReviewTimeRange::default());

    assert!(window.anomaly_spans.is_empty());
}

#[test]
fn detects_temperature_rise_spread_over_several_samples() {
    let timeline = telemetry_timeline(&[
        ("2026-04-16T20:00:01Z", "cpu.package.temp", 50.0),
        ("2026-04-16T20:00:03Z", "cpu.package.temp", 54.0),
        ("2026-04-16T20:00:05Z", "cpu.package.temp", 59.0),
    ]);

    let window = build_review_window(&sample_session(), &timeline, &ReviewTimeRange::default());

    assert_eq!(window.anomaly_spans.len(), 1);
    assert_eq!(window.anomaly_spans[0].start_at_utc, "2026-04-16T20:00:01Z");
    assert_eq!(window.anomaly_spans[0].end_at_utc, "2026-04-16T20:00:05Z");
}

#[test]
fn describes_known_and_raw_metrics() {
    let keys = [
        ("cpu.ppt.power", "CPU power", "Power"),
        ("gpu.core.temp", "GPU temperature", "Temperature"),
        ("raw.power.package", "CPU power", "Power"),
        ("cpu.core.0.effective_clock", "CPU core 0 effective clock", "Clock"),
        ("cpu.core.11.vid", "CPU core 11 VID", "Voltage"),
        ("raw.temperature.ccd1_(tdie)", "CCD1 (tdie) Temperature", "Temperature"),
        ("raw.factor.multiplier", "Multiplier", "Other"),
        ("raw.load.virtual_memory", "Virtual memory load", "Load"),
        ("raw.temperature.dimm_#1", "DIMM #1 Temperature", "Temperature"),
        ("raw.load.d3d_copy#2", "D3D Copy Load #2", "Load"),
        ("gpu.load#2", "GPU load #2", "Load"),
    ];
    let samples = keys
        .iter()
        .map(|(key, _, _)| ("2026-04-16T20:00:01Z", *key, 1.0))
        .collect::<Vec<_>>();

    let overview = build_review_overview(&sample_session(), &telemetry_timeline(&samples));

    for (key, label, category) in keys {
        let summary = overview.metric_summaries.iter().find(|item| item.key == key).unwrap();
        assert_eq!((summary.display_label.as_str(), summary.category_label.as_str()), (label, category));
    }
}

#[test]
fn fills_missing_units_by_sensor_type() {
    let expected = [
        ("raw.load.memory", "%"),
        ("raw.load.cpu_total", "%"),
        ("raw.fan.cpu_fan", "RPM"),
        ("raw.voltage.vcore", "V"),
        ("raw.data.memory_used", "GiB"),
        ("raw.clock.gpu_memory", "MHz"),
    ];
    let samples = expected.map(|(key, _)| ("2026-04-16T20:00:01Z", key, 1.0));
    let mut timeline = telemetry_timeline(&samples);
    timeline.telemetry.iter_mut().for_each(|sample| sample.unit = "Unknown".to_string());

    let overview = build_review_overview(&sample_session(), &timeline);

    for (key, unit) in expected {
        let summary = overview.metric_summaries.iter().find(|item| item.key == key).unwrap();
        assert_eq!(summary.unit, unit, "{key}");
    }
}

fn focus_event(second_ms: &str, process_name: &str, details: &str) -> EventRecord {
    EventRecord {
        timestamp_utc: format!("2026-04-16T20:00:{second_ms}Z"),
        event_type: EventType::ForegroundWindowChanged,
        process_name: process_name.to_string(),
        pid: if process_name == "foreground-window" { 0 } else { 7 },
        details: details.to_string(),
    }
}

#[test]
fn shows_only_real_app_switches() {
    let timeline = SessionTimeline {
        events: vec![
            focus_event("01.000", "WindowsTerminal.exe", "⠼ PCUC"),
            focus_event("01.200", "WindowsTerminal.exe", "⠴ PCUC"),
            focus_event("05.000", "explorer.exe", "任务切换"),
            focus_event("07.000", "chrome.exe", "a"),
            focus_event("07.400", "Code.exe", "b"),
            focus_event("20.000", "explorer.exe", "Program Manager"),
            focus_event("25.000", "Code.exe", "c"),
            focus_event("30.000", "explorer.exe", "下载"),
        ],
        telemetry: vec![],
        ..sample_timeline()
    };

    let window = build_review_window(&sample_session(), &timeline, &ReviewTimeRange::default());
    let labels = window.markers.iter().map(|marker| marker.label.as_str()).collect::<Vec<_>>();
    assert_eq!(labels, ["WindowsTerminal.exe", "Code.exe", "explorer.exe"]);

    let lanes = build_app_lane_collection(&sample_session(), &timeline, &[], &ReviewTimeRange::default());
    let code = lanes.lanes.iter().find(|lane| lane.label == "Code.exe").unwrap();
    assert_eq!(code.segments.len(), 1);
    assert_eq!(code.segments[0].end_at_utc, "2026-04-16T20:00:30.000Z");
}

#[test]
fn merges_spinner_titles_in_recordings_without_process_names() {
    let timeline = SessionTimeline {
        events: ["⠼ PCUC", "⠴ PCUC", "⠦ PCUC", "✳ PCUC"]
            .iter()
            .enumerate()
            .map(|(index, title)| focus_event(&format!("0{}.000", index * 2), "foreground-window", title))
            .collect(),
        telemetry: vec![],
        ..sample_timeline()
    };

    let window = build_review_window(&sample_session(), &timeline, &ReviewTimeRange::default());

    assert_eq!(window.markers.len(), 1);
    assert_eq!(window.markers[0].label, "PCUC");
}

#[test]
fn ranks_app_totals_without_counting_replaced_representatives_twice() {
    let sample = |second: u32, pid, rss_bytes, count| PersistedProcessSample {
        timestamp_utc: format!("2026-04-16T20:00:{second:02}Z"),
        process_name: "chrome.exe".to_string(),
        pid,
        rss_bytes,
        process_count: Some(count),
        app_group_label: Some("Google Chrome".to_string()),
        ..sample_process_samples()[1].clone()
    };
    let samples = [sample(10, 1, 3_221_225_472, 118), sample(11, 2, 4_294_967_296, 120)];

    let panel = build_ranking_panel(&sample_session(), &sample_timeline(), &samples, &ReviewTimeRange::default());

    let memory = &panel.groups[1].entries;
    assert_eq!(memory.len(), 1);
    assert_eq!((memory[0].label.as_str(), memory[0].value_label.as_str()), ("Google Chrome ×120", "4.0 GiB"));
}

#[test]
fn explains_temperature_rise_with_web_page_and_busiest_app() {
    let mut timeline = telemetry_timeline(&[
        ("2026-04-16T20:00:10.000Z", "cpu.package.temp", 50.0),
        ("2026-04-16T20:00:14.000Z", "cpu.package.temp", 66.0),
    ]);
    timeline.events = vec![
        focus_event("01.000", "chrome.exe", "新标签页 - Google Chrome"),
        focus_event("09.000", "chrome.exe", "哔哩哔哩 - Google Chrome"),
        focus_event("30.000", "Code.exe", "PCUC - Visual Studio Code"),
        focus_event("40.000", "Code.exe", "other - Visual Studio Code"),
    ];
    let sample = |name: &str, cpu_percent| PersistedProcessSample {
        timestamp_utc: "2026-04-16T20:00:12.000Z".to_string(),
        process_name: name.to_string(),
        cpu_percent,
        process_count: Some(29),
        ..sample_process_samples()[1].clone()
    };
    let samples = [sample("chrome.exe", 300.0), sample("Code.exe", 20.0)];
    let range = ReviewTimeRange::default();

    let window = build_review_window(&sample_session(), &timeline, &range);
    let titles = window.foreground_activity.iter().map(|item| item.title.as_str()).collect::<Vec<_>>();
    assert_eq!(
        titles,
        [
            "新标签页 - Google Chrome",
            "哔哩哔哩 - Google Chrome",
            "PCUC - Visual Studio Code",
            "other - Visual Studio Code"
        ]
    );
    // 网页和项目变化不会算作切换软件。
    assert_eq!(window.markers.iter().filter(|marker| marker.kind == "focus").count(), 2);
    assert_eq!(window.anomaly_spans[0].foreground_title.as_deref(), Some("哔哩哔哩 - Google Chrome"));

    let panel = build_ranking_panel(&sample_session(), &timeline, &samples, &range);
    let thermal = &panel.groups[2].entries[0];
    assert_eq!(thermal.label, "chrome.exe");
    assert!(thermal.reason.contains("哔哩哔哩"));
}

#[test]
fn marks_every_temperature_rise_with_its_own_cause() {
    // 每秒一个点：B 站、VS Code、R23 依次升温，R23 满载期间有波动。
    let temperature = |second: u32| match second {
        0..=9 => 50.0,
        10..=14 => 60.0,
        15..=39 => 50.0,
        40..=44 => 62.0,
        45..=69 => 50.0,
        70 => 58.0,
        71 => 66.0,
        72..=74 => 80.0,
        75..=76 => 71.0,
        _ => 82.0,
    };
    let timestamps = (0..100)
        .map(|second| format!("2026-04-16T20:{:02}:{:02}.000Z", second / 60, second % 60))
        .collect::<Vec<_>>();
    let points = timestamps
        .iter()
        .enumerate()
        .map(|(second, timestamp)| (timestamp.as_str(), "cpu.package.temp", temperature(second as u32)))
        .collect::<Vec<_>>();
    let mut timeline = telemetry_timeline(&points);
    timeline.events = [(5, "chrome.exe", "哔哩哔哩"), (35, "Code.exe", "PCUC"), (65, "R23.exe", "Cinebench")]
        .map(|(second, app, title)| EventRecord {
            timestamp_utc: timestamps[second].clone(),
            ..focus_event("00.000", app, title)
        })
        .to_vec();
    let samples = [(10, "chrome.exe"), (40, "Code.exe"), (72, "R23.exe")].map(|(second, app)| {
        PersistedProcessSample {
            timestamp_utc: timestamps[second].clone(),
            process_name: app.to_string(),
            cpu_percent: 100.0,
            process_count: Some(1),
            ..sample_process_samples()[1].clone()
        }
    });
    let range = ReviewTimeRange::default();

    let window = build_review_window(&sample_session(), &timeline, &range);
    let spans = window
        .anomaly_spans
        .iter()
        .map(|span| (span.foreground_app.as_deref().unwrap(), span.start_value, span.peak_value))
        .collect::<Vec<_>>();
    assert_eq!(spans, [("chrome.exe", 50.0, 60.0), ("Code.exe", 50.0, 62.0), ("R23.exe", 50.0, 82.0)]);

    let panel = build_ranking_panel(&sample_session(), &timeline, &samples, &range);
    let apps = panel.groups[2].entries.iter().map(|entry| entry.label.as_str()).collect::<Vec<_>>();
    assert_eq!(apps, ["R23.exe", "Code.exe", "chrome.exe"]);
}

#[test]
fn does_not_blame_apps_whose_usage_barely_changed() {
    let mut timeline = telemetry_timeline(&[
        ("2026-04-16T20:00:20.000Z", "cpu.package.temp", 51.0),
        ("2026-04-16T20:00:25.000Z", "cpu.package.temp", 52.0),
        ("2026-04-16T20:00:26.000Z", "cpu.package.temp", 62.0),
        ("2026-04-16T20:00:26.000Z", "cpu.core.0.effective_clock", 900.0),
        ("2026-04-16T20:00:26.000Z", "cpu.core.3.effective_clock", 5271.0),
    ]);
    timeline.events = vec![];
    let samples = [(18, 40.0), (25, 42.0)].map(|(second, cpu_percent)| PersistedProcessSample {
        timestamp_utc: format!("2026-04-16T20:00:{second}.500Z"),
        cpu_percent,
        process_count: Some(1),
        ..sample_process_samples()[1].clone()
    });
    let range = ReviewTimeRange::default();

    let span = &build_review_window(&sample_session(), &timeline, &range).anomaly_spans[0];
    assert_eq!((span.start_value, span.peak_core_index), (52.0, Some(3)));

    let panel = build_ranking_panel(&sample_session(), &timeline, &samples, &range);
    assert_eq!(panel.groups[2].entries[0].label, "No app stands out");
}

#[test]
fn reports_compressed_memory_separately_from_apps() {
    let sample = |name: &str, rss_bytes| PersistedProcessSample {
        process_name: name.to_string(),
        rss_bytes,
        process_count: Some(1),
        ..sample_process_samples()[1].clone()
    };
    let samples = [sample("Memory Compression", 5_905_580_032), sample("chrome.exe", 3_221_225_472)];

    let panel =
        build_ranking_panel(&sample_session(), &sample_timeline(), &samples, &ReviewTimeRange::default());

    let memory = &panel.groups[1];
    assert_eq!(memory.entries.iter().map(|entry| entry.label.as_str()).collect::<Vec<_>>(), ["chrome.exe"]);
    assert!(memory.note.as_deref().unwrap().contains("5.5 GiB"));
}

fn gpu_sample(second: u32, app: &str, percent: f64, engine: &str) -> PersistedProcessSample {
    PersistedProcessSample {
        timestamp_utc: format!("2026-04-16T20:00:{second:02}.000Z"),
        process_name: app.to_string(),
        cpu_percent: 0.0,
        process_count: Some(1),
        gpu_percent: Some(percent),
        gpu_engine: Some(engine.to_string()),
        gpu_memory_bytes: Some(512 * 1024 * 1024),
        ..sample_process_samples()[1].clone()
    }
}

#[test]
fn ranks_gpu_usage_by_recent_average() {
    let samples = [
        gpu_sample(1, "old.exe", 99.0, "3D"),
        gpu_sample(30, "game.exe", 80.0, "3D"),
        gpu_sample(30, "chrome.exe", 10.0, "VideoDecode"),
        gpu_sample(31, "game.exe", 60.0, "3D"),
        gpu_sample(31, "chrome.exe", 0.0, "3D"),
    ];
    let panel = build_ranking_panel(&sample_session(), &sample_timeline(), &samples, &ReviewTimeRange::default());
    let group = panel.groups.iter().find(|group| group.id == "gpu").unwrap();
    let entries = group
        .entries
        .iter()
        .map(|entry| (entry.label.as_str(), entry.value_label.as_str(), entry.reason.as_str()))
        .collect::<Vec<_>>();

    assert_eq!(
        entries,
        [("game.exe", "70.0 %", "3D rendering · 512 MB video memory"), ("chrome.exe", "5.0 %", "Video decoding · 512 MB video memory")]
    );
}

#[test]
fn explains_gpu_temperature_rises_with_gpu_usage() {
    let mut timeline = telemetry_timeline(&[
        ("2026-04-16T20:00:20.000Z", "gpu.core.temp", 42.0),
        ("2026-04-16T20:00:26.000Z", "gpu.core.temp", 55.0),
    ]);
    timeline.events = vec![];
    let mut busy_cpu = gpu_sample(24, "compiler.exe", 0.0, "3D");
    busy_cpu.cpu_percent = 900.0;
    let samples = [gpu_sample(12, "game.exe", 2.0, "3D"), gpu_sample(24, "game.exe", 95.0, "3D"), busy_cpu];

    let window = build_review_window(&sample_session(), &timeline, &ReviewTimeRange::default());
    let span = &window.anomaly_spans[0];
    assert_eq!(span.device, Device::Gpu);
    let increases = find_usage_increases(span, &samples).unwrap();
    assert_eq!(increases.len(), 1);
    assert_eq!((increases[0].app.as_str(), increases[0].increase_percent), ("game.exe", 93.0));

    // 旧录制没有显卡数据，不能当成占用没有变化。
    let without_gpu = samples.map(|sample| PersistedProcessSample { gpu_percent: None, ..sample });
    assert_eq!(find_usage_increases(span, &without_gpu), None);
}
