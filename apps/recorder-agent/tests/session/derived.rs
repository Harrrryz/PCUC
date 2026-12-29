use recorder_agent::{
    db::open_database,
    session::{
        derived::load_derived_signals,
        models::ReviewTimeRange,
        storage::{insert_session, insert_telemetry_sample},
    },
};
use tempfile::NamedTempFile;

fn at(second: i64) -> String {
    (chrono::DateTime::UNIX_EPOCH + chrono::Duration::seconds(second)).to_rfc3339()
}

/// 30 秒空闲，之后满载 120 秒：温度几秒内从 50 升到 60，再慢慢升到 66；中间停顿 2 秒。
#[test]
fn finds_what_single_readings_do_not_show() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "s1", &at(0)).unwrap();
    let transaction = conn.unchecked_transaction().unwrap();
    for second in 0..150 {
        let elapsed = (second - 30) as f64;
        let is_pause = (100..102).contains(&second);
        let (power, core_power, temperature, activity) = if second < 30 || is_pause {
            (36.0, 1.5, if is_pause { 63.0 } else { 50.0 }, 2.0)
        } else {
            (126.0, 45.0, 60.0 + elapsed / 20.0, 99.0)
        };
        for (key, value) in [
            ("cpu.ppt.power", power),
            ("cpu.package.temp", temperature),
            ("cpu.core.0.power", core_power),
            ("cpu.core.1.power", core_power),
            ("cpu.core.0.c0_residency", activity),
            ("cpu.core.1.c0_residency", activity),
            ("cpu.core.0.clock", 5000.0),
            ("cpu.core.1.clock", 5000.0),
            ("cpu.core.0.effective_clock", if activity > 50.0 { 4990.0 } else { 50.0 }),
            ("cpu.core.1.effective_clock", if activity > 50.0 { 4500.0 } else { 50.0 }),
        ] {
            insert_telemetry_sample(&conn, "s1", &at(second), key, value, "", "valid").unwrap();
        }
    }
    transaction.commit().unwrap();

    let signals = load_derived_signals(&conn, "s1", &ReviewTimeRange::default()).unwrap();

    // 核心 1 标称频率一样，实际只跑到九成；空闲时的低频率不算。
    let ratios = signals.core_clock_check.iter().map(|core| core.effective_to_clock_ratio).collect::<Vec<_>>();
    assert_eq!(ratios, [0.998, 0.9]);
    let split = signals.power_split.iter().map(|split| (split.busy_cores, split.outside_cores_watts)).collect::<Vec<_>>();
    assert_eq!(split, [("none", 33.0), ("1-2", 36.0)]);

    assert_eq!(signals.load_steps.len(), 1);
    let step = &signals.load_steps[0];
    assert_eq!((step.busy_cores, step.power_before_watts, step.power_after_watts), (2, 36.0, 126.0));
    assert_eq!(step.temperature_before_c, 50.0);
    assert!((60.0..60.5).contains(&step.temperature_after_seconds_c), "{step:?}");
    assert!((62.5..63.1).contains(&step.temperature_after_one_minute_c), "{step:?}");
    assert!(step.temperature_at_end_c > 65.5 && step.followed_seconds >= 115, "{step:?}");
}
