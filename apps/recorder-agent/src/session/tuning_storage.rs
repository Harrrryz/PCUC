use rusqlite::{params, Connection, OptionalExtension};

use crate::{
    hardware::{topology::CpuCore, whea::HardwareError},
    session::{
        models::PersistedTelemetrySample,
        storage::load_session_summary,
        tuning::{build_core_tuning_report, CoreTuningReport, TuningProfile, BOARD_VCORE_KEY, CLOCK_LIMIT_KEY, LIMIT_KEYS},
    },
};

pub fn insert_cpu_cores(conn: &Connection, session_id: &str, cores: &[CpuCore]) -> anyhow::Result<()> {
    for core in cores {
        conn.execute(
            "INSERT OR REPLACE INTO session_cpu_cores(session_id, core_index, ccd_index, apic_core_id)
             VALUES (?1, ?2, ?3, ?4)",
            params![session_id, core.core_index, core.ccd_index, core.apic_core_id],
        )?;
    }
    Ok(())
}

pub fn load_cpu_cores(conn: &Connection, session_id: &str) -> anyhow::Result<Vec<CpuCore>> {
    let mut statement = conn.prepare(
        "SELECT core_index, ccd_index, apic_core_id
         FROM session_cpu_cores WHERE session_id = ?1 ORDER BY core_index",
    )?;
    let cores = statement
        .query_map([session_id], |row| {
            Ok(CpuCore {
                core_index: row.get(0)?,
                ccd_index: row.get(1)?,
                apic_core_id: row.get(2)?,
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
    let mut statement = conn.prepare(
        "SELECT timestamp_utc, key, value, unit, quality_flag FROM telemetry
         WHERE session_id = ?1 AND timestamp_utc >= ?2 AND timestamp_utc <= ?3
           AND (key LIKE 'cpu.core.%' OR key IN (SELECT value FROM json_each(?4)))",
    )?;
    let telemetry = statement
        .query_map([session_id, start_at_utc, end_at_utc, cpu_keys.as_str()], |row| {
            Ok(PersistedTelemetrySample {
                timestamp_utc: row.get(0)?,
                key: row.get(1)?,
                value: row.get(2)?,
                unit: row.get(3)?,
                quality_flag: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let errors = load_hardware_errors(conn, session_id)?
        .into_iter()
        .filter(|error| {
            error.timestamp_utc.as_str() >= start_at_utc && error.timestamp_utc.as_str() <= end_at_utc
        })
        .collect::<Vec<_>>();

    Ok(Some(build_core_tuning_report(
        session_id,
        &telemetry,
        &load_cpu_cores(conn, session_id)?,
        &errors,
        load_tuning_profile(conn, session_id)?,
    )))
}
