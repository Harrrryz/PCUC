use recorder_agent::{
    db::open_database,
    session::{
        models::ReviewTimeRange,
        storage::{insert_process_sample, insert_session, insert_telemetry_sample},
        usage_profile::{load_usage_profile, simulate_fan_curve, CurvePoint, FanCurve, LoadBand},
    },
};
use rusqlite::Connection;
use tempfile::NamedTempFile;

fn at(second: i64) -> String {
    (chrono::DateTime::UNIX_EPOCH + chrono::Duration::seconds(second)).to_rfc3339()
}

/// 10 分钟轻载，每分钟有一次 4 秒的升温（52 → 62°C），风扇跟着从 40% 冲到 70%；之后跑 5 分钟分。
fn seed(file: &NamedTempFile) -> Connection {
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "s1", &at(0)).unwrap();
    let transaction = conn.unchecked_transaction().unwrap();
    for second in 0..900 {
        let is_test = second >= 600;
        let is_spike = !is_test && second % 60 >= 30 && second % 60 < 34;
        let (power, temperature, duty) = match (is_test, is_spike) {
            (true, _) => (125.0, 65.0, 70.0),
            (_, true) => (60.0, 62.0, 70.0),
            _ => (40.0, 52.0, 40.0),
        };
        for (key, value) in [
            ("cpu.ppt.power", power),
            ("cpu.core.0.c0_residency", if is_spike || is_test { 95.0 } else { 5.0 }),
            ("cpu.package.temp", temperature),
            ("raw.control.cpu_fan", duty),
            ("raw.fan.cpu_fan", duty * 20.0),
        ] {
            insert_telemetry_sample(&conn, "s1", &at(second), key, value, "", "valid").unwrap();
        }
        if is_test {
            insert_process_sample(&conn, "s1", &at(second), "Cinebench.exe", 1, None, None, None, 2_300.0, 1, "x").unwrap();
        }
    }
    transaction.commit().unwrap();
    conn
}

fn curve(points: &[(f64, f64)], step_up_seconds: f64) -> FanCurve {
    let points = points.iter().map(|(temperature_c, duty_percent)| CurvePoint {
        temperature_c: *temperature_c,
        duty_percent: *duty_percent,
    });
    FanCurve { fan_name: None, points: points.collect(), step_up_seconds, step_down_seconds: 10.0 }
}

#[test]
fn describes_everyday_use_without_benchmarks() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);

    let profile = load_usage_profile(&conn, "s1", &ReviewTimeRange::default()).unwrap().unwrap();

    assert!((profile.hours * 3_600.0 - 597.0).abs() < 1.0);
    // 只有一个核心忙，功耗不高，但要和空闲分开。
    let bands = |bands: &[LoadBand]| bands.iter().map(|band| (band.load, band.temperature_c.median)).collect::<Vec<_>>();
    assert_eq!(bands(&profile.load_bands), [("idle", 52.0), ("1-2 cores", 62.0)]);
    assert_eq!(bands(&profile.during_tests), [("1-2 cores", 65.0)]);
    let spikes = profile.temperature_spikes.unwrap();
    assert!((spikes.per_hour - 60.0).abs() < 1.0, "{spikes:?}");
    assert_eq!((spikes.median_start_c, spikes.median_peak_c, spikes.median_seconds), (52.0, 62.0, 5.0));
    assert_eq!((profile.fan_name.as_deref(), profile.can_read_core_load), (Some("cpu_fan"), true));
    let fan = profile.fan.unwrap();
    assert!((fan.surges_per_hour - 60.0).abs() < 1.0);
    assert_eq!((fan.duty_percent.median, fan.duty_percent.max), (40.0, 70.0));
}

#[test]
fn compares_a_new_fan_curve_with_the_recorded_one() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    let simulate = |curve: &FanCurve| simulate_fan_curve(&conn, "s1", &ReviewTimeRange::default(), curve).unwrap();

    let steep = simulate(&curve(&[(52.0, 40.0), (62.0, 70.0)], 0.0)).unwrap();
    assert!((steep.simulated.surges_per_hour - steep.actual.surges_per_hour).abs() < 0.1);
    let smooth = simulate(&curve(&[(50.0, 40.0), (65.0, 50.0), (75.0, 90.0)], 5.0)).unwrap();
    assert_eq!(smooth.simulated.surges_per_hour, 0.0);
    assert!(smooth.simulated.duty_change_per_minute < smooth.actual.duty_change_per_minute / 4.0);
    let current = smooth.current_curve.iter().map(|point| (point.temperature_c, point.duty_percent)).collect::<Vec<_>>();
    assert_eq!(current, [(52.0, 40.0), (62.0, 70.0), (66.0, 70.0)]);
    assert_eq!(smooth.usual_temperature_c, [52.0, 52.0]);
    let test = &smooth.during_tests[0];
    assert_eq!((test.load, test.actual_median_duty, test.simulated_median_duty.round()), ("1-2 cores", 70.0, 50.0));
    // 40% 到 70% 之间实际转过，90% 没有。
    let rpm = smooth.curve.iter().map(|point| point.estimated_rpm).collect::<Vec<_>>();
    assert_eq!(rpm, [Some(800.0), Some(1000.0), None]);

    assert!(simulate(&curve(&[(50.0, 40.0)], 0.0)).is_err());
    assert!(simulate(&curve(&[(50.0, 60.0), (60.0, 40.0)], 0.0)).is_err());
    assert!(simulate(&curve(&[(50.0, 40.0), (60.0, 140.0)], 0.0)).is_err());
}

/// 另一台电脑：没有 PPT 和活跃占比，风扇只有编号。
#[test]
fn works_with_the_readings_of_another_computer() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "s1", &at(0)).unwrap();
    let transaction = conn.unchecked_transaction().unwrap();
    for second in 0..400 {
        let busy = if second % 4 == 0 { 90.0 } else { 5.0 };
        for (key, value) in [
            ("cpu.package.temp", 50.0 + busy / 10.0),
            ("cpu.package.power", 30.0),
            ("raw.load.p_core_#1", busy),
            ("raw.load.e_core_#1", 2.0),
            ("raw.fan.fan_#1", 800.0),
            ("raw.fan.fan_#2", 1000.0),
            ("raw.control.fan_#2", 40.0),
        ] {
            insert_telemetry_sample(&conn, "s1", &at(second), key, value, "", "valid").unwrap();
        }
    }
    transaction.commit().unwrap();

    let profile = load_usage_profile(&conn, "s1", &ReviewTimeRange::default()).unwrap().unwrap();
    assert_eq!(profile.load_bands.iter().map(|band| band.load).collect::<Vec<_>>(), ["idle", "1-2 cores"]);
    assert_eq!(profile.load_bands[0].power_watts.unwrap().median, 30.0);
    assert_eq!((profile.fan_name, profile.available_fans.len()), (None, 2));

    let mut request = curve(&[(50.0, 40.0), (70.0, 60.0)], 3.0);
    let simulate = |curve: &FanCurve| simulate_fan_curve(&conn, "s1", &ReviewTimeRange::default(), curve).unwrap();
    assert!(simulate(&request).unwrap_err().contains("fan_#1、fan_#2"));
    request.fan_name = Some("fan_#2".into());
    assert_eq!(simulate(&request).unwrap().fan_name, "fan_#2");
    request.fan_name = Some("fan_#1".into());
    assert!(simulate(&request).unwrap_err().contains("not a percentage"));
}