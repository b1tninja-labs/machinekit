//! Per-vCPU structures.

use machinekit_core::{Budget, Cursor, Error, Limits, Result};
use machinekit_model::xsave::{CpuidRegs, XsaveArea, XsaveCpuid};

use crate::wire::{end, open, u64s, within_count};

/// Length of the register bytes of `kvm_lapic_state`.
pub const LAPIC_LEN: usize = 0x400;
/// Smallest XSAVE buffer (`kvm_xsave`; `KVM_GET_XSAVE2` can return more).
pub const XSAVE_MIN_LEN: usize = 4096;

/// `struct kvm_regs` (`KVM_GET_REGS`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Regs {
    /// In the structure's order: `rax rbx rcx rdx rsi rdi rsp rbp r8..r15`.
    pub gpr: [u64; 16],
    /// Instruction pointer.
    pub rip: u64,
    /// Flags.
    pub rflags: u64,
}

impl Regs {
    /// Decodes exactly one structure (144 bytes).
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`], [`Error::Invalid`] if longer, or [`Error::Limit`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let out = Self {
            gpr: u64s(&mut c, "kvm_regs gpr")?,
            rip: c.u64("kvm_regs rip")?,
            rflags: c.u64("kvm_regs rflags")?,
        };
        end(&c, "kvm_regs")?;
        Ok(out)
    }
}

/// `struct kvm_segment`, the flag bytes as stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Segment {
    /// Hidden base.
    pub base: u64,
    /// Hidden limit.
    pub limit: u32,
    /// Visible selector.
    pub selector: u16,
    /// Descriptor type.
    pub kind: u8,
    /// Present.
    pub present: u8,
    /// Privilege level.
    pub dpl: u8,
    /// Default operation size.
    pub db: u8,
    /// Code or data.
    pub s: u8,
    /// 64-bit code.
    pub l: u8,
    /// Granularity.
    pub g: u8,
    /// Available to software.
    pub avl: u8,
    /// Unusable.
    pub unusable: u8,
    /// Padding byte.
    pub padding: u8,
}

impl Segment {
    fn read(c: &mut Cursor<'_>) -> Result<Self> {
        Ok(Self {
            base: c.u64("kvm_segment base")?,
            limit: c.u32("kvm_segment limit")?,
            selector: c.u16("kvm_segment selector")?,
            kind: c.u8("kvm_segment type")?,
            present: c.u8("kvm_segment present")?,
            dpl: c.u8("kvm_segment dpl")?,
            db: c.u8("kvm_segment db")?,
            s: c.u8("kvm_segment s")?,
            l: c.u8("kvm_segment l")?,
            g: c.u8("kvm_segment g")?,
            avl: c.u8("kvm_segment avl")?,
            unusable: c.u8("kvm_segment unusable")?,
            padding: c.u8("kvm_segment padding")?,
        })
    }
}

/// `struct kvm_dtable`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Dtable {
    /// Base address.
    pub base: u64,
    /// Limit.
    pub limit: u16,
    /// Padding words.
    pub padding: [u16; 3],
}

impl Dtable {
    fn read(c: &mut Cursor<'_>) -> Result<Self> {
        Ok(Self {
            base: c.u64("kvm_dtable base")?,
            limit: c.u16("kvm_dtable limit")?,
            padding: [
                c.u16("kvm_dtable padding")?,
                c.u16("kvm_dtable padding")?,
                c.u16("kvm_dtable padding")?,
            ],
        })
    }
}

/// `struct kvm_sregs` (`KVM_GET_SREGS`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sregs {
    /// `CS`.
    pub cs: Segment,
    /// `DS`.
    pub ds: Segment,
    /// `ES`.
    pub es: Segment,
    /// `FS`.
    pub fs: Segment,
    /// `GS`.
    pub gs: Segment,
    /// `SS`.
    pub ss: Segment,
    /// `TR`.
    pub tr: Segment,
    /// `LDTR`.
    pub ldt: Segment,
    /// `GDTR`.
    pub gdt: Dtable,
    /// `IDTR`.
    pub idt: Dtable,
    /// `CR0`.
    pub cr0: u64,
    /// `CR2`.
    pub cr2: u64,
    /// `CR3`.
    pub cr3: u64,
    /// `CR4`.
    pub cr4: u64,
    /// `CR8`.
    pub cr8: u64,
    /// `EFER`.
    pub efer: u64,
    /// `IA32_APIC_BASE`.
    pub apic_base: u64,
    /// Pending external interrupt, one bit per vector.
    pub interrupt_bitmap: [u64; 4],
}

impl Sregs {
    fn read_common(c: &mut Cursor<'_>) -> Result<Self> {
        let mut s = Self::default();
        for seg in [
            &mut s.cs, &mut s.ds, &mut s.es, &mut s.fs, &mut s.gs, &mut s.ss, &mut s.tr, &mut s.ldt,
        ] {
            *seg = Segment::read(c)?;
        }
        s.gdt = Dtable::read(c)?;
        s.idt = Dtable::read(c)?;
        s.cr0 = c.u64("cr0")?;
        s.cr2 = c.u64("cr2")?;
        s.cr3 = c.u64("cr3")?;
        s.cr4 = c.u64("cr4")?;
        s.cr8 = c.u64("cr8")?;
        s.efer = c.u64("efer")?;
        s.apic_base = c.u64("apic_base")?;
        Ok(s)
    }

    /// Decodes exactly one structure (312 bytes).
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let mut out = Self::read_common(&mut c)?;
        out.interrupt_bitmap = u64s(&mut c, "interrupt_bitmap")?;
        end(&c, "kvm_sregs")?;
        Ok(out)
    }
}

/// `struct kvm_sregs2` (`KVM_GET_SREGS2`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sregs2 {
    /// The fields shared with `kvm_sregs`; `interrupt_bitmap` is not part of this structure and stays zero.
    pub common: Sregs,
    /// `KVM_SREGS2_FLAGS_*`.
    pub flags: u64,
    /// PAE page-directory-pointer entries, valid if `flags` bit 0.
    pub pdptrs: [u64; 4],
}

impl Sregs2 {
    /// Decodes exactly one structure (320 bytes).
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let out = Self {
            common: Sregs::read_common(&mut c)?,
            flags: c.u64("kvm_sregs2 flags")?,
            pdptrs: u64s(&mut c, "pdptrs")?,
        };
        end(&c, "kvm_sregs2")?;
        Ok(out)
    }
}

/// `struct kvm_debugregs` (`KVM_GET_DEBUGREGS`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DebugRegs {
    /// `DR0` to `DR3`.
    pub db: [u64; 4],
    /// `DR6`.
    pub dr6: u64,
    /// `DR7`.
    pub dr7: u64,
    /// Flags.
    pub flags: u64,
    /// Reserved words.
    pub reserved: [u64; 9],
}

impl DebugRegs {
    /// Decodes exactly one structure (128 bytes).
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let out = Self {
            db: u64s(&mut c, "debugregs db")?,
            dr6: c.u64("dr6")?,
            dr7: c.u64("dr7")?,
            flags: c.u64("debugregs flags")?,
            reserved: u64s(&mut c, "debugregs reserved")?,
        };
        end(&c, "kvm_debugregs")?;
        Ok(out)
    }
}

/// `struct kvm_fpu` (`KVM_GET_FPU`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fpu {
    /// The eight x87 slots.
    pub fpr: [[u8; 16]; 8],
    /// Control word.
    pub fcw: u16,
    /// Status word.
    pub fsw: u16,
    /// Abridged tag word.
    pub ftwx: u8,
    /// Padding.
    pub pad1: u8,
    /// Last opcode.
    pub last_opcode: u16,
    /// Last instruction pointer.
    pub last_ip: u64,
    /// Last data pointer.
    pub last_dp: u64,
    /// `XMM0` to `XMM15`.
    pub xmm: [[u8; 16]; 16],
    /// `MXCSR`.
    pub mxcsr: u32,
    /// Padding.
    pub pad2: u32,
}

impl Fpu {
    /// Decodes exactly one structure (416 bytes).
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let mut out = Self::default();
        for slot in &mut out.fpr {
            *slot = c.array("fpu fpr")?;
        }
        out.fcw = c.u16("fpu fcw")?;
        out.fsw = c.u16("fpu fsw")?;
        out.ftwx = c.u8("fpu ftwx")?;
        out.pad1 = c.u8("fpu pad1")?;
        out.last_opcode = c.u16("fpu last_opcode")?;
        out.last_ip = c.u64("fpu last_ip")?;
        out.last_dp = c.u64("fpu last_dp")?;
        for reg in &mut out.xmm {
            *reg = c.array("fpu xmm")?;
        }
        out.mxcsr = c.u32("fpu mxcsr")?;
        out.pad2 = c.u32("fpu pad2")?;
        end(&c, "kvm_fpu")?;
        Ok(out)
    }
}

/// `struct kvm_msr_entry`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MsrEntry {
    /// MSR address.
    pub index: u32,
    /// Reserved.
    pub reserved: u32,
    /// Value.
    pub data: u64,
}

/// `struct kvm_msrs` (`KVM_GET_MSRS`). The call returns how many entries it read; a buffer whose `nmsrs` still counts
/// entries it did not fill carries whatever the caller put there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Msrs {
    /// Header padding.
    pub pad: u32,
    /// `nmsrs` entries.
    pub entries: Vec<MsrEntry>,
}

impl Msrs {
    /// Decodes the header and exactly `nmsrs` entries.
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let count = c.u32("nmsrs")?;
        let pad = c.u32("kvm_msrs pad")?;
        within_count(u64::from(count), limits)?;
        let mut body = take_entries(&mut c, "msr entries", count, 16)?;
        let mut entries = Budget::new(limits).vec::<MsrEntry>(u64::from(count))?;
        for _ in 0..count {
            entries.push(MsrEntry {
                index: body.u32("msr index")?,
                reserved: body.u32("msr reserved")?,
                data: body.u64("msr data")?,
            });
        }
        end(&c, "kvm_msrs")?;
        Ok(Self { pad, entries })
    }
}

/// The `count * size` bytes of a counted array, so nothing is allocated for entries that are not there.
fn take_entries<'a>(
    c: &mut Cursor<'a>,
    field: &'static str,
    count: u32,
    size: u64,
) -> Result<Cursor<'a>> {
    let at = c.offset();
    let len = u64::from(count).saturating_mul(size);
    let bytes = c.take(field, usize::try_from(len).unwrap_or(usize::MAX))?;
    Ok(Cursor::new(bytes, at))
}

/// `struct kvm_cpuid_entry2`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuidEntry {
    /// Leaf.
    pub function: u32,
    /// Sub-leaf.
    pub index: u32,
    /// `KVM_CPUID_FLAG_*`.
    pub flags: u32,
    /// `EAX`.
    pub eax: u32,
    /// `EBX`.
    pub ebx: u32,
    /// `ECX`.
    pub ecx: u32,
    /// `EDX`.
    pub edx: u32,
    /// Padding.
    pub padding: [u32; 3],
}

/// `struct kvm_cpuid2` (`KVM_GET_CPUID2`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cpuid {
    /// Header padding.
    pub padding: u32,
    /// `nent` entries.
    pub entries: Vec<CpuidEntry>,
}

impl Cpuid {
    /// Decodes the header and exactly `nent` entries.
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let count = c.u32("nent")?;
        let padding = c.u32("kvm_cpuid2 padding")?;
        within_count(u64::from(count), limits)?;
        let mut body = take_entries(&mut c, "cpuid entries", count, 40)?;
        let mut entries = Budget::new(limits).vec::<CpuidEntry>(u64::from(count))?;
        for _ in 0..count {
            entries.push(CpuidEntry {
                function: body.u32("cpuid function")?,
                index: body.u32("cpuid index")?,
                flags: body.u32("cpuid flags")?,
                eax: body.u32("cpuid eax")?,
                ebx: body.u32("cpuid ebx")?,
                ecx: body.u32("cpuid ecx")?,
                edx: body.u32("cpuid edx")?,
                padding: [
                    body.u32("cpuid padding")?,
                    body.u32("cpuid padding")?,
                    body.u32("cpuid padding")?,
                ],
            });
        }
        end(&c, "kvm_cpuid2")?;
        Ok(Self { padding, entries })
    }

    /// The XSAVE component table of leaf `0xD`, as the model takes it.
    ///
    /// # Errors
    ///
    /// Whatever [`XsaveCpuid::from_subleaves`] refuses.
    pub fn xsave_cpuid(&self) -> Result<XsaveCpuid> {
        XsaveCpuid::from_subleaves(self.entries.iter().filter(|e| e.function == 0xD).map(|e| {
            (
                e.index,
                CpuidRegs {
                    eax: e.eax,
                    ebx: e.ebx,
                    ecx: e.ecx,
                    edx: e.edx,
                },
            )
        }))
    }
}

/// `struct kvm_lapic_state` (`KVM_GET_LAPIC`): the registers as the architecture lays them out. With
/// `KVM_X2APIC_API_USE_32BIT_IDS` and a vCPU in x2APIC mode, bytes 32 to 35 hold a 32-bit APIC ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lapic {
    /// The first 1 KiB of the register space.
    pub regs: Box<[u8; LAPIC_LEN]>,
}

impl Lapic {
    /// Takes exactly 1024 bytes.
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let regs = c.array("kvm_lapic_state")?;
        end(&c, "kvm_lapic_state")?;
        Ok(Self {
            regs: Box::new(regs),
        })
    }
}

/// `struct kvm_xsave` (`KVM_GET_XSAVE`, `KVM_GET_XSAVE2`): the area of the host processor. Component offsets follow
/// the host's CPUID leaf `0xD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Xsave {
    /// At least 4096 bytes, a whole number of 32-bit words.
    pub bytes: Vec<u8>,
}

impl Xsave {
    /// Takes the buffer.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`] under 4096 bytes, [`Error::Invalid`] if not a multiple of 4, or [`Error::Limit`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        c.take("kvm_xsave region", XSAVE_MIN_LEN)?;
        if bytes.len() % 4 != 0 {
            return Err(Error::Invalid {
                field: "kvm_xsave",
                offset: bytes.len() as u64,
                reason: "not a whole number of 32-bit words",
            });
        }
        let mut out = Budget::new(limits).vec::<u8>(bytes.len() as u64)?;
        out.extend_from_slice(bytes);
        Ok(Self { bytes: out })
    }

    /// Checks the area against its header and the host's component table.
    ///
    /// # Errors
    ///
    /// As [`XsaveArea::parse`].
    pub fn area(&self, cpuid: &XsaveCpuid, limits: &Limits) -> Result<XsaveArea> {
        XsaveArea::parse(&self.bytes, cpuid, limits)
    }
}

/// `struct kvm_xcr`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Xcr {
    /// Register number (0 is `XCR0`).
    pub xcr: u32,
    /// Reserved.
    pub reserved: u32,
    /// Value.
    pub value: u64,
}

/// `struct kvm_xcrs` (`KVM_GET_XCRS`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Xcrs {
    /// How many of `xcrs` are in use (at most 16).
    pub nr_xcrs: u32,
    /// Flags.
    pub flags: u32,
    /// All sixteen slots.
    pub xcrs: [Xcr; 16],
    /// Padding.
    pub padding: [u64; 16],
}

impl Xcrs {
    /// Decodes exactly one structure (392 bytes).
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`], or [`Error::Invalid`] if `nr_xcrs` is over 16.
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let mut out = Self {
            nr_xcrs: c.u32("nr_xcrs")?,
            flags: c.u32("xcrs flags")?,
            ..Self::default()
        };
        if out.nr_xcrs > 16 {
            return Err(Error::Invalid {
                field: "nr_xcrs",
                offset: 0,
                reason: "more than 16",
            });
        }
        for x in &mut out.xcrs {
            *x = Xcr {
                xcr: c.u32("xcr")?,
                reserved: c.u32("xcr reserved")?,
                value: c.u64("xcr value")?,
            };
        }
        out.padding = u64s(&mut c, "xcrs padding")?;
        end(&c, "kvm_xcrs")?;
        Ok(out)
    }
}

/// `struct kvm_vcpu_events` (`KVM_GET_VCPU_EVENTS`), x86. Field names are the structure's, prefixed by their group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Events {
    /// Exception: injected.
    pub exception_injected: u8,
    /// Exception: vector.
    pub exception_nr: u8,
    /// Exception: has an error code.
    pub exception_has_error_code: u8,
    /// Exception: pending.
    pub exception_pending: u8,
    /// Exception: error code.
    pub exception_error_code: u32,
    /// Interrupt: injected.
    pub interrupt_injected: u8,
    /// Interrupt: vector.
    pub interrupt_nr: u8,
    /// Interrupt: software.
    pub interrupt_soft: u8,
    /// Interrupt shadow bits.
    pub interrupt_shadow: u8,
    /// NMI: injected.
    pub nmi_injected: u8,
    /// NMI: pending.
    pub nmi_pending: u8,
    /// NMI: masked.
    pub nmi_masked: u8,
    /// NMI: padding.
    pub nmi_pad: u8,
    /// SIPI vector.
    pub sipi_vector: u32,
    /// `KVM_VCPUEVENT_VALID_*`.
    pub flags: u32,
    /// In system management mode.
    pub smi_smm: u8,
    /// SMI pending.
    pub smi_pending: u8,
    /// SMM entered inside an NMI.
    pub smi_smm_inside_nmi: u8,
    /// Latched INIT.
    pub smi_latched_init: u8,
    /// Triple fault pending.
    pub triple_fault_pending: u8,
    /// Reserved bytes.
    pub reserved: [u8; 26],
    /// The exception carries a payload.
    pub exception_has_payload: u8,
    /// The payload.
    pub exception_payload: u64,
}

impl Events {
    /// Decodes exactly one structure (64 bytes).
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let out = Self {
            exception_injected: c.u8("exception.injected")?,
            exception_nr: c.u8("exception.nr")?,
            exception_has_error_code: c.u8("exception.has_error_code")?,
            exception_pending: c.u8("exception.pending")?,
            exception_error_code: c.u32("exception.error_code")?,
            interrupt_injected: c.u8("interrupt.injected")?,
            interrupt_nr: c.u8("interrupt.nr")?,
            interrupt_soft: c.u8("interrupt.soft")?,
            interrupt_shadow: c.u8("interrupt.shadow")?,
            nmi_injected: c.u8("nmi.injected")?,
            nmi_pending: c.u8("nmi.pending")?,
            nmi_masked: c.u8("nmi.masked")?,
            nmi_pad: c.u8("nmi.pad")?,
            sipi_vector: c.u32("sipi_vector")?,
            flags: c.u32("events flags")?,
            smi_smm: c.u8("smi.smm")?,
            smi_pending: c.u8("smi.pending")?,
            smi_smm_inside_nmi: c.u8("smi.smm_inside_nmi")?,
            smi_latched_init: c.u8("smi.latched_init")?,
            triple_fault_pending: c.u8("triple_fault.pending")?,
            reserved: c.array("events reserved")?,
            exception_has_payload: c.u8("exception_has_payload")?,
            exception_payload: c.u64("exception_payload")?,
        };
        end(&c, "kvm_vcpu_events")?;
        Ok(out)
    }
}

/// `struct kvm_mp_state` (`KVM_GET_MP_STATE`). The numbers behind the `KVM_MP_STATE_*` names were not read, so the
/// value is kept as a number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MpState {
    /// The state.
    pub mp_state: u32,
}

impl MpState {
    /// Decodes exactly four bytes.
    ///
    /// # Errors
    ///
    /// As [`Regs::decode`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let out = Self {
            mp_state: c.u32("mp_state")?,
        };
        end(&c, "kvm_mp_state")?;
        Ok(out)
    }
}
