use recorder_agent::{
    db::open_database,
    session::{
        fans::load_fan_behavior,
        models::ReviewTimeRange,
        storage::{insert_session, insert_telemetry_sample},
    },
};
use tempfile::NamedTempFile;

fn at(second: i64) -> String {
    (chrono::DateTime::UNIX_EPOCH + chrono::Duration::seconds(second)).to_rfc3339()
}

/// 60 秒空闲，再满载 200 秒：前 100 秒风扇 50%，之后 80%。
#[test]
fn relates_fan_speed_to_temperature_once_the_load_is_steady() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "s1", &at(0)).unwrap();
    let transaction = conn.unchecked_transaction().unwrap();
    for second in 0..260 {
        let (power, temperature, duty) = match second {
            0..60 => (40.0, 50.0, if second % 2 == 0 { 40.0 } else { 45.0 }),
            // 跑分两轮之间的停顿。
            100..103 => (70.0, 68.0, 50.0),
            60..160 => (125.0, 70.0, 50.0),
            _ => (124.0, 65.0, 80.0),
        };
        for (key, value) in [
            ("cpu.ppt.power", power),
            ("cpu.package.temp", temperature),
            ("raw.control.cpu_fan", duty),
            ("raw.fan.cpu_fan", duty * 20.0),
            ("raw.fan.aio_pump", 0.0),
        ] {
            insert_telemetry_sample(&conn, "s1", &at(second), key, value, "", "valid").unwrap();
        }
    }
    transaction.commit().unwrap();

    let fans = load_fan_behavior(&conn, "s1", &ReviewTimeRange::default()).unwrap();

    assert_eq!(fans.len(), 1);
    let fan = &fans[0];
    assert_eq!((fan.name.as_str(), fan.compared_with), ("cpu_fan", "cpu"));
    assert_eq!(fan.by_temperature.iter().map(|group| group.temperature_c).collect::<Vec<_>>(), [50.0, 65.0, 70.0]);
    let steady = fan
        .at_steady_heavy_load
        .iter()
        .map(|group| (group.duty_percent, group.temperature_c, group.rpm, group.seconds))
        .collect::<Vec<_>>();
    // 满载的前 60 秒温度还没稳定，不统计。
    assert_eq!(steady, [(Some(50.0), 70.0, 1000.0, 40), (Some(80.0), 65.0, 1600.0, 100)]);
    // 空闲时每秒来回 5%。
    assert!((60.0..90.0).contains(&fan.duty_change_per_minute.unwrap()));
}
