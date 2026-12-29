use recorder_agent::{
    db::open_database,
    session::{
        models::ReviewTimeRange,
        relations::{compare_related, Dimension, Situation},
        storage::{insert_process_sample, insert_session, insert_telemetry_sample},
    },
};
use tempfile::NamedTempFile;

fn at(second: i64) -> String {
    (chrono::DateTime::UNIX_EPOCH + chrono::Duration::seconds(second)).to_rfc3339()
}

/// 功耗都是 55 W：前 100 秒一个核心忙，60°C；后 100 秒两个核心忙，54°C；最后 40 秒跑分。
#[test]
fn separates_the_number_of_busy_cores_at_the_same_power() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "s1", &at(0)).unwrap();
    let transaction = conn.unchecked_transaction().unwrap();
    for second in 0..240 {
        let (temperature, second_core) = if second < 100 { (60.0, 5.0) } else { (54.0, 90.0) };
        for (key, value) in [
            ("cpu.ppt.power", 55.0),
            ("cpu.package.temp", temperature),
            ("cpu.core.0.c0_residency", 90.0),
            ("cpu.core.1.c0_residency", second_core),
            ("cpu.core.0.clock", 5400.0),
        ] {
            insert_telemetry_sample(&conn, "s1", &at(second), key, value, "", "valid").unwrap();
        }
        if second >= 200 {
            insert_process_sample(&conn, "s1", &at(second), "Cinebench.exe", 1, None, None, None, 200.0, 1, "x").unwrap();
        }
    }
    transaction.commit().unwrap();
    let compare = |dimensions: &[Dimension], situation| {
        compare_related(&conn, "s1", &ReviewTimeRange::default(), dimensions, situation).unwrap()
    };

    let groups = compare(&[Dimension::Power, Dimension::BusyCores], Situation::Everyday);
    let summary = groups.iter().map(|group| (group.group.join(" / "), group.temperature_c)).collect::<Vec<_>>();
    assert_eq!(
        summary,
        [("50-60 W / 1 busy cores".to_string(), Some(60.0)), ("50-60 W / 2 busy cores".to_string(), Some(54.0))]
    );
    assert!((95..100).contains(&groups[0].seconds) && groups[0].is_reliable);
    assert_eq!((groups[0].highest_core_clock_mhz, groups[0].fan_rpm), (Some(5400.0), None));

    let tests = compare(&[Dimension::BusyCores], Situation::Tests);
    assert_eq!((tests.len(), tests[0].is_reliable), (1, false));
    // 没有风扇数据时没有可以比较的组。
    assert!(compare(&[Dimension::FanDuty], Situation::Everyday).is_empty());
}
