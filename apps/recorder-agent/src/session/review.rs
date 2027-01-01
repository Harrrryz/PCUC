use std::collections::{BTreeMap, BTreeSet};

use pcuc_contracts::{EventRecord, EventType, SessionSummary};

use crate::support::language::tr;
use crate::tr_format;
use crate::session::models::{
    AnalysisAnomalyCandidate, AnalysisBundle, AnalysisEvidenceRef, AnalysisMetricSummary,
    Device, AppLane, AppLaneCollection, AppUsageIncrease, AppLaneSegment, ForegroundActivity, PersistedProcessSample,
    PersistedTelemetrySample,
    RankingEntry, RankingGroup, RankingPanel, ReviewAnomalySpan, ReviewMarker, ReviewMetricPoint,
    ReviewMetricSeries, ReviewMetricSummary, ReviewOverview, ReviewTimeBounds, ReviewWindow,
    SessionTimeline,
};

use crate::events::foreground_tracker::normalize_window_title;
use crate::session::metric_series::MetricSeriesSet;
use crate::session::tuning::parse_core_key;

pub use crate::session::models::ReviewTimeRange;

const MINIMAP_PREFERRED_KEYS: [&str; 5] = [
    "cpu.package.temp",
    "raw.temperature.core_(tctl_tdie)",
    "gpu.core.temp",
    "gpu.package.power",
    "raw.power.package",
];
const PROCESS_APPEARED_IN_SNAPSHOT_DETAILS: &str = "process appeared in snapshot";
const PROCESS_DISAPPEARED_FROM_SNAPSHOT_DETAILS: &str = "process disappeared from snapshot";
const RANKING_TOP_N: usize = 5;
/// 存放的是其他软件被压缩的内存，不是一个独立的软件，因此不参与内存排行。
const COMPRESSED_MEMORY_PROCESS_NAME: &str = "Memory Compression";
const MIN_FOCUS_DURATION_MS: i64 = 1_000;
const CURRENT_CPU_SAMPLE_MAX_AGE_MS: i64 = 15_000;
pub const GPU_TEMPERATURE_KEY: &str = "gpu.core.temp";
/// 显卡占用跳动较大，排行取最近一段时间的平均值。
const GPU_RANKING_WINDOW_MS: i64 = 10_000;
const MIN_RANKED_GPU_PERCENT: f64 = 0.5;
pub const CPU_TEMPERATURE_KEYS: [&str; 2] = ["cpu.package.temp", "raw.temperature.core_(tctl_tdie)"];
// Ryzen 待机时也会有数度的瞬时波动，短时间内升幅达到阈值才视为异常。
const TEMPERATURE_RISE_THRESHOLD_C: f64 = 8.0;
const TEMPERATURE_RISE_WINDOW_MS: i64 = 10_000;
const RISE_START_TOLERANCE: f64 = 0.2;
/// 升温前用于对比的时长，以及升温区间两端各放宽的时长。
const USAGE_BASELINE_MS: i64 = 10_000;
const USAGE_MARGIN_MS: i64 = 1_000;
/// 占用增幅（单个核心的百分比）低于该值时，不足以说明升温原因。
const MIN_USAGE_INCREASE_PERCENT: f64 = 10.0;
const MAX_SUSPECT_APPS: usize = 3;
pub const DEFAULT_MAX_POINTS: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SnapshotStartAggregate {
    first_index: usize,
    count: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct RankingProcessGroup {
    group_key: String,
    group_label: String,
    total_cpu_percent: f64,
    total_rss_bytes: u64,
    instance_count: usize,
}

pub fn build_review_overview(session: &SessionSummary, timeline: &SessionTimeline) -> ReviewOverview {
    let bounds = resolve_range(session, timeline, &ReviewTimeRange::default());
    let metric_series = build_metric_series(&timeline.telemetry, &bounds);
    let metric_summaries = build_metric_summaries(&metric_series);

    ReviewOverview {
        session_id: timeline.session_id.clone(),
        probe_status: timeline.probe_status.clone(),
        end_reason: timeline.end_reason.clone(),
        started_at_utc: session.started_at_utc.clone(),
        ended_at_utc: session.ended_at_utc.clone(),
        bounds,
        minimap_metric: pick_minimap_metric(&metric_series),
        metric_summaries,
    }
}

/// 与 `build_review_overview` 结果一致，但直接使用紧凑曲线，避免载入全部采样。
pub fn assemble_review_overview(
    session: &SessionSummary,
    bounded_session: &SessionSummary,
    timeline: &SessionTimeline,
    metrics: &MetricSeriesSet,
) -> ReviewOverview {
    let minimap_series = MINIMAP_PREFERRED_KEYS
        .iter()
        .find_map(|key| metrics.find(key))
        .or_else(|| metrics.series().first());

    ReviewOverview {
        session_id: timeline.session_id.clone(),
        probe_status: timeline.probe_status.clone(),
        end_reason: timeline.end_reason.clone(),
        started_at_utc: session.started_at_utc.clone(),
        ended_at_utc: session.ended_at_utc.clone(),
        bounds: resolve_range(bounded_session, timeline, &ReviewTimeRange::default()),
        minimap_metric: minimap_series
            .map(|series| metrics.to_review_series(series, DEFAULT_MAX_POINTS)),
        metric_summaries: summarize_compact_series(metrics),
    }
}

/// 摘要和异常基于全部采样计算，只有返回的曲线会抽样。
pub fn assemble_review_window(
    session: &SessionSummary,
    timeline: &SessionTimeline,
    requested_range: &ReviewTimeRange,
    metrics: &MetricSeriesSet,
    max_points: usize,
) -> ReviewWindow {
    let bounds = resolve_range(session, timeline, requested_range);
    let metric_summaries = summarize_compact_series(metrics);
    let temperature_series = CPU_TEMPERATURE_KEYS
        .iter()
        .find_map(|key| metrics.find(key))
        .into_iter()
        .chain(metrics.find(GPU_TEMPERATURE_KEY))
        .map(|series| metrics.to_review_series(series, usize::MAX))
        .collect::<Vec<_>>();
    let foreground_activity = build_foreground_activity(&timeline.events, &bounds);
    let core_clocks = metrics
        .series()
        .iter()
        .filter(|series| is_core_clock_key(&series.key))
        .map(|series| metrics.to_review_series(series, usize::MAX))
        .collect::<Vec<_>>();

    ReviewWindow {
        session_id: timeline.session_id.clone(),
        metric_series: metrics
            .series()
            .iter()
            .map(|series| metrics.to_review_series(series, max_points))
            .collect(),
        markers: build_review_markers(timeline, &bounds),
        anomaly_spans: build_anomaly_spans(
            &temperature_series,
            &metric_summaries,
            &foreground_activity,
            &core_clocks,
        ),
        foreground_activity,
        metric_summaries,
        bounds,
    }
}

fn summarize_compact_series(metrics: &MetricSeriesSet) -> Vec<ReviewMetricSummary> {
    metrics
        .series()
        .iter()
        .filter_map(|series| {
            summarize_values(&series.key, &series.unit, series.points.iter().map(|(_, value)| *value))
        })
        .collect()
}

pub fn build_review_window(
    session: &SessionSummary,
    timeline: &SessionTimeline,
    requested_range: &ReviewTimeRange,
) -> ReviewWindow {
    let bounds = resolve_range(session, timeline, requested_range);
    let metric_series = build_metric_series(&timeline.telemetry, &bounds);
    let metric_summaries = build_metric_summaries(&metric_series);
    let markers = build_review_markers(timeline, &bounds);
    let foreground_activity = build_foreground_activity(&timeline.events, &bounds);
    let anomaly_spans =
        build_anomaly_spans(&metric_series, &metric_summaries, &foreground_activity, &metric_series);

    ReviewWindow {
        session_id: timeline.session_id.clone(),
        bounds,
        metric_series,
        metric_summaries,
        markers,
        foreground_activity,
        anomaly_spans,
    }
}

pub fn build_app_lane_collection(
    session: &SessionSummary,
    timeline: &SessionTimeline,
    process_samples: &[PersistedProcessSample],
    requested_range: &ReviewTimeRange,
) -> AppLaneCollection {
    let bounds = resolve_range(session, timeline, requested_range);
    let full_bounds = resolve_range(session, timeline, &ReviewTimeRange::default());
    let process_app_like_hints = build_process_app_like_hints(&timeline.events, process_samples);
    let app_like_process_instances =
        build_app_like_process_instances(&timeline.events, process_samples);
    let app_like_process_names = app_like_process_instances
        .iter()
        .map(|(process_name, _)| process_name.clone())
        .collect::<BTreeSet<_>>();
    let mut process_lanes = BTreeMap::<String, AppLane>::new();
    let mut process_instances = BTreeMap::<String, BTreeSet<u32>>::new();
    let mut open_processes = BTreeMap::<String, String>::new();

    for event in &timeline.events {
        match event.event_type {
            EventType::ProcessStarted => {
                if !should_include_process_instance_in_app_lane(
                    &event.process_name,
                    event.pid,
                    &app_like_process_instances,
                    &app_like_process_names,
                ) {
                    continue;
                }

                process_instances
                    .entry(event.process_name.clone())
                    .or_default()
                    .insert(event.pid);
                open_processes.insert(process_key(&event.process_name, event.pid), event.timestamp_utc.clone());
            }
            EventType::ProcessExited => {
                if !should_include_process_instance_in_app_lane(
                    &event.process_name,
                    event.pid,
                    &app_like_process_instances,
                    &app_like_process_names,
                ) {
                    continue;
                }

                let key = process_key(&event.process_name, event.pid);
                let start_at_utc = open_processes
                    .remove(&key)
                    .unwrap_or_else(|| event.timestamp_utc.clone());
                append_lane_segment(
                    &mut process_lanes,
                    format!("process:{}", event.process_name),
                    event.process_name.clone(),
                    "process",
                    maybe_clip_segment(
                        &bounds,
                        &start_at_utc,
                        &event.timestamp_utc,
                        "background",
                    ),
                );
            }
            EventType::ForegroundWindowChanged => {}
        }
    }

    for (key, start_at_utc) in open_processes {
        let process_name = key.split(':').next().unwrap_or_default().to_string();
        append_lane_segment(
            &mut process_lanes,
            format!("process:{process_name}"),
            process_name,
            "process",
            maybe_clip_segment(
                &bounds,
                &start_at_utc,
                &full_bounds.end_at_utc,
                "background",
            ),
        );
    }

    for lane in process_lanes.values_mut() {
        lane.instance_count = process_instances
            .get(&lane.label)
            .map(|instances| instances.len() as u32);
        lane.is_app_like = process_app_like_hints.get(&lane.label).copied().flatten();
    }

    let mut focus_lanes = BTreeMap::<String, AppLane>::new();
    let mut focus_app_like_hints = BTreeMap::<String, Option<bool>>::new();
    let focus_events = visible_focus_indexes(&timeline.events)
        .into_iter()
        .filter_map(|index| {
            let event = &timeline.events[index];
            let label = focus_display_label(event)?;
            let is_app_like = if is_placeholder_foreground_process_name(&event.process_name) {
                None
            } else {
                process_app_like_hints
                    .get(&event.process_name)
                    .copied()
                    .flatten()
            };

            Some((event, label, is_app_like))
        })
        .collect::<Vec<_>>();
    for (index, (event, label, is_app_like)) in focus_events.iter().enumerate() {
        let end_at_utc = focus_events
            .get(index + 1)
            .map(|(next, _, _)| next.timestamp_utc.clone())
            .unwrap_or_else(|| full_bounds.end_at_utc.clone());
        append_lane_segment(
            &mut focus_lanes,
            format!("focus:{label}"),
            label.clone(),
            "focus",
            maybe_clip_segment(
                &bounds,
                &event.timestamp_utc,
                &end_at_utc,
                "in_focus",
            ),
        );
        focus_app_like_hints
            .entry(label.clone())
            .and_modify(|current| {
                if current.is_none() {
                    *current = *is_app_like;
                }
            })
            .or_insert(*is_app_like);
    }

    for lane in focus_lanes.values_mut() {
        lane.is_app_like = focus_app_like_hints.get(&lane.label).copied().flatten();
    }

    let mut lanes = process_lanes
        .into_values()
        .chain(focus_lanes.into_values())
        .collect::<Vec<_>>();
    lanes.sort_by(|left, right| left.label.cmp(&right.label));

    AppLaneCollection {
        session_id: timeline.session_id.clone(),
        bounds,
        lanes,
    }
}

pub fn build_ranking_panel(
    session: &SessionSummary,
    timeline: &SessionTimeline,
    process_samples: &[PersistedProcessSample],
    requested_range: &ReviewTimeRange,
) -> RankingPanel {
    let bounds = resolve_range(session, timeline, requested_range);
    let window = build_review_window(session, timeline, requested_range);
    let thermal_entries = build_thermal_entries(&window, process_samples);
    let latest_rankable_samples =
        build_latest_rankable_samples(&timeline.events, process_samples, &bounds);
    let fresh_cpu_samples = select_fresh_cpu_samples(&latest_rankable_samples);
    let cpu_process_groups =
        build_rankable_process_groups(&fresh_cpu_samples, &latest_rankable_samples);
    let (compressed_memory, memory_process_groups): (Vec<_>, Vec<_>) =
        build_rankable_process_groups(&latest_rankable_samples, &latest_rankable_samples)
            .into_iter()
            .partition(|group| group.group_label.eq_ignore_ascii_case(COMPRESSED_MEMORY_PROCESS_NAME));
    let compressed_memory_note = compressed_memory.first().map(|group| {
        tr_format!("Another {} is other apps' data that Windows keeps compressed", "另有 {} 是 Windows 压缩存放的其他软件的数据", format_bytes_as_gib(group.total_rss_bytes))
    });
    let cpu_entries = build_cpu_ranking_entries(&cpu_process_groups, logical_processor_count());
    let memory_entries = build_memory_ranking_entries(&memory_process_groups);
    let gpu_entries = build_gpu_ranking_entries(process_samples, &bounds);

    RankingPanel {
        session_id: timeline.session_id.clone(),
        bounds,
        groups: vec![
            RankingGroup {
                id: "cpu".to_string(),
                title: tr("Current CPU usage (whole CPU)", "CPU 当前占用 Top（整机口径）").to_string(),
                status: if cpu_entries.is_empty() {
                    "insufficient_data".to_string()
                } else {
                    "available".to_string()
                },
                empty_state: tr("No per-process CPU samples yet.", "当前后端还没有提供进程级 CPU 连续样本。").to_string(),
                entries: cpu_entries,
                note: None,
            },
            RankingGroup {
                id: "memory".to_string(),
                title: tr("Memory (working set)", "内存（工作集） Top").to_string(),
                status: if memory_entries.is_empty() {
                    "insufficient_data".to_string()
                } else {
                    "available".to_string()
                },
                empty_state: tr("No per-process memory samples yet.", "当前后端还没有提供进程级内存连续样本。").to_string(),
                entries: memory_entries,
                note: compressed_memory_note,
            },
            RankingGroup {
                id: "thermal".to_string(),
                title: tr("Possible causes of heat", "温度关联候选").to_string(),
                status: if !thermal_entries.is_empty() {
                    "available".to_string()
                } else {
                    "insufficient_data".to_string()
                },
                empty_state: tr("No clear temperature rises in this period.", "当前窗口内没有足够的温度异常证据。").to_string(),
                entries: thermal_entries,
                note: None,
            },
            RankingGroup {
                id: "frequency".to_string(),
                title: tr("Possible causes of clock drops", "频率下滑候选").to_string(),
                status: "insufficient_data".to_string(),
                empty_state: tr("No clock drop samples in this period.", "当前窗口内没有频率下滑关联样本。").to_string(),
                entries: vec![],
                note: None,
            },
            RankingGroup {
                id: "gpu".to_string(),
                title: tr("GPU usage", "显卡占用 Top").to_string(),
                status: if gpu_entries.is_empty() {
                    "insufficient_data".to_string()
                } else {
                    "available".to_string()
                },
                empty_state: tr("No app is using the GPU much, or this recording has no GPU data.", "没有软件在明显使用显卡，或者这次录制没有显卡数据。").to_string(),
                entries: gpu_entries,
                note: None,
            },
        ],
    }
}

pub fn build_analysis_bundle(
    session: &SessionSummary,
    overview: &ReviewOverview,
    window: &ReviewWindow,
    app_lanes: &AppLaneCollection,
    rankings: &RankingPanel,
) -> AnalysisBundle {
    let mut evidence_refs = window
        .metric_summaries
        .iter()
        .map(|summary| AnalysisEvidenceRef {
            id: format!("metric-summary:{}", summary.key),
            kind: "metric_summary".to_string(),
            source: "review_window.metric_summaries".to_string(),
            label: summary.display_label.clone(),
            start_at_utc: Some(window.bounds.start_at_utc.clone()),
            end_at_utc: Some(window.bounds.end_at_utc.clone()),
            metric_key: Some(summary.key.clone()),
            process_name: None,
            pid: None,
        })
        .collect::<Vec<_>>();

    evidence_refs.extend(window.markers.iter().map(|marker| AnalysisEvidenceRef {
        id: format!("marker:{}", marker.id),
        kind: "marker".to_string(),
        source: "review_window.markers".to_string(),
        label: marker.label.clone(),
        start_at_utc: Some(marker.timestamp_utc.clone()),
        end_at_utc: Some(marker.timestamp_utc.clone()),
        metric_key: None,
        process_name: Some(marker.process_name.clone()),
        pid: marker.pid,
    }));

    evidence_refs.extend(app_lanes.lanes.iter().map(|lane| AnalysisEvidenceRef {
        id: format!("app-lane:{}", lane.id),
        kind: "app_lane".to_string(),
        source: "app_lanes".to_string(),
        label: lane.label.clone(),
        start_at_utc: lane.segments.first().map(|segment| segment.start_at_utc.clone()),
        end_at_utc: lane.segments.last().map(|segment| segment.end_at_utc.clone()),
        metric_key: None,
        process_name: Some(lane.label.clone()),
        pid: None,
    }));

    evidence_refs.extend(rankings.groups.iter().flat_map(|group| {
        group.entries.iter().map(|entry| AnalysisEvidenceRef {
            id: format!("ranking:{}:{}", group.id, entry.id),
            kind: "ranking_entry".to_string(),
            source: format!("rankings.{}", group.id),
            label: entry.label.clone(),
            start_at_utc: Some(rankings.bounds.start_at_utc.clone()),
            end_at_utc: Some(rankings.bounds.end_at_utc.clone()),
            metric_key: None,
            process_name: Some(entry.label.clone()),
            pid: None,
        })
    }));

    let anomaly_candidates = window
        .anomaly_spans
        .iter()
        .map(|span| AnalysisAnomalyCandidate {
            id: span.id.clone(),
            label: span.label.clone(),
            severity: span.severity.clone(),
            start_at_utc: span.start_at_utc.clone(),
            end_at_utc: span.end_at_utc.clone(),
            evidence_ref_ids: collect_anomaly_evidence_ref_ids(span, window),
        })
        .collect();

    AnalysisBundle {
        session_summary: session.clone(),
        metric_summary: AnalysisMetricSummary {
            bounds: window.bounds.clone(),
            items: overview.metric_summaries.clone(),
        },
        anomaly_candidates,
        evidence_refs,
    }
}

fn resolve_range(
    session: &SessionSummary,
    timeline: &SessionTimeline,
    requested_range: &ReviewTimeRange,
) -> ReviewTimeBounds {
    let full_bounds = derive_session_bounds(session, timeline);
    let start_at_utc = requested_range
        .start_at_utc
        .clone()
        .unwrap_or_else(|| full_bounds.start_at_utc.clone());
    let end_at_utc = requested_range
        .end_at_utc
        .clone()
        .unwrap_or_else(|| full_bounds.end_at_utc.clone());

    ReviewTimeBounds {
        start_at_utc,
        end_at_utc,
    }
}

fn derive_session_bounds(session: &SessionSummary, timeline: &SessionTimeline) -> ReviewTimeBounds {
    let mut timestamps = vec![session.started_at_utc.clone()];
    if let Some(ended_at_utc) = &session.ended_at_utc {
        timestamps.push(ended_at_utc.clone());
    }
    timestamps.extend(timeline.events.iter().map(|event| event.timestamp_utc.clone()));
    timestamps.extend(
        timeline
            .telemetry
            .iter()
            .map(|sample| sample.timestamp_utc.clone()),
    );
    timestamps.sort();

    ReviewTimeBounds {
        start_at_utc: timestamps
            .first()
            .cloned()
            .unwrap_or_else(|| session.started_at_utc.clone()),
        end_at_utc: timestamps
            .last()
            .cloned()
            .or_else(|| session.ended_at_utc.clone())
            .unwrap_or_else(|| session.started_at_utc.clone()),
    }
}

fn build_metric_series(samples: &[PersistedTelemetrySample], bounds: &ReviewTimeBounds) -> Vec<ReviewMetricSeries> {
    let mut grouped = BTreeMap::<String, ReviewMetricSeries>::new();

    for sample in samples
        .iter()
        .filter(|sample| is_reviewable_metric_sample(sample))
        .filter(|sample| sample.timestamp_utc >= bounds.start_at_utc && sample.timestamp_utc <= bounds.end_at_utc)
    {
        grouped
            .entry(sample.key.clone())
            .and_modify(|series| {
                series.points.push(ReviewMetricPoint {
                    timestamp_utc: sample.timestamp_utc.clone(),
                    value: sample.value,
                });
            })
            .or_insert_with(|| ReviewMetricSeries {
                key: sample.key.clone(),
                unit: normalize_metric_unit(&sample.key, &sample.unit),
                points: vec![ReviewMetricPoint {
                    timestamp_utc: sample.timestamp_utc.clone(),
                    value: sample.value,
                }],
            });
    }

    grouped.into_values().collect()
}

fn is_reviewable_metric_sample(sample: &PersistedTelemetrySample) -> bool {
    is_reviewable_metric_value(&sample.key, sample.value, &sample.quality_flag)
}

pub fn is_reviewable_metric_value(key: &str, value: f64, quality_flag: &str) -> bool {
    if matches!(
        quality_flag,
        "invalid_zero" | "sentinel_value" | "unsupported"
    ) {
        return false;
    }

    !(key == "raw.temperature.core_(tctl_tdie)" && value == 0.0)
}

fn pick_minimap_metric(metric_series: &[ReviewMetricSeries]) -> Option<ReviewMetricSeries> {
    for key in MINIMAP_PREFERRED_KEYS {
        if let Some(series) = metric_series.iter().find(|series| series.key == key) {
            return Some(series.clone());
        }
    }

    metric_series.first().cloned()
}

fn build_metric_summaries(metric_series: &[ReviewMetricSeries]) -> Vec<ReviewMetricSummary> {
    metric_series
        .iter()
        .filter_map(|series| {
            summarize_values(&series.key, &series.unit, series.points.iter().map(|point| point.value))
        })
        .collect()
}

fn summarize_values(
    key: &str,
    unit: &str,
    values: impl Iterator<Item = f64>,
) -> Option<ReviewMetricSummary> {
    let (min_value, max_value, latest_value) = values.fold(
        (f64::INFINITY, f64::NEG_INFINITY, None),
        |(min, max, _), value| (min.min(value), max.max(value), Some(value)),
    );
    let latest_value = latest_value?;
    let (display_label, category_label) = describe_metric(key);

    Some(ReviewMetricSummary {
        key: key.to_string(),
        unit: unit.to_string(),
        display_label,
        category_label,
        latest_value,
        min_value,
        max_value,
    })
}
fn build_review_markers(timeline: &SessionTimeline, bounds: &ReviewTimeBounds) -> Vec<ReviewMarker> {
    let focused_process_instances = build_real_focus_process_instances(&timeline.events);
    let visible_focus = visible_focus_indexes(&timeline.events);
    let focused_process_names = focused_process_instances
        .iter()
        .map(|(process_name, _)| process_name.clone())
        .collect::<BTreeSet<_>>();
    let initial_snapshot_started_at_utc = timeline
        .events
        .iter()
        .find(|event| is_snapshot_process_start(event))
        .map(|event| event.timestamp_utc.as_str());
    let initial_snapshot_start_aggregates = build_initial_snapshot_start_aggregates(
        &timeline.events,
        bounds,
        initial_snapshot_started_at_utc,
        &focused_process_names,
    );

    timeline
        .events
        .iter()
        .enumerate()
        .filter(|(_, event)| {
            event.timestamp_utc >= bounds.start_at_utc && event.timestamp_utc <= bounds.end_at_utc
        })
        .filter_map(|(index, event)| {
            if is_initial_snapshot_process_start(event, initial_snapshot_started_at_utc) {
                let key = (event.timestamp_utc.clone(), event.process_name.clone());
                let aggregate = initial_snapshot_start_aggregates.get(&key)?;
                if aggregate.first_index != index {
                    return None;
                }

                return Some(ReviewMarker {
                    id: format!(
                        "{}-{}-start-existing-{}",
                        event.timestamp_utc, event.process_name, index
                    ),
                    kind: "start".to_string(),
                    label: initial_snapshot_start_label(&event.process_name, aggregate.count),
                    details: initial_snapshot_start_details(aggregate.count),
                    process_name: event.process_name.clone(),
                    pid: if aggregate.count == 1 && event.pid != 0 {
                        Some(event.pid)
                    } else {
                        None
                    },
                    timestamp_utc: event.timestamp_utc.clone(),
                    severity: "info".to_string(),
                });
            }
            if should_hide_runtime_snapshot_transition_marker(
                event,
                initial_snapshot_started_at_utc,
                &focused_process_instances,
            ) {
                return None;
            }

            let (kind, label) = match event.event_type {
                EventType::ProcessStarted => ("start", tr_format!("{} started", "{} 启动", event.process_name)),
                EventType::ProcessExited => ("stop", tr_format!("{} exited", "{} 退出", event.process_name)),
                EventType::ForegroundWindowChanged => {
                    if visible_focus.binary_search(&index).is_err() {
                        return None;
                    }
                    let Some(label) = focus_display_label(event) else {
                        return None;
                    };
                    ("focus", label)
                }
            };

            Some(ReviewMarker {
                id: format!(
                    "{}-{}-{}-{}-{}",
                    event.timestamp_utc,
                    event.process_name,
                    event.pid,
                    kind,
                    index
                ),
                kind: kind.to_string(),
                label,
                details: event.details.clone(),
                process_name: event.process_name.clone(),
                pid: if event.pid == 0 { None } else { Some(event.pid) },
                timestamp_utc: event.timestamp_utc.clone(),
                severity: if event.event_type == EventType::ProcessExited {
                    "warning".to_string()
                } else {
                    "info".to_string()
                },
            })
        })
        .collect()
}

fn build_initial_snapshot_start_aggregates(
    events: &[EventRecord],
    bounds: &ReviewTimeBounds,
    initial_snapshot_started_at_utc: Option<&str>,
    focused_process_names: &BTreeSet<String>,
) -> BTreeMap<(String, String), SnapshotStartAggregate> {
    let Some(initial_snapshot_started_at_utc) = initial_snapshot_started_at_utc else {
        return BTreeMap::new();
    };

    let mut aggregates = BTreeMap::<(String, String), SnapshotStartAggregate>::new();
    for (index, event) in events.iter().enumerate() {
        if event.timestamp_utc < bounds.start_at_utc || event.timestamp_utc > bounds.end_at_utc {
            continue;
        }
        if !is_initial_snapshot_process_start(event, Some(initial_snapshot_started_at_utc)) {
            continue;
        }
        if !focused_process_names.is_empty() && !focused_process_names.contains(&event.process_name) {
            continue;
        }

        aggregates
            .entry((event.timestamp_utc.clone(), event.process_name.clone()))
            .and_modify(|aggregate| aggregate.count += 1)
            .or_insert(SnapshotStartAggregate {
                first_index: index,
                count: 1,
            });
    }

    aggregates
}

/// 时间轴上值得显示的前台切换：合并连续相同的软件，并去掉桌面、任务切换和一闪而过的窗口。
fn visible_focus_indexes(events: &[EventRecord]) -> Vec<usize> {
    let mut switches = Vec::<(usize, Option<String>)>::new();
    for (index, event) in events.iter().enumerate() {
        if event.event_type != EventType::ForegroundWindowChanged {
            continue;
        }
        let label = focus_display_label(event);
        if switches.last().map_or(true, |(_, previous)| *previous != label) {
            switches.push((index, label));
        }
    }

    let mut visible = Vec::<(usize, &String)>::new();
    for (position, (index, label)) in switches.iter().enumerate() {
        let Some(label) = label else {
            continue;
        };
        let is_transient = switches.get(position + 1).is_some_and(|(next, _)| {
            distance_ms(&events[*index].timestamp_utc, &events[*next].timestamp_utc) < MIN_FOCUS_DURATION_MS
        });
        if !is_transient && visible.last().map_or(true, |(_, previous)| *previous != label) {
            visible.push((*index, label));
        }
    }
    visible.into_iter().map(|(index, _)| index).collect()
}

pub fn summarize_session_activity(
    session: &SessionSummary,
    timeline: &SessionTimeline,
    requested_range: &ReviewTimeRange,
) -> (ReviewTimeBounds, Vec<ForegroundActivity>) {
    let bounds = resolve_range(session, timeline, requested_range);
    let activity = build_foreground_activity(&timeline.events, &bounds);
    (bounds, activity)
}

/// 按软件和标题列出前台活动，停留不足 1 秒的不计入。
fn build_foreground_activity(
    events: &[EventRecord],
    bounds: &ReviewTimeBounds,
) -> Vec<ForegroundActivity> {
    let focus_events = events
        .iter()
        .filter(|event| event.event_type == EventType::ForegroundWindowChanged)
        .collect::<Vec<_>>();
    let mut activities = Vec::<ForegroundActivity>::new();
    for (index, event) in focus_events.iter().enumerate() {
        let Some(app) = focus_display_label(event) else {
            continue;
        };
        let end_at_utc = focus_events
            .get(index + 1)
            .map_or(&bounds.end_at_utc, |next| &next.timestamp_utc);
        let title = normalize_window_title(&event.details);
        if let Some(previous) = activities.last_mut() {
            if previous.app == app && previous.title == title && previous.end_at_utc == event.timestamp_utc {
                previous.end_at_utc = end_at_utc.clone();
                continue;
            }
        }
        activities.push(ForegroundActivity {
            app,
            title: title.to_string(),
            start_at_utc: event.timestamp_utc.clone(),
            end_at_utc: end_at_utc.clone(),
        });
    }

    activities
        .into_iter()
        .filter(|activity| {
            activity.end_at_utc >= bounds.start_at_utc
                && activity.start_at_utc <= bounds.end_at_utc
                && distance_ms(&activity.start_at_utc, &activity.end_at_utc) >= MIN_FOCUS_DURATION_MS
        })
        .map(|activity| ForegroundActivity {
            start_at_utc: activity.start_at_utc.max(bounds.start_at_utc.clone()),
            end_at_utc: activity.end_at_utc.min(bounds.end_at_utc.clone()),
            ..activity
        })
        .collect()
}

fn build_real_focus_process_instances(events: &[EventRecord]) -> BTreeSet<(String, u32)> {
    events
        .iter()
        .filter(|event| {
            event.event_type == EventType::ForegroundWindowChanged
                && event.pid != 0
                && !is_placeholder_foreground_process_name(&event.process_name)
                && !is_shell_host_placeholder_focus(&event.process_name, &event.details)
                && !is_shell_overlay_focus_label(&event.details)
        })
        .map(|event| (event.process_name.clone(), event.pid))
        .collect()
}

fn is_initial_snapshot_process_start(
    event: &EventRecord,
    initial_snapshot_started_at_utc: Option<&str>,
) -> bool {
    let Some(initial_snapshot_started_at_utc) = initial_snapshot_started_at_utc else {
        return false;
    };

    is_snapshot_process_start(event) && event.timestamp_utc == initial_snapshot_started_at_utc
}

fn is_snapshot_process_start(event: &EventRecord) -> bool {
    event.event_type == EventType::ProcessStarted
        && event.details == PROCESS_APPEARED_IN_SNAPSHOT_DETAILS
}

fn is_snapshot_process_exit(event: &EventRecord) -> bool {
    event.event_type == EventType::ProcessExited
        && event.details == PROCESS_DISAPPEARED_FROM_SNAPSHOT_DETAILS
}

fn should_hide_runtime_snapshot_transition_marker(
    event: &EventRecord,
    initial_snapshot_started_at_utc: Option<&str>,
    focused_process_instances: &BTreeSet<(String, u32)>,
) -> bool {
    if focused_process_instances.is_empty() {
        return false;
    }
    if is_initial_snapshot_process_start(event, initial_snapshot_started_at_utc) {
        return false;
    }
    if !is_snapshot_process_start(event) && !is_snapshot_process_exit(event) {
        return false;
    }

    !focused_process_instances.contains(&(event.process_name.clone(), event.pid))
}

fn initial_snapshot_start_label(process_name: &str, count: usize) -> String {
    if count > 1 {
        return tr_format!("{process_name} already running ×{count}", "{process_name} 已存在 ×{count}");
    }

    tr_format!("{process_name} already running", "{process_name} 已存在")
}

fn initial_snapshot_start_details(count: usize) -> String {
    if count > 1 {
        return tr_format!("Already running when the recording started ({count} instances).", "录制开始时已存在于进程快照中（{count} 个实例）。");
    }

    tr("Already running when the recording started.", "录制开始时已存在于进程快照中。").to_string()
}

fn build_anomaly_spans(
    metric_series: &[ReviewMetricSeries],
    metric_summaries: &[ReviewMetricSummary],
    foreground_activity: &[ForegroundActivity],
    core_clocks: &[ReviewMetricSeries],
) -> Vec<ReviewAnomalySpan> {
    let devices: [(Device, &[&str]); 2] =
        [(Device::Cpu, &CPU_TEMPERATURE_KEYS), (Device::Gpu, &[GPU_TEMPERATURE_KEY])];
    let mut spans = devices
        .into_iter()
        .filter_map(|(device, keys)| {
            keys.iter().find_map(|key| {
                let series = metric_series.iter().find(|series| series.key == *key)?;
                let summary = metric_summaries.iter().find(|summary| summary.key == *key)?;
                Some((device, series, summary))
            })
        })
        .flat_map(|(device, series, summary)| {
            find_temperature_rises(&series.points).into_iter().map(move |(start, peak)| {
                let foreground = foreground_activity.iter().rev().find(|activity| {
                    activity.start_at_utc <= peak.timestamp_utc && activity.end_at_utc >= start.timestamp_utc
                });
                let peak_core =
                    (device == Device::Cpu).then(|| find_peak_core(core_clocks, start, peak)).flatten();
                ReviewAnomalySpan {
                    id: format!("{}-{}", summary.key, start.timestamp_utc),
                    label: tr_format!("{} rise", "{} 抬升", summary.display_label),
                    start_at_utc: start.timestamp_utc.clone(),
                    end_at_utc: peak.timestamp_utc.clone(),
                    severity: "warning".to_string(),
                    device,
                    start_value: start.value,
                    peak_value: peak.value,
                    peak_core_index: peak_core.map(|(core_index, _)| core_index),
                    peak_core_clock_mhz: peak_core.map(|(_, clock)| clock),
                    foreground_app: foreground.map(|activity| activity.app.clone()),
                    foreground_title: foreground.map(|activity| activity.title.clone()),
                    usage_increases: None,
                }
            })
        })
        .collect::<Vec<_>>();
    spans.sort_by(|left, right| left.start_at_utc.cmp(&right.start_at_utc));
    spans
}

fn is_core_clock_key(key: &str) -> bool {
    parse_core_key(key).is_some_and(|(_, metric)| metric == "effective_clock")
}

fn find_peak_core(
    metric_series: &[ReviewMetricSeries],
    start: &ReviewMetricPoint,
    peak: &ReviewMetricPoint,
) -> Option<(u32, f64)> {
    metric_series
        .iter()
        .filter(|series| is_core_clock_key(&series.key))
        .filter_map(|series| {
            let (core_index, _) = parse_core_key(&series.key)?;
            let clock = series
                .points
                .iter()
                .filter(|point| {
                    point.timestamp_utc >= start.timestamp_utc && point.timestamp_utc <= peak.timestamp_utc
                })
                .map(|point| point.value)
                .reduce(f64::max)?;
            Some((core_index, clock))
        })
        .max_by(|left, right| left.1.total_cmp(&right.1))
}

/// 按时间顺序找出每次快速升温的起点和峰值；间隔很短的升温属于同一次负载，合并为一段。
fn find_temperature_rises(points: &[ReviewMetricPoint]) -> Vec<(&ReviewMetricPoint, &ReviewMetricPoint)> {
    let highest_within_window = |from: usize| {
        (from..points.len())
            .take_while(|index| {
                distance_ms(&points[from].timestamp_utc, &points[*index].timestamp_utc)
                    <= TEMPERATURE_RISE_WINDOW_MS
            })
            .reduce(|best, index| if points[index].value > points[best].value { index } else { best })
            .unwrap_or(from)
    };

    let mut rises = Vec::<(usize, usize)>::new();
    let mut index = 0;
    while index < points.len() {
        let mut peak = highest_within_window(index);
        if points[peak].value - points[index].value < TEMPERATURE_RISE_THRESHOLD_C {
            index += 1;
            continue;
        }

        // 起点取升温前的最低点，峰值沿着持续升温继续向后找。
        let start = (index..peak)
            .reduce(|lowest, next| if points[next].value <= points[lowest].value { next } else { lowest })
            .unwrap_or(index);
        loop {
            let next = highest_within_window(peak);
            if next == peak {
                break;
            }
            peak = next;
        }

        match rises.last_mut() {
            Some((_, previous_peak))
                if distance_ms(&points[*previous_peak].timestamp_utc, &points[start].timestamp_utc)
                    <= TEMPERATURE_RISE_WINDOW_MS =>
            {
                if points[peak].value > points[*previous_peak].value {
                    *previous_peak = peak;
                }
            }
            _ => rises.push((start, peak)),
        }
        index = peak + 1;
    }

    rises
        .into_iter()
        .map(|(lowest, peak)| {
            // 温度真正开始上升前可能平稳了几秒，把起点收紧到升温前的最后一刻。
            let limit = points[lowest].value
                + (points[peak].value - points[lowest].value) * RISE_START_TOLERANCE;
            let start = (lowest..peak).rev().find(|index| points[*index].value <= limit).unwrap_or(lowest);
            (&points[start], &points[peak])
        })
        .collect()
}
/// 每次升温各给出一个最可能的软件，升幅大的排在前面。
fn build_thermal_entries(
    window: &ReviewWindow,
    process_samples: &[PersistedProcessSample],
) -> Vec<RankingEntry> {
    let mut anomalies = window.anomaly_spans.iter().collect::<Vec<_>>();
    anomalies.sort_by(|left, right| {
        (right.peak_value - right.start_value).total_cmp(&(left.peak_value - left.start_value))
    });
    anomalies
        .into_iter()
        .filter_map(|anomaly| {
            build_usage_increase_entry(anomaly, process_samples)
                .or_else(|| build_thermal_ranking_entry(window, anomaly))
        })
        .take(RANKING_TOP_N)
        .collect()
}

/// 计算升温原因需要的进程数据时间范围，没有升温时为空。
pub fn usage_sample_range(span: &ReviewAnomalySpan) -> ReviewTimeRange {
    let shifted = |timestamp: &str, offset_ms: i64| {
        chrono::DateTime::from_timestamp_millis(timestamp_ms(timestamp) + offset_ms)
            .map(|time| time.to_rfc3339())
    };
    ReviewTimeRange {
        start_at_utc: shifted(&span.start_at_utc, -USAGE_MARGIN_MS - USAGE_BASELINE_MS),
        end_at_utc: shifted(&span.end_at_utc, USAGE_MARGIN_MS + 1),
    }
}

/// 对比升温前后各软件的平均占用，返回涨幅最大的几个。
pub fn find_usage_increases(
    span: &ReviewAnomalySpan,
    process_samples: &[PersistedProcessSample],
) -> Option<Vec<AppUsageIncrease>> {
    let start_ms = timestamp_ms(&span.start_at_utc) - USAGE_MARGIN_MS;
    let end_ms = timestamp_ms(&span.end_at_utc) + USAGE_MARGIN_MS;
    let mut before_polls = BTreeSet::new();
    let mut during_polls = BTreeSet::new();
    let mut usage = BTreeMap::<String, (String, f64, f64)>::new();
    let usage_of = |sample: &PersistedProcessSample| match span.device {
        Device::Cpu => sample.process_count.map(|_| sample.cpu_percent),
        Device::Gpu => sample.gpu_percent,
    };
    for (sample, percent) in process_samples.iter().filter_map(|sample| Some((sample, usage_of(sample)?))) {
        let sampled_ms = timestamp_ms(&sample.timestamp_utc);
        let is_during = (start_ms..=end_ms).contains(&sampled_ms);
        if !is_during && !(start_ms - USAGE_BASELINE_MS..start_ms).contains(&sampled_ms) {
            continue;
        }
        let entry = usage
            .entry(ranking_group_key(sample))
            .or_insert_with(|| (ranking_group_label(sample), 0.0, 0.0));
        if is_during {
            during_polls.insert(sampled_ms);
            entry.2 += percent;
        } else {
            before_polls.insert(sampled_ms);
            entry.1 += percent;
        }
    }
    if during_polls.is_empty() {
        return None;
    }

    let mut increases = usage
        .into_values()
        .map(|(app, before, during)| {
            let before = before / before_polls.len().max(1) as f64;
            let increase_percent = during / during_polls.len() as f64 - before;
            AppUsageIncrease { app, increase_percent }
        })
        .filter(|increase| increase.increase_percent >= MIN_USAGE_INCREASE_PERCENT)
        .collect::<Vec<_>>();
    increases.sort_by(|left, right| right.increase_percent.total_cmp(&left.increase_percent));
    increases.truncate(MAX_SUSPECT_APPS);
    Some(increases)
}

fn build_usage_increase_entry(
    anomaly: &ReviewAnomalySpan,
    process_samples: &[PersistedProcessSample],
) -> Option<RankingEntry> {
    let increases = find_usage_increases(anomaly, process_samples)?;
    let foreground = match (&anomaly.foreground_app, &anomaly.foreground_title) {
        (Some(app), Some(title)) if !title.is_empty() && title != app => tr_format!("App in use: {app}: {title}", "当时正在使用 {app}：{title}"),
        (Some(app), _) => tr_format!("App in use: {app}", "当时正在使用 {app}"),
        _ => tr("No information about the app in use", "当时没有前台窗口信息").to_string(),
    };
    let suspects = increases
        .iter()
        .map(|increase| format!("{} +{:.0}%", increase.app, increase.increase_percent))
        .collect::<Vec<_>>()
        .join("、");
    let basis = match anomaly.device {
        Device::Cpu => tr("CPU usage (100% = one core)", "CPU（按单个核心计算）"),
        Device::Gpu => tr("GPU usage", "显卡"),
    };
    let (label, cause) = match increases.first() {
        Some(top) => (top.app.clone(), tr_format!("{basis} rose most: {suspects}", "{basis}占用上涨最多：{suspects}")),
        None => (tr("No app stands out", "没有明显的高占用软件").to_string(), tr("No app's usage rose noticeably", "各软件占用都没有明显上涨").to_string()),
    };
    Some(RankingEntry {
        id: format!("thermal-{}", anomaly.id),
        label,
        value_label: format!("{:.0} → {:.0} °C", anomaly.start_value, anomaly.peak_value),
        reason: format!("{cause}。{foreground}。"),
    })
}

fn build_thermal_ranking_entry(
    window: &ReviewWindow,
    anomaly: &ReviewAnomalySpan,
) -> Option<RankingEntry> {
    let candidate = window
        .markers
        .iter()
        .filter(|marker| marker.kind == "start" || marker.kind == "stop")
        .min_by_key(|marker| distance_ms(&marker.timestamp_utc, &anomaly.start_at_utc))?;

    Some(RankingEntry {
        id: format!("thermal-{}-{}", candidate.id, anomaly.start_at_utc),
        label: candidate.process_name.clone(),
        value_label: anomaly.label.clone(),
        reason: tr("This process event is closest to the temperature rise.", "该进程事件最接近当前窗口内的温度抬升区间。").to_string(),
    })
}

fn build_latest_rankable_samples(
    events: &[EventRecord],
    process_samples: &[PersistedProcessSample],
    bounds: &ReviewTimeBounds,
) -> Vec<PersistedProcessSample> {
    let bounded_samples = process_samples
        .iter()
        .filter(|sample| {
            sample.timestamp_utc >= bounds.start_at_utc && sample.timestamp_utc <= bounds.end_at_utc
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut latest_samples = select_latest_samples(&bounded_samples, &bounds.end_at_utc);
    // 合计样本每次都重新排名，过期说明已不在前列；旧录制的单进程样本保持原有规则。
    let last_app_sample_at_utc = latest_samples
        .iter()
        .filter(|sample| sample.process_count.is_some())
        .map(|sample| sample.timestamp_utc.clone())
        .max();
    latest_samples.retain(|sample| {
        sample.process_count.is_none()
            || last_app_sample_at_utc.as_ref().is_some_and(|latest| {
                distance_ms(&sample.timestamp_utc, latest) <= CURRENT_CPU_SAMPLE_MAX_AGE_MS
            })
    });
    filter_samples_still_alive_at_window_end(events, latest_samples, &bounds.end_at_utc)
}

fn select_fresh_cpu_samples(latest_samples: &[PersistedProcessSample]) -> Vec<PersistedProcessSample> {
    let Some(latest_sample_at_utc) = latest_samples
        .iter()
        .map(|sample| sample.timestamp_utc.as_str())
        .max() else {
        return vec![];
    };

    latest_samples
        .iter()
        .filter(|sample| {
            distance_ms(&sample.timestamp_utc, latest_sample_at_utc) <= CURRENT_CPU_SAMPLE_MAX_AGE_MS
        })
        .cloned()
        .collect()
}

fn build_rankable_process_groups(
    aggregate_samples: &[PersistedProcessSample],
    label_samples: &[PersistedProcessSample],
) -> Vec<RankingProcessGroup> {
    let mut process_groups = BTreeMap::<String, RankingProcessGroup>::new();
    let preferred_group_labels = build_preferred_group_labels(label_samples);

    for sample in aggregate_samples {
        let instance_count = sample.process_count.map_or(1, |count| count as usize);
        let group_key = ranking_group_key(sample);
        let group_label = preferred_group_labels
            .get(&group_key)
            .cloned()
            .unwrap_or_else(|| ranking_group_label(sample));
        process_groups
            .entry(group_key.clone())
            .and_modify(|group| {
                group.total_cpu_percent += sample.cpu_percent;
                group.total_rss_bytes = group.total_rss_bytes.saturating_add(sample.rss_bytes);
                group.instance_count += instance_count;
            })
            .or_insert_with(|| RankingProcessGroup {
                group_key,
                group_label,
                total_cpu_percent: sample.cpu_percent,
                total_rss_bytes: sample.rss_bytes,
                instance_count,
            });
    }

    let mut groups = process_groups.into_values().collect::<Vec<_>>();
    if groups
        .iter()
        .any(|group| !is_shell_host_process_name(&group.group_label))
    {
        groups.retain(|group| !is_shell_host_process_name(&group.group_label));
    }

    groups
}

fn filter_samples_still_alive_at_window_end(
    events: &[EventRecord],
    latest_samples: Vec<PersistedProcessSample>,
    end_at_utc: &str,
) -> Vec<PersistedProcessSample> {
    let latest_exit_timestamps = build_latest_exit_timestamps(events, end_at_utc);

    latest_samples
        .into_iter()
        .filter(|sample| {
            latest_exit_timestamps
                .get(&(sample.process_name.clone(), sample.pid))
                .map(|exit_at| exit_at.as_str() < sample.timestamp_utc.as_str())
                .unwrap_or(true)
        })
        .collect()
}

fn build_latest_exit_timestamps(
    events: &[EventRecord],
    end_at_utc: &str,
) -> BTreeMap<(String, u32), String> {
    let mut latest_exit_timestamps = BTreeMap::<(String, u32), String>::new();

    for event in events.iter().filter(|event| {
        event.event_type == EventType::ProcessExited && event.timestamp_utc.as_str() <= end_at_utc
    }) {
        latest_exit_timestamps
            .entry((event.process_name.clone(), event.pid))
            .and_modify(|latest_exit_at| {
                if event.timestamp_utc > *latest_exit_at {
                    *latest_exit_at = event.timestamp_utc.clone();
                }
            })
            .or_insert_with(|| event.timestamp_utc.clone());
    }

    latest_exit_timestamps
}

fn select_latest_samples(
    process_samples: &[PersistedProcessSample],
    end_at_utc: &str,
) -> Vec<PersistedProcessSample> {
    let mut latest_samples = BTreeMap::<(String, String, u32), PersistedProcessSample>::new();

    for sample in process_samples
        .iter()
        .filter(|sample| sample.timestamp_utc.as_str() <= end_at_utc)
    {
        // 合计样本的代表进程可能变化，按软件去重，避免重复计算。
        let key = match sample.process_count {
            Some(_) => (ranking_group_key(sample), sample.process_name.clone(), 0),
            None => (String::new(), sample.process_name.clone(), sample.pid),
        };
        latest_samples
            .entry(key)
            .and_modify(|current| {
                if sample.timestamp_utc >= current.timestamp_utc {
                    *current = sample.clone();
                }
            })
            .or_insert_with(|| sample.clone());
    }

    latest_samples.into_values().collect()
}

fn collect_anomaly_evidence_ref_ids(span: &ReviewAnomalySpan, window: &ReviewWindow) -> Vec<String> {
    let mut evidence_ref_ids = window
        .metric_summaries
        .iter()
        .filter(|summary| span.label.starts_with(&summary.display_label))
        .map(|summary| format!("metric-summary:{}", summary.key))
        .collect::<Vec<_>>();

    evidence_ref_ids.extend(
        window
            .markers
            .iter()
            .filter(|marker| marker.timestamp_utc >= span.start_at_utc && marker.timestamp_utc <= span.end_at_utc)
            .map(|marker| format!("marker:{}", marker.id)),
    );

    evidence_ref_ids.sort();
    evidence_ref_ids.dedup();
    evidence_ref_ids
}

fn build_cpu_ranking_entries(
    process_groups: &[RankingProcessGroup],
    logical_processor_count: usize,
) -> Vec<RankingEntry> {
    let mut ordered = process_groups
        .iter()
        .map(|group| {
            (
                normalize_cpu_percent(group.total_cpu_percent, logical_processor_count),
                group,
            )
        })
        .collect::<Vec<_>>();
    ordered.sort_by(|left, right| {
        right
            .0
            .partial_cmp(&left.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.1.group_label.cmp(&right.1.group_label))
    });

    ordered
        .into_iter()
        .take(RANKING_TOP_N)
        .map(|(cpu_percent, group)| RankingEntry {
            id: format!("cpu-{}", group.group_key),
            label: ranking_process_label(group),
            value_label: format!("{cpu_percent:.1} %"),
            reason: ranking_process_reason(group),
        })
        .collect()
}

fn build_memory_ranking_entries(process_groups: &[RankingProcessGroup]) -> Vec<RankingEntry> {
    let mut ordered = process_groups.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| {
        right
            .total_rss_bytes
            .cmp(&left.total_rss_bytes)
            .then_with(|| left.group_label.cmp(&right.group_label))
    });

    ordered
        .into_iter()
        .take(RANKING_TOP_N)
        .map(|group| RankingEntry {
            id: format!("memory-{}", group.group_key),
            label: ranking_process_label(group),
            value_label: format_bytes_as_gib(group.total_rss_bytes),
            reason: ranking_process_reason(group),
        })
        .collect()
}

#[derive(Default)]
struct GpuRankingTotal {
    label: String,
    percent: f64,
    /// 各引擎累计的占用，用来说明主要在做什么。
    engines: BTreeMap<String, f64>,
    latest_at_utc: String,
    memory_bytes: u64,
}

fn build_gpu_ranking_entries(
    process_samples: &[PersistedProcessSample],
    bounds: &ReviewTimeBounds,
) -> Vec<RankingEntry> {
    let samples = process_samples
        .iter()
        .filter(|sample| {
            sample.timestamp_utc >= bounds.start_at_utc && sample.timestamp_utc <= bounds.end_at_utc
        })
        .filter_map(|sample| Some((sample, sample.gpu_percent?)))
        .collect::<Vec<_>>();
    let Some(latest) = samples.iter().map(|(sample, _)| sample.timestamp_utc.as_str()).max() else {
        return vec![];
    };

    let mut polls = BTreeSet::new();
    let mut totals = BTreeMap::<String, GpuRankingTotal>::new();
    for (sample, percent) in samples
        .iter()
        .filter(|(sample, _)| distance_ms(&sample.timestamp_utc, latest) <= GPU_RANKING_WINDOW_MS)
    {
        polls.insert(sample.timestamp_utc.as_str());
        let total = totals.entry(ranking_group_key(sample)).or_default();
        total.label = ranking_group_label(sample);
        total.percent += percent;
        if let Some(engine) = &sample.gpu_engine {
            *total.engines.entry(engine.clone()).or_default() += percent;
        }
        let memory_bytes = sample.gpu_memory_bytes.unwrap_or(0);
        if sample.timestamp_utc == total.latest_at_utc {
            total.memory_bytes += memory_bytes;
        } else {
            total.latest_at_utc = sample.timestamp_utc.clone();
            total.memory_bytes = memory_bytes;
        }
    }

    let mut entries = totals
        .into_iter()
        .map(|(key, total)| ((total.percent / polls.len() as f64).min(100.0), key, total))
        .filter(|(percent, _, _)| *percent >= MIN_RANKED_GPU_PERCENT)
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| right.0.total_cmp(&left.0));
    entries
        .into_iter()
        .take(RANKING_TOP_N)
        .map(|(percent, key, total)| {
            let engine = total
                .engines
                .iter()
                .max_by(|left, right| left.1.total_cmp(right.1))
                .map(|(engine, _)| describe_gpu_engine(engine));
            let memory = (total.memory_bytes > 0)
                .then(|| tr_format!("{} MB video memory", "显存 {} MB", total.memory_bytes / 1024 / 1024));
            RankingEntry {
                id: format!("gpu-{key}"),
                label: total.label,
                value_label: format!("{percent:.1} %"),
                reason: engine.into_iter().chain(memory).collect::<Vec<_>>().join(" · "),
            }
        })
        .collect()
}

fn describe_gpu_engine(engine: &str) -> String {
    let normalized = engine.to_ascii_lowercase();
    let label = if normalized.starts_with("3d") {
        tr("3D rendering", "3D 渲染")
    } else if normalized.contains("decode") {
        tr("Video decoding", "视频解码")
    } else if normalized.contains("encode") {
        tr("Video encoding", "视频编码")
    } else if normalized.starts_with("copy") {
        tr("Copying data", "数据复制")
    } else if normalized.starts_with("compute") || normalized.starts_with("cuda") {
        tr("Compute", "计算")
    } else {
        engine
    };
    label.to_string()
}

fn ranking_process_label(group: &RankingProcessGroup) -> String {
    if group.instance_count > 1 {
        return format!("{} ×{}", group.group_label, group.instance_count);
    }

    group.group_label.clone()
}

fn ranking_process_reason(group: &RankingProcessGroup) -> String {
    if group.instance_count > 1 {
        return tr("Combined latest samples at the end of the period.", "当前窗口末尾最近样本聚合。").to_string();
    }

    tr("Latest sample at the end of the period.", "当前窗口末尾最近样本。").to_string()
}

pub fn logical_processor_count() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1)
}

fn normalize_cpu_percent(raw_cpu_percent: f64, logical_processor_count: usize) -> f64 {
    let safe_processor_count = logical_processor_count.max(1) as f64;
    (raw_cpu_percent / safe_processor_count).clamp(0.0, 100.0)
}

fn ranking_group_key(sample: &PersistedProcessSample) -> String {
    sample
        .app_group_key
        .clone()
        .unwrap_or_else(|| sample.process_name.clone())
}

fn ranking_group_label(sample: &PersistedProcessSample) -> String {
    sample
        .app_group_label
        .clone()
        .unwrap_or_else(|| sample.process_name.clone())
}

fn build_preferred_group_labels(samples: &[PersistedProcessSample]) -> BTreeMap<String, String> {
    let mut preferred_group_labels = BTreeMap::<String, (String, i32)>::new();

    for sample in samples {
        let group_key = ranking_group_key(sample);
        let group_label = ranking_group_label(sample);
        let group_label_priority = ranking_group_label_priority(sample, &group_label);
        preferred_group_labels
            .entry(group_key)
            .and_modify(|current| {
                if group_label_priority > current.1 {
                    *current = (group_label.clone(), group_label_priority);
                }
            })
            .or_insert((group_label, group_label_priority));
    }

    preferred_group_labels
        .into_iter()
        .map(|(group_key, (group_label, _))| (group_key, group_label))
        .collect()
}

fn ranking_group_label_priority(sample: &PersistedProcessSample, group_label: &str) -> i32 {
    let mut priority = 0;
    if sample.has_window == Some(true) {
        priority += 100;
    }
    if group_label.contains(' ') {
        priority += 5;
    }
    if !group_label.eq_ignore_ascii_case(&sample.process_name) {
        priority += 1;
    }
    if looks_helper_like_group_label(group_label) {
        priority -= 10;
    }
    priority
}

fn looks_helper_like_group_label(group_label: &str) -> bool {
    let normalized = group_label.to_ascii_lowercase();
    ["agent", "helper", "service", "worker", "host"]
        .iter()
        .any(|token| normalized.contains(token))
}

fn format_bytes_as_gib(value: u64) -> String {
    let gib = value as f64 / 1024_f64 / 1024_f64 / 1024_f64;
    format!("{gib:.1} GiB")
}

fn append_lane_segment(
    lanes: &mut BTreeMap<String, AppLane>,
    id: String,
    label: String,
    kind: &str,
    segment: Option<AppLaneSegment>,
) {
    let Some(mut segment) = segment else {
        return;
    };

    lanes.entry(id.clone())
        .and_modify(|lane| {
            segment.id = format!("{}-{}", segment.id, lane.segments.len());
            lane.segments.push(segment.clone());
        })
        .or_insert(AppLane {
            id,
            label,
            kind: kind.to_string(),
            instance_count: if kind == "process" { Some(1) } else { None },
            is_app_like: None,
            segments: {
                segment.id = format!("{}-0", segment.id);
                vec![segment]
            },
        });
}

fn build_process_app_like_hints(
    events: &[EventRecord],
    process_samples: &[PersistedProcessSample],
) -> BTreeMap<String, Option<bool>> {
    let mut hints = BTreeMap::<String, Option<bool>>::new();

    for sample in process_samples {
        match sample.has_window {
            Some(true) => {
                if !is_shell_host_process_name(&sample.process_name) {
                    hints.insert(sample.process_name.clone(), Some(true));
                }
            }
            Some(false) => {
                hints.entry(sample.process_name.clone()).or_insert(Some(false));
            }
            None => {}
        }
    }

    for event in events {
        if event.event_type == EventType::ForegroundWindowChanged
            && event.pid != 0
            && !is_placeholder_foreground_process_name(&event.process_name)
            && !is_shell_host_placeholder_focus(&event.process_name, &event.details)
            && !is_shell_overlay_focus_label(&event.details)
        {
            hints.insert(event.process_name.clone(), Some(true));
        }
    }

    hints
}

fn build_app_like_process_instances(
    events: &[EventRecord],
    process_samples: &[PersistedProcessSample],
) -> BTreeSet<(String, u32)> {
    let mut instances = build_real_focus_process_instances(events);

    for sample in process_samples {
        if sample.has_window == Some(true) && !is_shell_host_process_name(&sample.process_name) {
            instances.insert((sample.process_name.clone(), sample.pid));
        }
    }

    instances
}

fn should_include_process_instance_in_app_lane(
    process_name: &str,
    pid: u32,
    app_like_process_instances: &BTreeSet<(String, u32)>,
    app_like_process_names: &BTreeSet<String>,
) -> bool {
    if !app_like_process_names.contains(process_name) {
        return true;
    }

    app_like_process_instances.contains(&(process_name.to_string(), pid))
}

pub(super) fn is_placeholder_foreground_process_name(process_name: &str) -> bool {
    process_name.trim().eq_ignore_ascii_case("foreground-window")
}

fn is_shell_surface_process_name(process_name: &str) -> bool {
    ["SearchHost.exe", "StartMenuExperienceHost.exe", "ShellExperienceHost.exe"]
        .iter()
        .any(|name| process_name.trim().eq_ignore_ascii_case(name))
}

fn is_shell_host_process_name(process_name: &str) -> bool {
    process_name.trim().eq_ignore_ascii_case("explorer.exe")
}

fn focus_display_label(event: &EventRecord) -> Option<String> {
    let details = normalize_window_title(&event.details);
    if is_shell_surface_process_name(&event.process_name) {
        return None;
    }
    if is_shell_overlay_focus_label(details) {
        return None;
    }
    if is_shell_host_placeholder_focus(&event.process_name, details) {
        return None;
    }

    if !is_placeholder_foreground_process_name(&event.process_name) {
        let process_name = event.process_name.trim();
        if !process_name.is_empty() {
            return Some(process_name.to_string());
        }
    }

    if is_placeholder_focus_label(details) {
        return None;
    }

    Some(details.to_string())
}

fn is_placeholder_focus_label(label: &str) -> bool {
    let normalized = label.trim().to_ascii_lowercase();
    label.trim().is_empty()
        || normalized == "foreground-window"
        || normalized == "unsupported-non-windows"
        || normalized == "unknown"
}

fn is_shell_host_placeholder_focus(process_name: &str, label: &str) -> bool {
    is_shell_host_process_name(process_name) && is_placeholder_focus_label(label)
}

fn is_shell_overlay_focus_label(label: &str) -> bool {
    let normalized = label
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|value| value.is_alphanumeric())
        .collect::<String>();

    normalized == "任务切换"
        || normalized == "taskswitching"
        || normalized == "alttab"
        || normalized == "programmanager"
        || normalized == "系统托盘溢出窗口"
}

fn maybe_clip_segment(
    bounds: &ReviewTimeBounds,
    start_at_utc: &str,
    end_at_utc: &str,
    state: &str,
) -> Option<AppLaneSegment> {
    if end_at_utc < bounds.start_at_utc.as_str() || start_at_utc > bounds.end_at_utc.as_str() {
        return None;
    }

    let clipped_start = if start_at_utc < bounds.start_at_utc.as_str() {
        bounds.start_at_utc.clone()
    } else {
        start_at_utc.to_string()
    };
    let clipped_end = if end_at_utc > bounds.end_at_utc.as_str() {
        bounds.end_at_utc.clone()
    } else {
        end_at_utc.to_string()
    };

    Some(AppLaneSegment {
        id: format!("{clipped_start}-{clipped_end}-{state}"),
        start_at_utc: clipped_start,
        end_at_utc: clipped_end,
        state: state.to_string(),
    })
}

fn process_key(process_name: &str, pid: u32) -> String {
    format!("{process_name}:{pid}")
}

fn distance_ms(left_utc: &str, right_utc: &str) -> i64 {
    (timestamp_ms(left_utc) - timestamp_ms(right_utc)).abs()
}

pub fn timestamp_ms(value: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|value| value.timestamp_millis())
        .unwrap_or_default()
}

fn describe_metric(metric_key: &str) -> (String, String) {
    // `key#2` 表示同一批次内的第二个同名传感器；`dimm_#1` 中的编号属于名称本身。
    if let Some((base, occurrence)) = metric_key.rsplit_once('#') {
        if !base.ends_with('_') && occurrence.parse::<u32>().is_ok() {
            let (label, category) = describe_metric(base);
            return (format!("{label} #{occurrence}"), category);
        }
    }

    if let Some((core_index, metric)) = parse_core_key(metric_key) {
        let (name, category) = match metric {
            "effective_clock" => (tr("effective clock", "有效频率"), tr("Clock", "频率")),
            "clock" => (tr("clock", "当前频率"), tr("Clock", "频率")),
            "c0_residency" => (tr("active time", "活跃占比"), tr("Load", "负载")),
            "temp" => (tr("Temperature", "温度"), tr("Temperature", "温度")),
            "power" => (tr("Power", "功耗"), tr("Power", "功耗")),
            "vid" => ("VID", tr("Voltage", "电压")),
            "multiplier" => (tr("multiplier", "倍频"), tr("Clock", "频率")),
            "thread.0.load" => (tr("thread 0 load", "线程 0 负载"), tr("Load", "负载")),
            "thread.1.load" => (tr("thread 1 load", "线程 1 负载"), tr("Load", "负载")),
            other => (other, tr("Other", "其他")),
        };
        return (tr_format!("CPU core {core_index} {name}", "CPU 核心 {core_index} {name}"), category.to_string());
    }

    let (label, category) = match metric_key {
        "cpu.package.temp" | "raw.temperature.core_(tctl_tdie)" => (tr("CPU temperature", "CPU 温度"), tr("Temperature", "温度")),
        "cpu.ppt.power" | "cpu.package.power" | "raw.power.package" => (tr("CPU power", "CPU 功耗"), tr("Power", "功耗")),
        "cpu.effective_clock" => (tr("CPU clock", "CPU 频率"), tr("Clock", "频率")),
        "cpu.ppt.limit" => (tr("CPU power limit (PPT)", "CPU 功耗上限（PPT）"), tr("Power", "功耗")),
        "cpu.pl1.limit" => (tr("CPU sustained power limit (PL1)", "CPU 持续功耗上限（PL1）"), tr("Power", "功耗")),
        "cpu.pl2.limit" => (tr("CPU short-term power limit (PL2)", "CPU 短时功耗上限（PL2）"), tr("Power", "功耗")),
        "cpu.tdc.current" => (tr("CPU sustained current (TDC)", "CPU 持续电流（TDC）"), tr("Current", "电流")),
        "cpu.tdc.limit" => (tr("CPU sustained current limit (TDC)", "CPU 持续电流上限（TDC）"), tr("Current", "电流")),
        "cpu.edc.current" => (tr("CPU peak current (EDC)", "CPU 瞬时电流（EDC）"), tr("Current", "电流")),
        "cpu.edc.limit" => (tr("CPU peak current limit (EDC)", "CPU 瞬时电流上限（EDC）"), tr("Current", "电流")),
        "cpu.temp.limit" => (tr("CPU temperature limit", "CPU 温度上限"), tr("Temperature", "温度")),
        "cpu.clock.limit" => (tr("CPU clock limit", "CPU 频率上限"), tr("Clock", "频率")),
        "cpu.vcore" => (tr("CPU core voltage", "CPU 核心电压"), tr("Voltage", "电压")),
        "gpu.core.temp" => (tr("GPU temperature", "GPU 温度"), tr("Temperature", "温度")),
        "gpu.package.power" => (tr("GPU power", "GPU 功耗"), tr("Power", "功耗")),
        "gpu.board.power" => (tr("GPU board power", "GPU 整卡功耗"), tr("Power", "功耗")),
        "gpu.core.power" => (tr("GPU core power", "GPU 核心功耗"), tr("Power", "功耗")),
        "gpu.core.clock" => (tr("GPU clock", "GPU 频率"), tr("Clock", "频率")),
        "gpu.load" => (tr("GPU load", "GPU 负载"), tr("Load", "负载")),
        "memory.used" | "raw.data.memory_used" => (tr("Memory used", "已用内存"), tr("Memory", "内存")),
        "raw.data.memory_available" => (tr("Memory available", "可用内存"), tr("Memory", "内存")),
        "raw.load.memory" => (tr("Memory load", "内存负载"), tr("Load", "负载")),
        "raw.data.virtual_memory_used" => (tr("Virtual memory used", "已用虚拟内存"), tr("Memory", "内存")),
        "raw.data.virtual_memory_available" => (tr("Virtual memory available", "可用虚拟内存"), tr("Memory", "内存")),
        "raw.load.virtual_memory" => (tr("Virtual memory load", "虚拟内存负载"), tr("Load", "负载")),
        "raw.load.cpu_total" => (tr("Total CPU load", "CPU 总负载"), tr("Load", "负载")),
        "raw.load.cpu_core_max" => (tr("Busiest CPU core load", "CPU 单核峰值负载"), tr("Load", "负载")),
        "raw.temperature.gpu_memory_junction" => (tr("GPU memory junction temperature", "GPU 显存结温"), tr("Temperature", "温度")),
        _ => return describe_raw_metric(metric_key),
    };

    (label.to_string(), category.to_string())
}

fn describe_raw_metric(metric_key: &str) -> (String, String) {
    let mut segments = metric_key.trim_start_matches("raw.").splitn(2, '.');
    let sensor_type = segments.next().unwrap_or_default();
    let sensor_name = segments.next().unwrap_or(sensor_type);
    let category = match sensor_type {
        "temperature" => tr("Temperature", "温度"),
        "power" => tr("Power", "功耗"),
        "clock" | "frequency" => tr("Clock", "频率"),
        "load" => tr("Load", "负载"),
        "voltage" => tr("Voltage", "电压"),
        "current" => tr("Current", "电流"),
        "fan" => tr("Fan speed", "风扇转速"),
        "control" => tr("Fan control", "风扇控制"),
        "timing" => tr("Memory timing", "内存时序"),
        "throughput" => tr("Throughput", "吞吐量"),
        "data" | "smalldata" => tr("Data", "数据量"),
        _ => tr("Other", "其他"),
    };
    let name = sensor_name
        .split('_')
        .filter(|word| !word.is_empty())
        .map(humanize_metric_word)
        .collect::<Vec<_>>()
        .join(" ");

    let label = if category == tr("Other", "其他") {
        name
    } else {
        format!("{name} {category}")
    };
    (label, category.to_string())
}

fn humanize_metric_word(word: &str) -> String {
    let bare = word.trim_matches(|value: char| !value.is_ascii_alphabetic());
    if matches!(bare, "cpu" | "gpu" | "ccd" | "ccds" | "d3d" | "dimm" | "soc" | "vid" | "smu") {
        return word.to_ascii_uppercase();
    }

    let mut characters = word.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

pub fn normalize_metric_unit(metric_key: &str, unit: &str) -> String {
    if unit == "Percent" {
        return "%".to_string();
    }
    if unit != "Unknown" {
        return unit.to_string();
    }
    if metric_key == "gpu.core.temp" {
        return "C".to_string();
    }

    // 旧录制没有保存单位，按 LibreHardwareMonitor 的传感器类型补全。
    let sensor_type = metric_key.strip_prefix("raw.").and_then(|key| key.split('.').next());
    match sensor_type {
        Some("temperature") => "C",
        Some("load" | "control" | "level") => "%",
        Some("clock") => "MHz",
        Some("voltage") => "V",
        Some("current") => "A",
        Some("power") => "W",
        Some("fan") => "RPM",
        Some("data") => "GiB",
        Some("smalldata") => "MiB",
        Some("throughput") => "B/s",
        Some("timing") => "ns",
        Some("factor") => "x",
        _ => unit,
    }
    .to_string()
}
