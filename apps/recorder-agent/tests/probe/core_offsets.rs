use recorder_agent::{
    hardware::topology::CpuCore,
    probe::core_offsets::{assign_offsets_to_cores, CoreOffsetSlot},
};

fn cores() -> Vec<CpuCore> {
    (0..12)
        .map(|index| CpuCore {
            core_index: index,
            ccd_index: Some(index / 6),
            apic_core_id: index + index / 6 * 2,
            core_type: None,
        })
        .collect()
}

fn slots() -> Vec<CoreOffsetSlot> {
    (0..2)
        .flat_map(|ccd| {
            [0, 1, 2, 3, 6, 7].map(|slot| CoreOffsetSlot { ccd, slot, offset: -((ccd * 10 + slot) as i32) })
        })
        .collect()
}

#[test]
fn skips_disabled_slots_when_numbering_cores() {
    let offsets = assign_offsets_to_cores(&slots(), &cores()).unwrap();

    assert_eq!(offsets.len(), 12);
    assert_eq!(offsets[&3], -3);
    assert_eq!(offsets[&4], -6);
    assert_eq!(offsets[&6], -10);
    assert_eq!(offsets[&11], -17);
}

#[test]
fn rejects_offsets_that_do_not_match_the_cores() {
    assert!(assign_offsets_to_cores(&slots()[1..], &cores()).is_err());
    assert!(assign_offsets_to_cores(&[], &[]).is_err());
    let mut shifted = slots();
    shifted[5].ccd = 1;
    assert!(assign_offsets_to_cores(&shifted, &cores()).is_err());
}
