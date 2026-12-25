//! ROADMAP M1: the MSR table.

use machinekit_model::msr::{self, Evidence, MsrClass, MsrSet, TABLE};

#[test]
fn table() {
    for pair in TABLE.windows(2) {
        assert!(pair[0].index < pair[1].index, "{:#x}", pair[1].index);
    }
    for entry in TABLE {
        assert_eq!(msr::info(entry.index), Some(entry));
        // Every table entry from `0x40000000` to the last nested `SINT` is a Hyper-V one.
        let synthetic = (0x4000_0000..=0x4000_109F).contains(&entry.index);
        assert_eq!(entry.class == MsrClass::HyperV, synthetic, "{}", entry.name);
        assert_eq!(entry.evidence, Evidence::Read, "{}", entry.name);
        assert!(matches!(entry.width, 32 | 64));
    }
    let efer = msr::info(0xC000_0080).unwrap();
    assert_eq!((efer.name, efer.width, efer.saved), ("EFER", 64, true));
    assert!(!msr::info(0x4000_0081).unwrap().saved);
    for (index, name) in [
        (msr::HV_GUEST_OS_ID, "HV_X64_MSR_GUEST_OS_ID"),
        (msr::HV_HYPERCALL, "HV_X64_MSR_HYPERCALL"),
        (msr::HV_VP_INDEX, "HV_X64_MSR_VP_INDEX"),
        (msr::HV_TIME_REF_COUNT, "HV_X64_MSR_TIME_REF_COUNT"),
        (msr::HV_REFERENCE_TSC, "HV_X64_MSR_REFERENCE_TSC"),
        (msr::HV_TSC_FREQUENCY, "HV_X64_MSR_TSC_FREQUENCY"),
        (msr::HV_APIC_FREQUENCY, "HV_X64_MSR_APIC_FREQUENCY"),
        (msr::HV_SCONTROL, "HV_X64_MSR_SCONTROL"),
        (msr::HV_SVERSION, "HV_X64_MSR_SVERSION"),
        (msr::HV_SIEFP, "HV_X64_MSR_SIEFP"),
        (msr::HV_SIMP, "HV_X64_MSR_SIMP"),
        (msr::HV_EOM, "HV_X64_MSR_EOM"),
        (msr::HV_SINT0, "HV_X64_MSR_SINT0"),
        (msr::HV_STIMER0_CONFIG, "HV_X64_MSR_STIMER0_CONFIG"),
    ] {
        assert_eq!(msr::info(index).unwrap().name, name);
    }
    assert_eq!(msr::class(0x4000_00FF), MsrClass::HyperV);
    // Above the first page only a listed index is Hyper-V.
    assert_eq!(msr::class(0x4000_0109), MsrClass::Unknown);
    assert_eq!(msr::class(0x4000_10A0), MsrClass::Unknown);
    assert_eq!(msr::class(0x1234), MsrClass::Unknown);

    let mut set = MsrSet::new();
    set.push(0x1234, 1);
    set.push(0x4000_00FE, 2);
    set.push(0x1234, 3);
    assert_eq!(
        set.entries().len(),
        3,
        "unknown and repeated entries are kept"
    );
    assert_eq!(set.get(0x1234), Some(1));
    set.set(0x1234, 4);
    set.set(0x10, 5);
    assert_eq!(
        (set.get(0x1234), set.get(0x10), set.entries().len()),
        (Some(4), Some(5), 4)
    );

    let base = msr::ApicBase(0xFEE0_0D00);
    assert!(base.bootstrap() && base.x2apic() && base.enabled());
    assert_eq!(base.base(), 0xFEE0_0000);
}

#[test]
fn documented_msrs_above_the_first_page_are_hyper_v() {
    // Addresses and names as in TLFS 6.0b appendix C.
    for (index, name, saved) in [
        (0x4000_0100, "CRASH_P0", true),
        (0x4000_0104, "CRASH_P4", true),
        (0x4000_0105, "CRASH_CTL", false),
        (0x4000_0106, "REENLIGHTENMENT_CONTROL", true),
        (0x4000_0107, "TSC_EMULATION_CONTROL", true),
        (0x4000_0108, "TSC_EMULATION_STATUS", false),
        (0x4000_0114, "STIME_UNHALTED_TIMER_CONFIG", true),
        (0x4000_0115, "STIME_UNHALTED_TIMER_COUNT", true),
        (0x4000_1002, "NESTED_VP_INDEX", false),
        (0x4000_1080, "NESTED_SCONTROL", true),
        (0x4000_1084, "NESTED_EOM", false),
        (0x4000_1090, "NESTED_SINT0", true),
        (0x4000_109F, "NESTED_SINT15", true),
    ] {
        assert_eq!(msr::class(index), MsrClass::HyperV, "{index:#x}");
        let entry = msr::info(index).unwrap();
        assert_eq!(entry.name, format!("HV_X64_MSR_{name}"));
        assert_eq!(entry.saved, saved, "{name}");
    }
}
