use recorder_agent::hardware::{
    topology::{build_topology, detect_topology, CoreType, CpuTopology, LogicalProcessor},
    whea::parse_hardware_errors,
};

/// 9900X：每个 CCD 启用 6 个核心，第二个 CCD 的 APIC ID 从 16 开始。
fn ryzen_9900x() -> CpuTopology {
    let processors = (0..12)
        .chain(16..28)
        .map(|apic_id| LogicalProcessor {
            apic_id,
            smt_shift: 1,
            l3_sharing_threads: Some(12),
            core_type: None,
        })
        .collect::<Vec<_>>();
    build_topology(&processors)
}

#[test]
fn numbers_cores_contiguously_and_keeps_hardware_ids() {
    let cores = ryzen_9900x().cores;

    assert_eq!(cores.len(), 12);
    assert_eq!((cores[5].ccd_index, cores[5].apic_core_id), (Some(0), 5));
    assert_eq!((cores[6].ccd_index, cores[6].apic_core_id), (Some(1), 8));
    assert_eq!((cores[11].core_index, cores[11].apic_core_id), (11, 13));
}

/// 两个带超线程的 P 核，加一组四个 E 核。
#[test]
fn tells_performance_and_efficient_cores_apart() {
    let processor = |apic_id, eax| LogicalProcessor {
        apic_id,
        smt_shift: 1,
        l3_sharing_threads: None,
        core_type: CoreType::from_cpuid(eax),
    };
    let processors = (0..4)
        .map(|apic_id| processor(apic_id, 0x4000_0001))
        .chain([16, 18, 20, 22].map(|apic_id| processor(apic_id, 0x2000_0001)))
        .collect::<Vec<_>>();
    let types = build_topology(&processors).cores.iter().map(|core| core.core_type).collect::<Vec<_>>();

    assert_eq!(types[..2], [Some(CoreType::Performance); 2]);
    assert_eq!(types[2..], [Some(CoreType::Efficient); 4]);
    assert_eq!(CoreType::from_cpuid(0), None);
}

#[test]
fn detects_topology_consistent_with_this_machine() {
    let topology = detect_topology();
    let threads = topology.cores.len() << topology.smt_shift;

    if !topology.cores.is_empty() {
        assert!(threads >= std::thread::available_parallelism().unwrap().get());
    }
}

#[test]
fn maps_whea_events_to_cores() {
    let xml = "<Event xmlns='x'><System><EventID>19</EventID><Level>3</Level>\
        <TimeCreated SystemTime='2026-12-26T20:00:01.1234567Z'/><EventRecordID>77</EventRecordID></System>\
        <EventData><Data Name='ErrorSource'>1</Data><Data Name='ApicId'>19</Data><Data Name='ErrorType'>9</Data></EventData></Event>\r\n\
        <Event xmlns='x'><System><EventID Qualifiers='0'>18</EventID><Level>2</Level>\
        <TimeCreated SystemTime=\"2026-12-26T20:00:02Z\"/><EventRecordID>78</EventRecordID></System>\
        <EventData><Data Name=\"ApicId\">0x4</Data></EventData></Event>\
        <Event xmlns='x'><System><EventID>47</EventID><Level>3</Level>\
        <TimeCreated SystemTime='2026-12-26T20:00:03Z'/><EventRecordID>79</EventRecordID></System></Event>";

    let errors = parse_hardware_errors(xml, &ryzen_9900x());

    assert_eq!(errors.len(), 3);
    assert_eq!((errors[0].record_id, errors[0].core_index), (77, Some(7)));
    assert_eq!((errors[0].severity.as_str(), errors[0].component.as_str()), ("corrected", "cpu"));
    assert_eq!(errors[0].error_type.as_deref(), Some("9"));
    assert_eq!((errors[1].severity.as_str(), errors[1].core_index), ("error", Some(2)));
    assert_eq!((errors[2].component.as_str(), errors[2].core_index), ("memory", None));
}

#[test]
fn keeps_gpu_driver_errors_apart_from_cpu_errors() {
    // 编号 19 在 WHEA 里是 CPU 错误，显卡驱动用到同样的编号时不能混淆。
    let event = |provider: &str, id: u32, level: u32| {
        format!(
            "<Event xmlns='x'><System><Provider Name={provider}/><EventID Qualifiers='0'>{id}</EventID><Level>{level}</Level>\
             <TimeCreated SystemTime='2026-11-28T05:21:27.9477208Z'/><EventRecordID>{id}</EventRecordID></System>\
             <EventData><Data>\\Device\\Video3</Data></EventData></Event>"
        )
    };
    let xml = event("'nvlddmkm'", 19, 2) + &event("\"Display\"", 4101, 3) + &event("'Microsoft-Windows-WHEA-Logger'", 18, 2);

    let errors = parse_hardware_errors(&xml, &ryzen_9900x());

    assert_eq!(errors.iter().map(|error| error.is_gpu()).collect::<Vec<_>>(), [true, true, false]);
    assert_eq!((errors[0].event_id, errors[0].core_index), (19, None));
}

#[test]
fn ignores_empty_or_malformed_event_output() {
    assert!(parse_hardware_errors("", &ryzen_9900x()).is_empty());
    assert!(parse_hardware_errors("<Event><System></System></Event>", &ryzen_9900x()).is_empty());
}
