//! Hand-built buffers for every structure.

use machinekit_core::{Error, Limits, Result};
use machinekit_kvm::map::Vcpu;
use machinekit_kvm::*;
use machinekit_model::chipset::Access;
use machinekit_model::lapic::Bank;
use machinekit_model::msr;
use machinekit_model::regs::Gpr;

fn limits() -> Limits {
    Limits::default()
}

fn put(out: &mut [u8], at: usize, value: u64, len: usize) {
    out[at..at + len].copy_from_slice(&value.to_le_bytes()[..len]);
}

fn regs_bytes() -> Vec<u8> {
    let mut b = vec![0; 144];
    for i in 0..18 {
        put(&mut b, 8 * i, 0x100 + i as u64, 8);
    }
    b
}

/// Segment `i` has base `0x1000 * (i + 1)`, selector `8 * (i + 1)`.
fn sregs_common(b: &mut [u8]) {
    for i in 0..8 {
        let at = 24 * i;
        put(b, at, 0x1000 * (i as u64 + 1), 8);
        put(b, at + 8, 0xFFFF_FFFF, 4);
        put(b, at + 12, 8 * (i as u64 + 1), 2);
        // type 11, present, dpl 3, db 0, s 1, l 1, g 1, avl 0, unusable 0
        b[at + 14..at + 23].copy_from_slice(&[11, 1, 3, 0, 1, 1, 1, 0, 0]);
    }
    for (i, at) in [192, 208].into_iter().enumerate() {
        put(b, at, 0x9000 + i as u64, 8);
        put(b, at + 8, 0x7F + i as u64, 2);
    }
    for i in 0..7 {
        // cr0 cr2 cr3 cr4 cr8 efer apic_base
        put(b, 224 + 8 * i, 0x20 + i as u64, 8);
    }
    put(b, 272, 0xFEE0_0900, 8);
}

fn sregs_bytes() -> Vec<u8> {
    let mut b = vec![0; 312];
    sregs_common(&mut b);
    b
}

fn sregs2_bytes() -> Vec<u8> {
    let mut b = vec![0; 320];
    sregs_common(&mut b);
    put(&mut b, 280, 1, 8);
    put(&mut b, 288, 0xABC, 8);
    b
}

fn msrs_bytes(entries: &[(u32, u64)]) -> Vec<u8> {
    let mut b = vec![0; 8 + 16 * entries.len()];
    put(&mut b, 0, entries.len() as u64, 4);
    for (i, &(index, data)) in entries.iter().enumerate() {
        put(&mut b, 8 + 16 * i, u64::from(index), 4);
        put(&mut b, 16 + 16 * i, data, 8);
    }
    b
}

fn cpuid_bytes() -> Vec<u8> {
    let mut b = vec![0; 8 + 40];
    put(&mut b, 0, 1, 4);
    // leaf 0xD, sub-leaf 2: 256 bytes at offset 576.
    put(&mut b, 8, 0xD, 4);
    put(&mut b, 12, 2, 4);
    put(&mut b, 20, 256, 4);
    put(&mut b, 24, 576, 4);
    b
}

fn irqchip_bytes(id: u32) -> Vec<u8> {
    let mut b = vec![0; 520];
    put(&mut b, 0, u64::from(id), 4);
    if id == 2 {
        put(&mut b, 8, 0xFEC0_0000, 8);
        put(&mut b, 16, 0x11, 4);
        put(&mut b, 20, 2, 4);
        put(&mut b, 24, 0x0010, 4);
        put(&mut b, 32 + 8 * 4, 0x0100_0000_0001_8034, 8);
    } else {
        // last_irr irr imr isr priority_add irq_base read_reg_select poll special_mask init_state auto_eoi
        // rotate sfnm init4 elcr elcr_mask
        b[8..24].copy_from_slice(&[1, 2, 3, 4, 5, 0x30, 1, 0, 1, 2, 1, 0, 1, 1, 0x0C, 0xF8]);
    }
    b
}

fn pit_bytes() -> Vec<u8> {
    let mut b = vec![0; 112];
    // channel 0: count 65536, latched 0x1234, rw_mode 3, mode 2, gate 1
    put(&mut b, 0, 0x1_0000, 4);
    put(&mut b, 4, 0x1234, 2);
    b[6] = 1;
    b[12] = 3;
    b[13] = 2;
    b[15] = 1;
    put(&mut b, 16, 77, 8);
    // channel 1: count 1000, rw_mode 1
    put(&mut b, 24, 1000, 4);
    b[24 + 12] = 1;
    // channel 2: rw_mode 2
    b[48 + 12] = 2;
    put(&mut b, 72, 1, 4);
    b
}

fn xsave_bytes() -> Vec<u8> {
    let mut b = vec![0; 4096];
    put(&mut b, 512, 0b111, 8);
    put(&mut b, 24, 0x1F80, 4);
    b
}

type Decode = fn(&[u8], &Limits) -> Result<()>;

fn all() -> Vec<(&'static str, Vec<u8>, Decode)> {
    vec![
        ("regs", regs_bytes(), |b, l| Regs::decode(b, l).map(drop)),
        ("sregs", sregs_bytes(), |b, l| Sregs::decode(b, l).map(drop)),
        ("sregs2", sregs2_bytes(), |b, l| {
            Sregs2::decode(b, l).map(drop)
        }),
        ("debugregs", vec![1; 128], |b, l| {
            DebugRegs::decode(b, l).map(drop)
        }),
        ("fpu", vec![1; 416], |b, l| Fpu::decode(b, l).map(drop)),
        ("msrs", msrs_bytes(&[(0x10, 5), (0x174, 6)]), |b, l| {
            Msrs::decode(b, l).map(drop)
        }),
        ("cpuid", cpuid_bytes(), |b, l| Cpuid::decode(b, l).map(drop)),
        ("lapic", vec![0; 1024], |b, l| Lapic::decode(b, l).map(drop)),
        ("xsave", xsave_bytes(), |b, l| Xsave::decode(b, l).map(drop)),
        ("xcrs", vec![0; 392], |b, l| Xcrs::decode(b, l).map(drop)),
        ("events", vec![0; 64], |b, l| Events::decode(b, l).map(drop)),
        ("mp_state", vec![0; 4], |b, l| {
            MpState::decode(b, l).map(drop)
        }),
        ("pic", irqchip_bytes(0), |b, l| {
            Irqchip::decode(b, l).map(drop)
        }),
        ("ioapic", irqchip_bytes(2), |b, l| {
            Irqchip::decode(b, l).map(drop)
        }),
        ("pit2", pit_bytes(), |b, l| PitState::decode(b, l).map(drop)),
        ("pit", vec![0; 72], |b, l| {
            PitState::decode_legacy(b, l).map(drop)
        }),
    ]
}

#[test]
fn every_prefix_is_truncated_and_extra_bytes_are_refused() {
    for (name, bytes, decode) in all() {
        assert_eq!(decode(&bytes, &limits()), Ok(()), "{name}");
        for n in 0..bytes.len() {
            assert!(
                matches!(decode(&bytes[..n], &limits()), Err(Error::Truncated { .. })),
                "{name} prefix {n}"
            );
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(
            matches!(decode(&longer, &limits()), Err(Error::Invalid { .. })),
            "{name} longer"
        );
    }
}

#[test]
fn hostile_bytes_never_panic_and_limits_apply() {
    for (name, bytes, decode) in all() {
        for at in 0..bytes.len() {
            let mut b = bytes.clone();
            b[at] ^= 0xFF;
            let _ = decode(&b, &limits());
        }
        let _ = decode(&vec![0xFF; bytes.len()], &limits());
        let tight = Limits {
            max_input: 3,
            ..limits()
        };
        assert!(
            matches!(
                decode(&bytes, &tight),
                Err(Error::Limit {
                    limit: "max_input",
                    ..
                })
            ),
            "{name}"
        );
    }
    // A count far past the bytes present is refused without allocating for it.
    for decode in [
        |b: &[u8], l: &Limits| Msrs::decode(b, l).map(drop),
        |b: &[u8], l: &Limits| Cpuid::decode(b, l).map(drop),
    ] {
        let huge = [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0];
        assert!(matches!(
            decode(&huge, &limits()),
            Err(Error::Limit {
                limit: "max_count",
                ..
            })
        ));
        let open = Limits {
            max_count: u64::MAX,
            ..limits()
        };
        assert!(matches!(decode(&huge, &open), Err(Error::Truncated { .. })));
    }
    let mut bad = irqchip_bytes(0);
    bad[0] = 3;
    assert!(Irqchip::decode(&bad, &limits()).is_err());
    let mut xcrs = vec![0; 392];
    xcrs[0] = 17;
    assert!(Xcrs::decode(&xcrs, &limits()).is_err());
}

fn vcpu() -> Vcpu {
    let l = limits();
    let mut lapic = vec![0; 1024];
    put(&mut lapic, 0x20, 0x0300_0000, 4);
    put(&mut lapic, 0x210, 2, 4);
    let mut debug = vec![0; 128];
    put(&mut debug, 24, 0xD3, 8);
    put(&mut debug, 32, 0xD6, 8);
    put(&mut debug, 40, 0xD7, 8);
    Vcpu {
        regs: Some(Regs::decode(&regs_bytes(), &l).unwrap()),
        sregs: Some(Sregs::decode(&sregs_bytes(), &l).unwrap()),
        debugregs: Some(DebugRegs::decode(&debug, &l).unwrap()),
        msrs: Some(Msrs::decode(&msrs_bytes(&[(0x10, 5), (msr::STAR, 9)]), &l).unwrap()),
        lapic: Some(Lapic::decode(&lapic, &l).unwrap()),
        xsave: Some(Xsave::decode(&xsave_bytes(), &l).unwrap()),
        ..Vcpu::default()
    }
}

#[test]
fn vcpu_maps_to_the_model() {
    let mapped = vcpu().to_model(2, &limits()).unwrap();
    assert_eq!(mapped.vp.index, 2);
    let r = mapped.vp.registers.unwrap();
    // kvm_regs order: rax rbx rcx rdx rsi rdi rsp rbp r8.. rip rflags
    for (register, at) in [
        (Gpr::Rax, 0),
        (Gpr::Rbx, 1),
        (Gpr::Rcx, 2),
        (Gpr::Rdx, 3),
        (Gpr::Rsi, 4),
        (Gpr::Rdi, 5),
        (Gpr::Rsp, 6),
        (Gpr::Rbp, 7),
        (Gpr::R8, 8),
        (Gpr::R15, 15),
    ] {
        assert_eq!(r.gpr(register), 0x100 + at, "{register:?}");
    }
    assert_eq!((r.rip, r.rflags), (0x110, 0x111));
    // kvm_sregs order: cs ds es fs gs ss tr ldt
    for (segment, n) in [r.cs, r.ds, r.es, r.fs, r.gs, r.ss, r.tr, r.ldtr]
        .into_iter()
        .zip(1_u16..)
    {
        assert_eq!(
            (segment.base, segment.selector),
            (0x1000 * u64::from(n), 8 * n)
        );
    }
    let a = r.cs.attributes;
    assert!(a.present && a.code_or_data && a.long && a.granularity && !a.db && !a.unusable);
    assert_eq!((a.kind, a.dpl, r.cs.limit), (11, 3, 0xFFFF_FFFF));
    assert_eq!(
        (r.gdtr.base, r.gdtr.limit, r.idtr.base),
        (0x9000, 0x7F, 0x9001)
    );
    assert_eq!(
        (r.cr0, r.cr2, r.cr3, r.cr4, r.cr8, r.efer),
        (0x20, 0x21, 0x22, 0x23, 0x24, 0x25)
    );
    assert_eq!((r.dr, r.dr6, r.dr7), ([0, 0, 0, 0xD3], 0xD6, 0xD7));

    let msrs = mapped.vp.msrs.unwrap();
    assert_eq!(msrs.get(msr::STAR), Some(9));
    assert_eq!(msrs.get(msr::APIC_BASE), Some(0xFEE0_0900));
    let page = mapped.vp.lapic.unwrap();
    assert_eq!(page.id(), 3);
    assert!(page.vector_bit(Bank::Irr, 33));
    assert_eq!(mapped.vp.xsave.unwrap(), xsave_bytes());
    assert_eq!(mapped.gaps, []);
}

#[test]
fn what_has_no_home_is_reported() {
    let l = limits();
    let mut v = vcpu();
    let mut xcrs = vec![0; 392];
    put(&mut xcrs, 0, 1, 4);
    put(&mut xcrs, 16, 7, 8);
    v.xcrs = Some(Xcrs::decode(&xcrs, &l).unwrap());
    v.fpu = Some(Fpu::decode(&[3; 416], &l).unwrap());
    let mut events = vec![0; 64];
    events[9] = 14;
    put(&mut events, 56, 0xCAFE, 8);
    v.events = Some(Events::decode(&events, &l).unwrap());
    v.mp_state = Some(MpState { mp_state: 3 });
    v.sregs2 = Some(Sregs2::decode(&sregs2_bytes(), &l).unwrap());
    let mut list = msrs_bytes(&[(msr::APIC_BASE, 1), (msr::EFER, 2)]);
    list[12] = 0xEE;
    v.msrs = Some(Msrs::decode(&list, &l).unwrap());

    let gaps = v.to_model(0, &l).unwrap().gaps;
    let find = |field: &str| {
        gaps.iter()
            .find(|g| g.field == field)
            .unwrap_or_else(|| panic!("no gap {field}: {gaps:?}"))
    };
    assert_eq!(find("xcrs (number, value)").value[4..], 7u64.to_le_bytes());
    assert_eq!(find("fpu").value, [3; 416]);
    assert_eq!(find("events.interrupt").value[1], 14);
    assert_eq!(
        find("events.exception_payload").value,
        0xCAFEu64.to_le_bytes()
    );
    assert_eq!(find("mp_state").value, 3u32.to_le_bytes());
    assert_eq!(find("sregs2.pdptrs").value[..2], [0xBC, 0x0A]);
    assert_eq!(find("sregs.apic_base").kind, GapKind::Conflict);
    assert_eq!(find("sregs.efer").kind, GapKind::Conflict);
    assert_eq!(find("msr_entry.reserved").value[0], 0xEE);
}

#[test]
fn incomplete_inputs_are_not_filled_in() {
    let l = limits();
    let full = vcpu();
    let only_regs = Vcpu {
        regs: full.regs,
        debugregs: full.debugregs,
        ..Vcpu::default()
    };
    let mapped = only_regs.to_model(0, &l).unwrap();
    assert_eq!(mapped.vp.registers, None);
    assert_eq!(mapped.vp.msrs, None);
    let kept = mapped
        .gaps
        .iter()
        .find(|g| g.field == "regs without sregs")
        .unwrap();
    assert_eq!(kept.value, regs_bytes());
    assert!(
        mapped
            .gaps
            .iter()
            .any(|g| g.field == "debugregs without registers")
    );

    let no_debug = Vcpu {
        debugregs: None,
        ..full
    };
    let gaps = no_debug.to_model(0, &l).unwrap().gaps;
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].kind, GapKind::NotSupplied);
}

#[test]
fn x2apic_id_and_odd_segment_bytes_are_reported() {
    let l = limits();
    let mut v = vcpu();
    let s = v.sregs.as_mut().unwrap();
    s.apic_base |= 1 << 10;
    s.cs.present = 2;
    s.ds.kind = 0x20;
    let gaps = v.to_model(0, &l).unwrap().gaps;
    let fields: Vec<_> = gaps.iter().map(|g| (g.field, g.index, g.kind)).collect();
    assert_eq!(
        fields,
        [
            ("segment.present", 1, GapKind::DoesNotFit),
            ("segment.type", 3, GapKind::DoesNotFit),
            ("lapic.id (x2APIC)", 0, GapKind::DoesNotFit),
        ]
    );
}

#[test]
fn interrupt_controllers_and_timer_map_to_the_model() {
    let l = limits();
    let chip = Irqchip::decode(&irqchip_bytes(0), &l).unwrap();
    let IrqchipBody::PicMaster(state) = chip.chip else {
        panic!("{chip:?}")
    };
    let (pic, gaps) = state.to_model();
    assert_eq!((pic.irr, pic.imr, pic.isr), (2, 3, 4));
    assert_eq!((pic.lowest_priority, pic.vector(1)), (4, 0x31));
    assert!(pic.read_isr && pic.special_mask && pic.auto_eoi() && !pic.poll);
    assert_eq!(pic.icw[3], 0x12);
    let elcr = gaps.iter().find(|g| g.field == "pic.elcr").unwrap();
    assert_eq!(elcr.value, [0x0C]);

    let chip = Irqchip::decode(&irqchip_bytes(2), &l).unwrap();
    let IrqchipBody::Ioapic(state) = chip.chip else {
        panic!("{chip:?}")
    };
    let (ioapic, gaps) = state.to_model();
    assert_eq!(
        (ioapic.select, ioapic.id, ioapic.irr),
        (0x11, 2 << 24, 0x10)
    );
    let entry = ioapic.redirection[4];
    assert_eq!((entry.vector(), entry.destination()), (0x34, 1));
    assert!(entry.level_triggered() && entry.masked());
    assert!(gaps.iter().any(|g| g.field == "ioapic.base_address"));

    let (pit, gaps) = PitState::decode(&pit_bytes(), &l).unwrap().to_model();
    assert_eq!((pit[0].count, pit[0].latched_count), (0, Some(0x1234)));
    assert_eq!((pit[0].mode(), pit[0].gate), (2, true));
    assert_eq!(
        pit.map(|c| c.access),
        [Access::LowHigh, Access::Low, Access::High]
    );
    assert_eq!(pit[1].count, 1000);
    assert!(gaps.iter().all(|g| g.kind != GapKind::DoesNotFit));
    let time = gaps
        .iter()
        .find(|g| g.field == "pit.count_load_time")
        .unwrap();
    assert_eq!(time.value, 77u64.to_le_bytes());
}

#[test]
fn cpuid_leaf_d_places_the_xsave_components() {
    let l = limits();
    let cpuid = Cpuid::decode(&cpuid_bytes(), &l)
        .unwrap()
        .xsave_cpuid()
        .unwrap();
    let area = Xsave::decode(&xsave_bytes(), &l)
        .unwrap()
        .area(&cpuid, &l)
        .unwrap();
    assert_eq!(area.mxcsr(), 0x1F80);
    assert_eq!(area.component_bytes(2).map(<[u8]>::len), Some(256));
}

#[test]
fn an_xcr_slot_past_the_count_is_reported_if_anything_is_in_it() {
    let l = limits();
    let slot_gaps = |bytes: &[u8]| {
        let v = Vcpu {
            xcrs: Some(Xcrs::decode(bytes, &l).unwrap()),
            ..Vcpu::default()
        };
        let gaps = v.to_model(0, &l).unwrap().gaps;
        gaps.into_iter()
            .filter(|g| g.field == "xcrs.unused_slot")
            .collect::<Vec<_>>()
    };
    // `nr_xcrs` is 1; the slots are 16 bytes each from offset 8.
    let mut xcrs = vec![0; 392];
    put(&mut xcrs, 0, 1, 4);
    assert_eq!(slot_gaps(&xcrs), []);
    for (field, offset) in [("number", 0), ("reserved", 4), ("value", 8)] {
        let mut changed = xcrs.clone();
        changed[8 + 15 * 16 + offset] = 0x5A;
        let found = slot_gaps(&changed);
        assert_eq!(found.len(), 1, "{field}");
        assert_eq!((found[0].index, found[0].kind), (15, GapKind::NoHome));
        assert_eq!(found[0].value, changed[8 + 15 * 16..][..16]);
    }
}
