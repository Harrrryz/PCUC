use pcuc_contracts::MetricSample;
use recorder_agent::{
    db::open_database,
    taskbar::{
        settings::{load_settings, save_settings, TaskbarSettings},
        TaskbarItem, TaskbarView, Tone,
    },
};

fn sample(key: &str, value: f64) -> MetricSample {
    MetricSample { key: key.into(), value, unit: String::new(), quality_flag: "valid".into() }
}

fn samples(cpu_temperature: f64) -> Vec<MetricSample> {
    vec![
        sample("cpu.package.temp", cpu_temperature),
        sample("cpu.temp.limit", 75.0),
        sample("cpu.ppt.power", 56.2),
        sample("gpu.core.temp", 42.9),
        sample("gpu.package.power", 16.3),
    ]
}

#[test]
fn shows_the_chosen_numbers() {
    let view = TaskbarView::new(&[TaskbarItem::CpuTemperature, TaskbarItem::GpuPower], &samples(55.6));
    let numbers = view.numbers.iter().map(|number| (number.text.as_str(), number.tone)).collect::<Vec<_>>();
    assert_eq!(numbers, [("56", Tone::Cpu), ("16", Tone::Gpu)]);
    assert_eq!(view.tooltip, "CPU 56 °C · 56 W\nGPU 43 °C · 16 W");
}

#[test]
fn turns_red_close_to_the_temperature_limit() {
    let tone = |temperature| TaskbarView::new(&[TaskbarItem::CpuTemperature], &samples(temperature)).numbers[0].tone;
    assert_eq!((tone(69.9), tone(70.0)), (Tone::Cpu, Tone::Hot));
}

#[test]
fn never_keeps_an_old_number_when_there_is_no_reading() {
    let view = TaskbarView::new(&[TaskbarItem::CpuTemperature], &[]);
    assert_eq!((view.numbers[0].text.as_str(), view.tooltip.as_str()), ("–", "PCUC"));

    let invalid = MetricSample { quality_flag: "invalid_zero".into(), ..sample("cpu.package.temp", 0.0) };
    assert_eq!(TaskbarView::new(&[TaskbarItem::CpuTemperature], &[invalid]).numbers[0].text, "–");
}

#[test]
fn shows_only_the_cpu_temperature_until_changed() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    assert_eq!(load_settings(&conn).unwrap().items, [TaskbarItem::CpuTemperature]);

    let chosen = vec![TaskbarItem::GpuTemperature, TaskbarItem::CpuPower, TaskbarItem::CpuPower];
    save_settings(&conn, &TaskbarSettings { items: chosen }).unwrap();
    assert_eq!(load_settings(&conn).unwrap().items, [TaskbarItem::CpuPower, TaskbarItem::GpuTemperature]);

    save_settings(&conn, &TaskbarSettings { items: vec![] }).unwrap();
    assert!(load_settings(&conn).unwrap().items.is_empty());
}

#[cfg(windows)]
#[test]
fn draws_readable_numbers_at_every_scale() {
    use recorder_agent::taskbar::icon::draw_text;

    for size in [16, 20, 24, 32, 48] {
        for text in ["5", "56", "105", "–"] {
            let pixels = draw_text(text, size, 0x12_34_56).unwrap();
            assert_eq!(pixels.len(), (size * size) as usize);
            let solid = pixels.iter().filter(|pixel| **pixel >> 24 > 128).count();
            assert!(solid > 0, "{text} at {size}");
            assert!(pixels.iter().all(|pixel| *pixel == 0 || pixel & 0xFF_FFFF == 0x12_34_56));
        }
        // 两位数要占满宽度的大部分，否则看不清。
        let pixels = draw_text("56", size, 0).unwrap();
        let columns = (0..size).filter(|x| (0..size).any(|y| pixels[(y * size + x) as usize] >> 24 > 64)).count();
        assert!(columns as i32 * 4 >= size * 3, "{columns} of {size}");
    }
}
