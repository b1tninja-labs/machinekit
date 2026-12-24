//! ROADMAP M1: the register file.

use machinekit_model::regs::{Gpr, Registers, SegmentAttributes, cr4, efer};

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
