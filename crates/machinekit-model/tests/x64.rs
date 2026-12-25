//! ROADMAP M1: the register file.

use machinekit_core::Limits;
use machinekit_model::codec::{MachineState, VpState};
use machinekit_model::regs::{
    Gpr, Registers, Segment, SegmentAttributes, TableRegister, cr4, efer,
};

#[test]
fn regs() {
    let mut r = Registers::default();
    for (n, register) in Gpr::ALL.into_iter().enumerate() {
        r.set_gpr(register, 100 + n as u64);
    }
    for (n, register) in Gpr::ALL.into_iter().enumerate() {
        assert_eq!(r.gpr(register), 100 + n as u64);
        assert_eq!(r.gpr[n], 100 + n as u64);
    }
    assert_eq!(r.gpr(Gpr::Rsp), 104);

    // 64-bit code segment: type 11, S, P, L, G.
    let code = SegmentAttributes::from_vmx(0xA09B);
    assert_eq!((code.kind, code.dpl), (11, 0));
    assert!(code.code_or_data && code.present && code.long && code.granularity);
    assert!(!code.db && !code.avl && !code.unusable);
    assert_eq!(code.to_vmx(), 0xA09B);
    // The VMCB form moves bits 15:12 down to 11:8.
    assert_eq!(code.to_vmcb(), 0xA9B);
    assert_eq!(SegmentAttributes::from_vmcb(0xA9B), code);
    for word in 0..0x1000u16 {
        assert_eq!(SegmentAttributes::from_vmcb(word).to_vmcb(), word);
    }
    assert_eq!(SegmentAttributes::from_vmx(0x1_00F3).to_vmx(), 0x1_00F3);

    assert_eq!(cr4::DEFINED, 0x1_1BFF_7FFF);
    r.efer = efer::LMA;
    assert!(r.long_mode() && !r.in_64_bit_code());
    r.cs.attributes = code;
    assert!(r.in_64_bit_code());
}

/// The struct literals name every field, so adding or removing one stops this test compiling. Every value is
/// distinct, so a field the codec drops or crosses with another changes the result.
#[test]
fn every_field_is_carried() {
    let segment = |n: u16| Segment {
        selector: n,
        base: u64::from(n) << 32,
        limit: u32::from(n) << 4,
        attributes: SegmentAttributes::from_vmx(0x80 | u32::from(n & 0xF)),
    };
    let table = |n: u16| TableRegister {
        base: u64::from(n) << 40,
        limit: n,
    };
    let registers = Registers {
        gpr: std::array::from_fn(|n| 0x100 + n as u64),
        rip: 1,
        rflags: 2,
        es: segment(1),
        cs: segment(2),
        ss: segment(3),
        ds: segment(4),
        fs: segment(5),
        gs: segment(6),
        ldtr: segment(7),
        tr: segment(8),
        gdtr: table(9),
        idtr: table(10),
        cr0: 3,
        cr2: 4,
        cr3: 5,
        cr4: 6,
        cr8: 7,
        dr: [8, 9, 10, 11],
        dr6: 12,
        dr7: 13,
        efer: 14,
    };
    let state = MachineState {
        vps: vec![VpState {
            registers: Some(registers.clone()),
            ..VpState::default()
        }],
        ..MachineState::default()
    };
    let limits = Limits::default();
    let bytes = state.to_bytes(&limits).unwrap();
    let back = MachineState::from_bytes(&bytes, &limits).unwrap();
    assert_eq!(back.vps[0].registers.as_ref(), Some(&registers));
}
