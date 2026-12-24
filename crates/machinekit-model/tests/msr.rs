//! ROADMAP M1: the MSR table.

use machinekit_model::msr::{self, Evidence, MsrClass, MsrSet, TABLE};

#[test]
fn table() {
    for pair in TABLE.windows(2) {
        assert!(pair[0].index < pair[1].index, "{:#x}", pair[1].index);
    }
    for entry in TABLE {
        assert_eq!(msr::info(entry.index), Some(entry));
        let synthetic = (0x4000_0000..=0x4000_00FF).contains(&entry.index);
        assert_eq!(entry.class == MsrClass::HyperV, synthetic, "{}", entry.name);
        assert_eq!(
            entry.evidence == Evidence::Unconfirmed,
            synthetic,
            "{}",
            entry.name
        );
        assert!(matches!(entry.width, 32 | 64));
    }
    let efer = msr::info(0xC000_0080).unwrap();
    assert_eq!((efer.name, efer.width, efer.saved), ("EFER", 64, true));
    assert!(!msr::info(0x4000_0081).unwrap().saved);
    assert_eq!(msr::class(0x4000_00FF), MsrClass::HyperV);
    assert_eq!(msr::class(0x4000_0100), MsrClass::Unknown);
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
