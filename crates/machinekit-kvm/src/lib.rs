//! KVM x86-64 state structures, decoded from bytes the caller supplies and mapped to the neutral model.
//!
//! This crate makes no `ioctl` and opens nothing: a buffer a `KVM_GET_*` call filled goes in, values come out. The
//! layouts are those of the x86-64 ABI (little-endian).
//!
//! Sources, read through `primarysource` and cited as "as implemented by" Linux v6.6 (commit `ffc253263a13`); no
//! source text is copied:
//!
//! - Structure layouts: `linuxdoc:arch/x86/include/uapi/asm/kvm.h` §1.
//! - `struct kvm_irqchip`: `linuxdoc:virt/kvm/api` §24 (`KVM_GET_IRQCHIP`).
//! - Local APIC bytes: `linuxdoc:virt/kvm/api` §49, §50. `interrupt_bitmap`: §11. MSR list: §16. XSAVE: §40.
//!   XCRs: §42. Multiprocessing state: §36. PIT: §64. vCPU events: §29.
//!
//! Every decoder keeps every byte's meaning in a public field, padding included. The mapping in [`map`] reports each
//! thing it could not carry over, or carried over on a reading no source confirms, as a [`Gap`].

mod chip;
mod cpu;
pub mod map;
mod wire;

pub use chip::{
    IOAPIC_PINS, IoapicState, Irqchip, IrqchipBody, PicState, PitChannelState, PitState,
};
pub use cpu::{
    Cpuid, CpuidEntry, DebugRegs, Dtable, Events, Fpu, LAPIC_LEN, Lapic, MpState, MsrEntry, Msrs,
    Regs, Segment, Sregs, Sregs2, XSAVE_MIN_LEN, Xcr, Xcrs, Xsave,
};
pub use map::{Gap, GapKind};
