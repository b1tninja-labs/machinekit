//! ROADMAP M1: the validator.

use machinekit_model::msr::{self, MsrSet};
use machinekit_model::regs::{Registers, Segment, SegmentAttributes, TableRegister};
use machinekit_model::validate::{self, Apic, Cpu, Input, Rule, Severity};

fn segment(selector: u16, rights: u32, limit: u32) -> Segment {
    Segment {
        selector,
        base: 0,
        limit,
        attributes: SegmentAttributes::from_vmx(rights),
    }
}

/// A 64-bit kernel.
fn long_mode() -> Registers {
    let data = segment(0x18, 0xC093, 0xFFFF_FFFF);
    Registers {
        rip: 0xFFFF_8000_0010_0000,
        rflags: 2,
        cs: segment(0x10, 0xA09B, 0xFFFF_FFFF),
        ss: data,
        ds: data,
        es: data,
        fs: data,
        gs: data,
        ldtr: segment(0, 0x1_0000, 0),
        tr: segment(0x40, 0x8B, 0x67),
        gdtr: TableRegister {
            base: 0xFFFF_8000_0000_1000,
            limit: 0x7F,
        },
        idtr: TableRegister {
            base: 0xFFFF_8000_0000_2000,
            limit: 0xFFF,
        },
        cr0: 0x8005_0033,
        cr3: 0x1000,
        cr4: 0x20,
        efer: 0xD01,
        ..Registers::default()
    }
}

fn rules(input: &Input<'_>) -> Vec<Rule> {
    validate::x64(input).into_iter().map(|f| f.rule).collect()
}

fn broken(change: impl FnOnce(&mut Registers)) -> Vec<Rule> {
    let mut r = long_mode();
    change(&mut r);
    rules(&Input::new(&r, &MsrSet::new()))
}

#[test]
#[allow(clippy::too_many_lines, clippy::single_range_in_vec_init)] // one table of cases; one RAM range
fn x64() {
    let good = long_mode();
    let mut msrs = MsrSet::new();
    msrs.push(msr::APIC_BASE, 0xFEE0_0900);
    msrs.push(msr::EFER, 0xD01);
    msrs.push(msr::PAT, 0x0007_0406_0007_0406);
    let memory = [0..0x10_0000u64];
    let input = Input {
        apic: Some(Apic { svr: 0x1FF, tpr: 0 }),
        memory: Some(&memory),
        ..Input::new(&good, &msrs)
    };
    assert_eq!(validate::x64(&input), []);

    // One change, one rule.
    assert_eq!(broken(|r| r.cr0 |= 1 << 32), [Rule::Cr0Reserved]);
    assert_eq!(
        broken(|r| r.cr0 |= 1 << 29),
        [Rule::Cr0NotWriteThroughWithoutCacheDisable]
    );
    assert_eq!(broken(|r| r.cr3 |= 1 << 52), [Rule::Cr3Reserved]);
    assert_eq!(broken(|r| r.cr3 |= 3 << 61), []);
    assert_eq!(broken(|r| r.cr4 |= 1 << 15), [Rule::Cr4Reserved]);
    assert_eq!(
        broken(|r| {
            r.cr4 |= 1 << 23;
            r.cr0 &= !(1 << 16);
        }),
        [Rule::Cr4CetWithoutWriteProtect]
    );
    assert_eq!(broken(|r| r.cr8 = 16), [Rule::Cr8Range]);
    assert_eq!(broken(|r| r.efer |= 1 << 9), [Rule::EferReserved]);
    assert_eq!(broken(|r| r.efer &= !(1 << 8)), [Rule::EferLongModeActive]);
    assert_eq!(
        broken(|r| r.efer &= !(1 << 10)),
        [Rule::EferLongModeActive, Rule::RipWidth]
    );
    assert_eq!(broken(|r| r.cr4 = 0), [Rule::LongModeWithoutPae]);
    assert_eq!(broken(|r| r.rflags = 0), [Rule::RflagsReserved]);
    assert_eq!(
        broken(|r| r.rflags |= 1 << 17).first(),
        Some(&Rule::RflagsVm)
    );
    assert_eq!(broken(|r| r.dr6 = 1 << 32), [Rule::DebugReserved]);
    assert_eq!(broken(|r| r.dr7 = 1 << 36), [Rule::DebugReserved]);
    assert_eq!(broken(|r| r.gdtr.base = 1 << 60), [Rule::NonCanonical]);
    assert_eq!(
        broken(|r| r.cs.attributes.db = true),
        [Rule::CodeLongAndDefault32]
    );
    assert_eq!(
        broken(|r| r.cs.attributes.present = false),
        [Rule::SegmentPresent]
    );
    assert_eq!(broken(|r| r.ds.base = 1 << 32), [Rule::SegmentBase]);
    assert_eq!(broken(|r| r.ds.attributes.kind = 2), [Rule::SegmentType]);
    assert_eq!(broken(|r| r.ds.limit = 0x10), [Rule::SegmentGranularity]);
    assert_eq!(broken(|r| r.ss.selector |= 3), [Rule::SegmentPrivilege]);
    assert_eq!(broken(|r| r.tr.selector |= 4), [Rule::SegmentSelector]);

    // Width follows the processor.
    let mut wide = long_mode();
    wide.gdtr.base = 1 << 50;
    let narrow = Input {
        cpu: Cpu {
            physical_bits: 40,
            linear_bits: 48,
        },
        ..Input::new(&wide, &msrs)
    };
    assert_eq!(rules(&narrow), [Rule::NonCanonical]);
    assert_eq!(rules(&Input::new(&wide, &msrs)), []);

    // Every finding comes back, not the first; severity separates the vendor-specific ones.
    let mut bad = long_mode();
    bad.cr0 &= !1;
    bad.cr3 = 0x20_0000;
    bad.cr4 |= 1 << 15;
    bad.rflags = 0;
    bad.fs.base = 0x7000;
    let mut listed = MsrSet::new();
    listed.push(msr::APIC_BASE, 0xFEE0_0400);
    listed.push(msr::FS_BASE, 0);
    listed.push(msr::LSTAR, 1 << 60);
    listed.push(msr::PAT, 2);
    listed.push(0x1234, 1);
    listed.push(0x1234, 1);
    let found = rules(&Input {
        memory: Some(&memory),
        apic: Some(Apic { svr: 0x100, tpr: 0 }),
        ..Input::new(&bad, &listed)
    });
    assert_eq!(
        found,
        [
            Rule::Cr0PagingWithoutProtection,
            Rule::Cr3Unmapped,
            Rule::Cr4Reserved,
            Rule::RflagsReserved,
            Rule::NonCanonical,
            Rule::ApicX2WithoutEnable,
            Rule::ApicDisabledButSoftwareEnabled,
            Rule::MsrDuplicate,
            Rule::MsrMismatch,
            Rule::PatEncoding,
        ]
    );

    let mut priority = Input::new(&good, &msrs);
    priority.apic = Some(Apic {
        svr: 0x1FF,
        tpr: 0x20,
    });
    let findings = validate::x64(&priority);
    assert_eq!(findings.len(), 1);
    assert_eq!(
        (findings[0].rule, findings[0].severity),
        (Rule::Cr8Tpr, Severity::Error)
    );
    assert!(findings[0].to_string().starts_with("error: Cr8Tpr: "));
}
