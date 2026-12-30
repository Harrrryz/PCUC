use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{params, Connection, OptionalExtension};

use crate::{
    hardware::{topology::{CoreType, CpuCore}, whea::HardwareError},
    session::{
        models::PersistedTelemetrySample,
        storage::load_session_summary,
        tuning::{
            build_core_tuning_report, parse_core_key, CoreTuningReport, TuningProfile, BOARD_VCORE_KEY, CLOCK_LIMIT_KEY,
            LIMIT_KEYS, LOADED_THRESHOLD_PERCENT,
        },
    },
};

pub fn insert_cpu_cores(conn: &Connection, session_id: &str, cores: &[CpuCore]) -> anyhow::Result<()> {
    for core in cores {
        conn.execute(
            "INSERT OR REPLACE INTO session_cpu_cores(session_id, core_index, ccd_index, apic_core_id, core_type)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, core.core_index, core.ccd_index, core.apic_core_id, core.core_type.map(CoreType::id)],
        )?;
    }
    Ok(())
}

pub fn load_cpu_cores(conn: &Connection, session_id: &str) -> anyhow::Result<Vec<CpuCore>> {
    let mut statement = conn.prepare(
        "SELECT core_index, ccd_index, apic_core_id, core_type
         FROM session_cpu_cores WHERE session_id = ?1 ORDER BY core_index",
    )?;
    let cores = statement
        .query_map([session_id], |row| {
            Ok(CpuCore {
                core_index: row.get(0)?,
                ccd_index: row.get(1)?,
                apic_core_id: row.get(2)?,
                core_type: row.get::<_, Option<String>>(3)?.as_deref().and_then(CoreType::from_id),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(cores)
}

/// 重复读取到的同一条事件会被忽略，返回实际新增的数量。
pub fn insert_hardware_errors(
    conn: &Connection,
    session_id: &str,
    errors: &[HardwareError],
) -> anyhow::Result<usize> {
    let mut inserted = 0;
    for error in errors {
        inserted += conn.execute(
            "INSERT OR IGNORE INTO hardware_errors(
                session_id, record_id, timestamp_utc, event_id, severity, component, error_type, apic_id, core_index
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                session_id,
                error.record_id as i64,
                error.timestamp_utc,
                error.event_id,
                error.severity,
                error.component,
                error.error_type,
                error.apic_id,
                error.core_index
            ],
        )?;
    }
    Ok(inserted)
}

pub fn load_hardware_errors(conn: &Connection, session_id: &str) -> anyhow::Result<Vec<HardwareError>> {
    let mut statement = conn.prepare(
        "SELECT record_id, timestamp_utc, event_id, severity, component, error_type, apic_id, core_index
         FROM hardware_errors WHERE session_id = ?1 ORDER BY timestamp_utc, record_id",
    )?;
    let errors = statement
        .query_map([session_id], |row| {
            Ok(HardwareError {
                record_id: row.get::<_, i64>(0)? as u64,
                timestamp_utc: row.get(1)?,
                event_id: row.get(2)?,
                severity: row.get(3)?,
                component: row.get(4)?,
                error_type: row.get(5)?,
                apic_id: row.get(6)?,
                core_index: row.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(errors)
}

pub fn save_tuning_profile(
    conn: &Connection,
    session_id: &str,
    profile: &TuningProfile,
) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO session_tuning_profiles(session_id, profile_json) VALUES (?1, ?2)
         ON CONFLICT(session_id) DO UPDATE SET profile_json = excluded.profile_json",
        params![session_id, serde_json::to_string(profile)?],
    )?;
    Ok(())
}

pub fn load_tuning_profile(conn: &Connection, session_id: &str) -> anyhow::Result<TuningProfile> {
    let profile_json = conn
        .query_row(
            "SELECT profile_json FROM session_tuning_profiles WHERE session_id = ?1",
            [session_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    Ok(match profile_json {
        Some(profile_json) => serde_json::from_str(&profile_json)?,
        None => TuningProfile::default(),
    })
}

/// 最近一次未正常结束的录制及其最后一次活动时间，用于补录死机前后的硬件错误。
pub fn load_last_incomplete_session(conn: &Connection) -> anyhow::Result<Option<(String, String, String)>> {
    let session = conn
        .query_row(
            "SELECT session_id, started_at_utc,
                    MAX(started_at_utc,
                        COALESCE((SELECT MAX(timestamp_utc) FROM sample_batches
                                  WHERE session_id = sessions.session_id), ''))
             FROM sessions WHERE ended_at_utc IS NULL
             ORDER BY started_at_utc DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    Ok(session)
}

pub fn load_core_tuning_report(
    conn: &Connection,
    session_id: &str,
    start_at_utc: Option<&str>,
    end_at_utc: Option<&str>,
) -> anyhow::Result<Option<CoreTuningReport>> {
    if load_session_summary(conn, session_id)?.is_none() {
        return Ok(None);
    }

    let start_at_utc = start_at_utc.unwrap_or("");
    let end_at_utc = end_at_utc.unwrap_or("9999-12-31T23:59:59Z");
    let cpu_keys = LIMIT_KEYS
        .iter()
        .flat_map(|(_, value_key, limit_key)| [*value_key, *limit_key])
        .chain([BOARD_VCORE_KEY, CLOCK_LIMIT_KEY])
        .collect::<Vec<_>>();
    let cpu_keys = serde_json::to_string(&cpu_keys)?;
    let activity = scan_core_activity(conn, session_id, start_at_utc, end_at_utc)?;
    // 大部分时间没有核心满载，只读满载的时刻，长时间的数据也能很快算完。
    let (source, batches) = match &activity {
        Some(activity) => (
            "json_each(?5) AS loaded CROSS JOIN sample_batches AS b ON b.id = loaded.value",
            serde_json::to_string(&activity.batches)?,
        ),
        None => ("sample_batches AS b", "[]".to_string()),
    };
    let mut statement = conn.prepare(&format!(
        "SELECT b.timestamp_utc, m.key, v.value, m.unit, q.name
         FROM {source}
         CROSS JOIN telemetry_values AS v ON v.batch_id = b.id AND v.metric_id IN (
           SELECT id FROM metrics
           WHERE key LIKE 'cpu.core.%.c0_residency' OR key LIKE 'cpu.core.%.effective_clock'
              OR key LIKE 'cpu.core.%.power' OR key LIKE 'cpu.core.%.temp' OR key LIKE 'cpu.core.%.vid'
              OR key LIKE 'cpu.core.%.load' OR key IN (SELECT value FROM json_each(?4)))
         JOIN metrics AS m ON m.id = v.metric_id
         JOIN labels AS q ON q.id = v.quality_id
         WHERE b.session_id = ?1 AND b.timestamp_utc >= ?2 AND b.timestamp_utc <= ?3 AND ?5 IS NOT NULL"
    ))?;
    let telemetry = statement
        .query_map(params![session_id, start_at_utc, end_at_utc, cpu_keys, batches], |row| {
            Ok(PersistedTelemetrySample {
                timestamp_utc: row.get(0)?,
                key: row.get(1)?,
                value: row.get(2)?,
                unit: row.get(3)?,
                quality_flag: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;    let errors = load_hardware_errors(conn, session_id)?
        .into_iter()
        .filter(|error| {
            error.timestamp_utc.as_str() >= start_at_utc && error.timestamp_utc.as_str() <= end_at_utc
        })
        .collect::<Vec<_>>();

    let mut report = build_core_tuning_report(
        session_id,
        &telemetry,
        &load_cpu_cores(conn, session_id)?,
        &errors,
        load_tuning_profile(conn, session_id)?,
    );
    if let Some(activity) = activity {
        for core in &mut report.cores {
            core.sample_count = activity.sample_counts.get(&core.core_index).copied().unwrap_or_default();
        }
        // 最高值要看全程，空闲核心的最高值不一定出现在满载的时刻。
        let highest = load_core_maximums(conn, session_id, start_at_utc, end_at_utc)?;
        for core in &mut report.cores {
            let find = |metric: &str| highest.get(&format!("cpu.core.{}.{metric}", core.core_index)).copied();
            core.max_effective_clock_mhz = find("effective_clock");
            core.max_temperature_c = find("temp");
        }
    }
    Ok(Some(report))
}

fn load_core_maximums(
    conn: &Connection,
    session_id: &str,
    start_at_utc: &str,
    end_at_utc: &str,
) -> anyhow::Result<BTreeMap<String, f64>> {
    let maximums = conn
        .prepare(
            "SELECT m.key, MAX(v.value) FROM sample_batches AS b
             CROSS JOIN telemetry_values AS v ON v.batch_id = b.id AND v.metric_id IN (
               SELECT id FROM metrics WHERE key LIKE 'cpu.core.%.effective_clock' OR key LIKE 'cpu.core.%.temp')
             JOIN metrics AS m ON m.id = v.metric_id
             WHERE b.session_id = ?1 AND b.timestamp_utc >= ?2 AND b.timestamp_utc <= ?3
               AND v.quality_id = (SELECT id FROM labels WHERE name = 'valid')
             GROUP BY m.key",
        )?
        .query_map([session_id, start_at_utc, end_at_utc], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(maximums)
}

struct CoreActivityScan {
    /// 有核心满载的时刻，以及最后一个时刻（用来读取当前的上限）。
    batches: BTreeSet<i64>,
    sample_counts: BTreeMap<u32, usize>,
}

/// 没有活跃占比数据时返回 `None`，例如旧录制。
fn scan_core_activity(
    conn: &Connection,
    session_id: &str,
    start_at_utc: &str,
    end_at_utc: &str,
) -> anyhow::Result<Option<CoreActivityScan>> {
    let metrics = conn
        .prepare("SELECT id, key FROM metrics WHERE key LIKE 'cpu.core.%.c0_residency'")?
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter_map(|(id, key)| Some((id, parse_core_key(&key)?.0)))
        .collect::<BTreeMap<_, _>>();
    let ids = metrics.keys().map(i64::to_string).collect::<Vec<_>>().join(",");
    let mut statement = conn.prepare(&format!(
        "SELECT b.id, v.metric_id, v.value FROM sample_batches AS b
         CROSS JOIN telemetry_values AS v ON v.batch_id = b.id AND v.metric_id IN ({ids})
         WHERE b.session_id = ?1 AND b.timestamp_utc >= ?2 AND b.timestamp_utc <= ?3
         ORDER BY b.timestamp_utc"
    ))?;
    let mut rows = statement.query([session_id, start_at_utc, end_at_utc])?;
    let mut scan = CoreActivityScan { batches: BTreeSet::new(), sample_counts: BTreeMap::new() };
    let mut last_batch = None;
    while let Some(row) = rows.next()? {
        let batch = row.get::<_, i64>(0)?;
        last_batch = Some(batch);
        *scan.sample_counts.entry(metrics[&row.get::<_, i64>(1)?]).or_default() += 1;
        if row.get::<_, f64>(2)? >= LOADED_THRESHOLD_PERCENT {
            scan.batches.insert(batch);
        }
    }
    let Some(last_batch) = last_batch else {
        return Ok(None);
    };
    scan.batches.insert(last_batch);
    Ok(Some(scan))
}
