//! Model-specific registers: a table of the ones the model knows, and a set that keeps every one it is given.
//!
//! Sources, read through `primarysource` (`sdm` is Intel SDM 325462, `apm-2` is AMD APM volume 2, publication 24593):
//!
//! - Addresses and names: `apm-2` Appendix A (§vol2.tbl-A-1); `sdm` `§vol4.msr.IA32_APIC_BASE`, `§vol4.msr.IA32_EFER`,
//!   `§vol4.msr.IA32_PAT`, `§vol4.msr.IA32_TSC_ADJUST`, `§vol4.msr.IA32_TSC_DEADLINE` (those three as search snippets); `IA32_MISC_ENABLE` at `1A0H` is from
//!   `sdm` §vol3.22.10.1.2 (search snippet).
//! - `IA32_SYSENTER_CS` is 32 bits wide in the VMCS (`sdm` §vol3.27.4.1; the AMD VMCB holds it in a qword, `apm-2`
//!   Table B-2); the others are read and written as 64 bits (`apm-2` §vol2.6.2.5).
//!
//! Hyper-V synthetic MSRs, from the Hyper-V Top Level Functional Specification (`tlfs` pages in `primarysource`'s
//! `msdocs`; `tlfs-6.0b` is Microsoft's 6.0b PDF, read from a local copy, §19 appendix C):
//!
//! - `0x40000000`, `0x40000001`: `msdocs:tlfs-hypercall-interface`; `0x40000002`: `msdocs:tlfs-vp-properties`.
//! - `0x40000020`, `0x40000021`, `0x400000B0` to `0x400000B7`: `msdocs:tlfs-timers`.
//! - `0x40000022`, `0x40000023`: `tlfs-6.0b` appendix C only.
//! - `0x40000080` to `0x4000009F`: `msdocs:tlfs-inter-partition-communication` §synic-registers.
//!
//! - `0x40000003`, `0x40000010`, `0x40000040`, `0x40000070` to `0x40000073`, `0x400000F0`, `0x40000100` to
//!   `0x40000108`, `0x40000114`, `0x40000115`, `0x40001002`, `0x40001080` to `0x40001084` and `0x40001090` to
//!   `0x4000109F`: `tlfs-6.0b` §19 appendix C (`0x40000070` to `0x40000072` also
//!   `msdocs:tlfs-virtual-interrupts`, `0x40000114` and `0x40000115` also `msdocs:tlfs-timers`).
//!
//! The table holds what these sources list; a later specification may define more. Above [`SYNTHETIC_LAST`] only a
//! listed index is classed as Hyper-V.
//!
//! `saved` is this project's choice, not a claim of any specification: it marks state a destination has to be given.
//! [`not_saved`] names the reason for every entry that is not. The access modes behind the reasons are the sources':
//! `apm-2` §vol2.3.2.9 (`PRED_CMD` write-only) and §vol2.7.7.3 (`MTRRcap` read-only), `tlfs-6.0b` appendix C, and
//! `tlfs-6.0b` §4.3, §10.2 and §16.6. Appendix C marks `0x40000021` read-only, but §12.7 and `msdocs:tlfs-timers` mark
//! its fields read/write and have the guest set its enable bit, so it is saved.

/// The first Hyper-V synthetic MSR.
pub const SYNTHETIC_FIRST: u32 = 0x4000_0000;
/// The end of the range in which an unlisted index is still classed as Hyper-V.
pub const SYNTHETIC_LAST: u32 = 0x4000_00FF;

/// Address of `TSC`.
pub const TSC: u32 = 0x10;
/// Address of `APIC_BASE`.
pub const APIC_BASE: u32 = 0x1B;
/// Address of `SYSENTER_CS`.
pub const SYSENTER_CS: u32 = 0x174;
/// Address of `SYSENTER_ESP`.
pub const SYSENTER_ESP: u32 = 0x175;
/// Address of `SYSENTER_EIP`.
pub const SYSENTER_EIP: u32 = 0x176;
/// Address of `PAT`.
pub const PAT: u32 = 0x277;
/// Address of `EFER`.
pub const EFER: u32 = 0xC000_0080;
/// Address of `STAR`.
pub const STAR: u32 = 0xC000_0081;
/// Address of `LSTAR`.
pub const LSTAR: u32 = 0xC000_0082;
/// Address of `CSTAR`.
pub const CSTAR: u32 = 0xC000_0083;
/// Address of `SF_MASK`.
pub const SF_MASK: u32 = 0xC000_0084;
/// Address of `FS_BASE`.
pub const FS_BASE: u32 = 0xC000_0100;
/// Address of `GS_BASE`.
pub const GS_BASE: u32 = 0xC000_0101;
/// Address of `KERNEL_GS_BASE`.
pub const KERNEL_GS_BASE: u32 = 0xC000_0102;
/// Address of `TSC_AUX`.
pub const TSC_AUX: u32 = 0xC000_0103;

/// Address of `HV_X64_MSR_GUEST_OS_ID`.
pub const HV_GUEST_OS_ID: u32 = 0x4000_0000;
/// Address of `HV_X64_MSR_HYPERCALL`.
pub const HV_HYPERCALL: u32 = 0x4000_0001;
/// Address of `HV_X64_MSR_VP_INDEX`.
pub const HV_VP_INDEX: u32 = 0x4000_0002;
/// Address of `HV_X64_MSR_TIME_REF_COUNT`.
pub const HV_TIME_REF_COUNT: u32 = 0x4000_0020;
/// Address of `HV_X64_MSR_REFERENCE_TSC`.
pub const HV_REFERENCE_TSC: u32 = 0x4000_0021;
/// Address of `HV_X64_MSR_TSC_FREQUENCY`.
pub const HV_TSC_FREQUENCY: u32 = 0x4000_0022;
/// Address of `HV_X64_MSR_APIC_FREQUENCY`.
pub const HV_APIC_FREQUENCY: u32 = 0x4000_0023;
/// Address of `HV_X64_MSR_SCONTROL`.
pub const HV_SCONTROL: u32 = 0x4000_0080;
/// Address of `HV_X64_MSR_SVERSION`.
pub const HV_SVERSION: u32 = 0x4000_0081;
/// Address of `HV_X64_MSR_SIEFP`.
pub const HV_SIEFP: u32 = 0x4000_0082;
/// Address of `HV_X64_MSR_SIMP`.
pub const HV_SIMP: u32 = 0x4000_0083;
/// Address of `HV_X64_MSR_EOM`.
pub const HV_EOM: u32 = 0x4000_0084;
/// Address of `HV_X64_MSR_SINT0`; `SINT1` to `SINT15` follow.
pub const HV_SINT0: u32 = 0x4000_0090;
/// Address of `HV_X64_MSR_STIMER0_CONFIG`; each timer is a config and count pair.
pub const HV_STIMER0_CONFIG: u32 = 0x4000_00B0;

/// Which family of MSR an index belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsrClass {
    /// Defined by the Intel or AMD architecture manuals.
    Architectural,
    /// A Hyper-V synthetic MSR, by the table or the index range.
    HyperV,
    /// Outside the range and not in the table.
    Unknown,
}

/// Whether a table entry was read in a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// Read in a cited source.
    Read,
    /// Not read in any source.
    Unconfirmed,
}

/// One table entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsrInfo {
    /// The MSR address.
    pub index: u32,
    /// The manual's name.
    pub name: &'static str,
    /// Width in bits.
    pub width: u8,
    /// The family.
    pub class: MsrClass,
    /// Whether a destination has to be given the value.
    pub saved: bool,
    /// Whether the entry was read in a source.
    pub evidence: Evidence,
}

/// Why a table entry is not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSaved {
    /// The source gives no write access.
    ReadOnly,
    /// The source gives no read access.
    WriteOnly,
    /// Readable and writable, but a write asks the hypervisor to act.
    WriteTrigger,
    /// Readable and writable, but a view of a local APIC register, which is carried with the APIC.
    ApicRegisterView,
    /// Listed as readable and writable, but it reports what the platform is doing.
    PlatformStatus,
}

/// Why the table does not save an index: `None` for a saved entry and for an index the table does not list.
#[must_use]
pub const fn not_saved(index: u32) -> Option<NotSaved> {
    match index {
        // MTRRcap; VP index, VP runtime, reference counter, TSC and APIC frequency, guest idle; the nested VP index;
        // the two SynIC versions.
        0xFE | HV_VP_INDEX | 0x4000_0010 | HV_TIME_REF_COUNT | HV_TSC_FREQUENCY
        | HV_APIC_FREQUENCY | 0x4000_00F0 | 0x4000_1002 | HV_SVERSION | 0x4000_1081 => {
            Some(NotSaved::ReadOnly)
        }
        // PRED_CMD; EOI, EOM and the nested EOM.
        0x49 | 0x4000_0070 | HV_EOM | 0x4000_1084 => Some(NotSaved::WriteOnly),
        // Reset and crash control.
        0x4000_0003 | 0x4000_0105 => Some(NotSaved::WriteTrigger),
        // ICR and TPR.
        0x4000_0071 | 0x4000_0072 => Some(NotSaved::ApicRegisterView),
        // TSC emulation status.
        0x4000_0108 => Some(NotSaved::PlatformStatus),
        _ => None,
    }
}

const fn arch(index: u32, name: &'static str) -> MsrInfo {
    MsrInfo {
        index,
        name,
        width: 64,
        class: MsrClass::Architectural,
        saved: not_saved(index).is_none(),
        evidence: Evidence::Read,
    }
}

const fn hv(index: u32, name: &'static str) -> MsrInfo {
    MsrInfo {
        index,
        name,
        width: 64,
        class: MsrClass::HyperV,
        saved: not_saved(index).is_none(),
        evidence: Evidence::Read,
    }
}

/// The known MSRs, in ascending index order.
pub const TABLE: &[MsrInfo] = &[
    arch(TSC, "TSC"),
    arch(APIC_BASE, "IA32_APIC_BASE"),
    arch(0x3B, "IA32_TSC_ADJUST"),
    arch(0x48, "SPEC_CTRL"),
    arch(0x49, "PRED_CMD"),
    arch(0xFE, "MTRRcap"),
    MsrInfo {
        width: 32,
        ..arch(SYSENTER_CS, "SYSENTER_CS")
    },
    arch(SYSENTER_ESP, "SYSENTER_ESP"),
    arch(SYSENTER_EIP, "SYSENTER_EIP"),
    arch(0x1A0, "IA32_MISC_ENABLE"),
    arch(0x1D9, "DebugCtl"),
    arch(0x200, "MTRRphysBase0"),
    arch(0x201, "MTRRphysMask0"),
    arch(0x202, "MTRRphysBase1"),
    arch(0x203, "MTRRphysMask1"),
    arch(0x204, "MTRRphysBase2"),
    arch(0x205, "MTRRphysMask2"),
    arch(0x206, "MTRRphysBase3"),
    arch(0x207, "MTRRphysMask3"),
    arch(0x208, "MTRRphysBase4"),
    arch(0x209, "MTRRphysMask4"),
    arch(0x20A, "MTRRphysBase5"),
    arch(0x20B, "MTRRphysMask5"),
    arch(0x20C, "MTRRphysBase6"),
    arch(0x20D, "MTRRphysMask6"),
    arch(0x20E, "MTRRphysBase7"),
    arch(0x20F, "MTRRphysMask7"),
    arch(0x250, "MTRRfix64K_00000"),
    arch(0x258, "MTRRfix16K_80000"),
    arch(0x259, "MTRRfix16K_A0000"),
    arch(0x268, "MTRRfix4K_C0000"),
    arch(0x269, "MTRRfix4K_C8000"),
    arch(0x26A, "MTRRfix4K_D0000"),
    arch(0x26B, "MTRRfix4K_D8000"),
    arch(0x26C, "MTRRfix4K_E0000"),
    arch(0x26D, "MTRRfix4K_E8000"),
    arch(0x26E, "MTRRfix4K_F0000"),
    arch(0x26F, "MTRRfix4K_F8000"),
    arch(PAT, "PAT"),
    arch(0x2FF, "MTRRdefType"),
    arch(0x6A0, "U_CET"),
    arch(0x6A2, "S_CET"),
    arch(0x6A4, "PL0_SSP"),
    arch(0x6A5, "PL1_SSP"),
    arch(0x6A6, "PL2_SSP"),
    arch(0x6A7, "PL3_SSP"),
    arch(0x6A8, "ISST_ADDR"),
    arch(0x6E0, "IA32_TSC_DEADLINE"),
    arch(0xDA0, "XSS"),
    hv(HV_GUEST_OS_ID, "HV_X64_MSR_GUEST_OS_ID"),
    hv(HV_HYPERCALL, "HV_X64_MSR_HYPERCALL"),
    hv(HV_VP_INDEX, "HV_X64_MSR_VP_INDEX"),
    hv(0x4000_0003, "HV_X64_MSR_RESET"),
    hv(0x4000_0010, "HV_X64_MSR_VP_RUNTIME"),
    hv(HV_TIME_REF_COUNT, "HV_X64_MSR_TIME_REF_COUNT"),
    hv(HV_REFERENCE_TSC, "HV_X64_MSR_REFERENCE_TSC"),
    hv(HV_TSC_FREQUENCY, "HV_X64_MSR_TSC_FREQUENCY"),
    hv(HV_APIC_FREQUENCY, "HV_X64_MSR_APIC_FREQUENCY"),
    hv(0x4000_0040, "HV_X64_MSR_NPIEP_CONFIG"),
    hv(0x4000_0070, "HV_X64_MSR_EOI"),
    hv(0x4000_0071, "HV_X64_MSR_ICR"),
    hv(0x4000_0072, "HV_X64_MSR_TPR"),
    hv(0x4000_0073, "HV_X64_MSR_VP_ASSIST_PAGE"),
    hv(HV_SCONTROL, "HV_X64_MSR_SCONTROL"),
    hv(HV_SVERSION, "HV_X64_MSR_SVERSION"),
    hv(HV_SIEFP, "HV_X64_MSR_SIEFP"),
    hv(HV_SIMP, "HV_X64_MSR_SIMP"),
    hv(HV_EOM, "HV_X64_MSR_EOM"),
    hv(0x4000_0090, "HV_X64_MSR_SINT0"),
    hv(0x4000_0091, "HV_X64_MSR_SINT1"),
    hv(0x4000_0092, "HV_X64_MSR_SINT2"),
    hv(0x4000_0093, "HV_X64_MSR_SINT3"),
    hv(0x4000_0094, "HV_X64_MSR_SINT4"),
    hv(0x4000_0095, "HV_X64_MSR_SINT5"),
    hv(0x4000_0096, "HV_X64_MSR_SINT6"),
    hv(0x4000_0097, "HV_X64_MSR_SINT7"),
    hv(0x4000_0098, "HV_X64_MSR_SINT8"),
    hv(0x4000_0099, "HV_X64_MSR_SINT9"),
    hv(0x4000_009A, "HV_X64_MSR_SINT10"),
    hv(0x4000_009B, "HV_X64_MSR_SINT11"),
    hv(0x4000_009C, "HV_X64_MSR_SINT12"),
    hv(0x4000_009D, "HV_X64_MSR_SINT13"),
    hv(0x4000_009E, "HV_X64_MSR_SINT14"),
    hv(0x4000_009F, "HV_X64_MSR_SINT15"),
    hv(0x4000_00B0, "HV_X64_MSR_STIMER0_CONFIG"),
    hv(0x4000_00B1, "HV_X64_MSR_STIMER0_COUNT"),
    hv(0x4000_00B2, "HV_X64_MSR_STIMER1_CONFIG"),
    hv(0x4000_00B3, "HV_X64_MSR_STIMER1_COUNT"),
    hv(0x4000_00B4, "HV_X64_MSR_STIMER2_CONFIG"),
    hv(0x4000_00B5, "HV_X64_MSR_STIMER2_COUNT"),
    hv(0x4000_00B6, "HV_X64_MSR_STIMER3_CONFIG"),
    hv(0x4000_00B7, "HV_X64_MSR_STIMER3_COUNT"),
    hv(0x4000_00F0, "HV_X64_MSR_GUEST_IDLE"),
    hv(0x4000_0100, "HV_X64_MSR_CRASH_P0"),
    hv(0x4000_0101, "HV_X64_MSR_CRASH_P1"),
    hv(0x4000_0102, "HV_X64_MSR_CRASH_P2"),
    hv(0x4000_0103, "HV_X64_MSR_CRASH_P3"),
    hv(0x4000_0104, "HV_X64_MSR_CRASH_P4"),
    hv(0x4000_0105, "HV_X64_MSR_CRASH_CTL"),
    hv(0x4000_0106, "HV_X64_MSR_REENLIGHTENMENT_CONTROL"),
    hv(0x4000_0107, "HV_X64_MSR_TSC_EMULATION_CONTROL"),
    hv(0x4000_0108, "HV_X64_MSR_TSC_EMULATION_STATUS"),
    hv(0x4000_0114, "HV_X64_MSR_STIME_UNHALTED_TIMER_CONFIG"),
    hv(0x4000_0115, "HV_X64_MSR_STIME_UNHALTED_TIMER_COUNT"),
    hv(0x4000_1002, "HV_X64_MSR_NESTED_VP_INDEX"),
    hv(0x4000_1080, "HV_X64_MSR_NESTED_SCONTROL"),
    hv(0x4000_1081, "HV_X64_MSR_NESTED_SVERSION"),
    hv(0x4000_1082, "HV_X64_MSR_NESTED_SIEFP"),
    hv(0x4000_1083, "HV_X64_MSR_NESTED_SIMP"),
    hv(0x4000_1084, "HV_X64_MSR_NESTED_EOM"),
    hv(0x4000_1090, "HV_X64_MSR_NESTED_SINT0"),
    hv(0x4000_1091, "HV_X64_MSR_NESTED_SINT1"),
    hv(0x4000_1092, "HV_X64_MSR_NESTED_SINT2"),
    hv(0x4000_1093, "HV_X64_MSR_NESTED_SINT3"),
    hv(0x4000_1094, "HV_X64_MSR_NESTED_SINT4"),
    hv(0x4000_1095, "HV_X64_MSR_NESTED_SINT5"),
    hv(0x4000_1096, "HV_X64_MSR_NESTED_SINT6"),
    hv(0x4000_1097, "HV_X64_MSR_NESTED_SINT7"),
    hv(0x4000_1098, "HV_X64_MSR_NESTED_SINT8"),
    hv(0x4000_1099, "HV_X64_MSR_NESTED_SINT9"),
    hv(0x4000_109A, "HV_X64_MSR_NESTED_SINT10"),
    hv(0x4000_109B, "HV_X64_MSR_NESTED_SINT11"),
    hv(0x4000_109C, "HV_X64_MSR_NESTED_SINT12"),
    hv(0x4000_109D, "HV_X64_MSR_NESTED_SINT13"),
    hv(0x4000_109E, "HV_X64_MSR_NESTED_SINT14"),
    hv(0x4000_109F, "HV_X64_MSR_NESTED_SINT15"),
    arch(EFER, "EFER"),
    arch(STAR, "STAR"),
    arch(LSTAR, "LSTAR"),
    arch(CSTAR, "CSTAR"),
    arch(SF_MASK, "SF_MASK"),
    arch(FS_BASE, "FS.Base"),
    arch(GS_BASE, "GS.Base"),
    arch(KERNEL_GS_BASE, "KernelGSbase"),
    arch(TSC_AUX, "TSC_AUX"),
];

/// The table entry for an index.
#[must_use]
pub fn info(index: u32) -> Option<&'static MsrInfo> {
    TABLE
        .binary_search_by_key(&index, |entry| entry.index)
        .ok()
        .map(|at| &TABLE[at])
}

/// The class of any index, known or not. The table decides first; an unlisted index in the synthetic range is `HyperV`.
#[must_use]
pub fn class(index: u32) -> MsrClass {
    match info(index) {
        Some(entry) => entry.class,
        None if (SYNTHETIC_FIRST..=SYNTHETIC_LAST).contains(&index) => MsrClass::HyperV,
        None => MsrClass::Unknown,
    }
}

/// One captured MSR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsrValue {
    /// The MSR address.
    pub index: u32,
    /// Its contents.
    pub value: u64,
}

/// The MSRs of one virtual processor, in the order given. Unknown indices and repeats are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MsrSet {
    entries: Vec<MsrValue>,
}

impl MsrSet {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Append an entry as read, even if its index is already present.
    pub fn push(&mut self, index: u32, value: u64) {
        self.entries.push(MsrValue { index, value });
    }

    /// Replace the first entry with this index, or append one.
    pub fn set(&mut self, index: u32, value: u64) {
        match self.entries.iter_mut().find(|e| e.index == index) {
            Some(entry) => entry.value = value,
            None => self.push(index, value),
        }
    }

    /// The first value recorded for an index.
    #[must_use]
    pub fn get(&self, index: u32) -> Option<u64> {
        self.entries
            .iter()
            .find(|e| e.index == index)
            .map(|e| e.value)
    }

    /// Every entry, in order.
    #[must_use]
    pub fn entries(&self) -> &[MsrValue] {
        &self.entries
    }
}

/// The fields of `IA32_APIC_BASE` (`sdm` `§vol4.msr.IA32_APIC_BASE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApicBase(pub u64);

impl ApicBase {
    /// The bootstrap processor flag.
    #[must_use]
    pub fn bootstrap(self) -> bool {
        self.0 & (1 << 8) != 0
    }

    /// x2APIC mode is enabled.
    #[must_use]
    pub fn x2apic(self) -> bool {
        self.0 & (1 << 10) != 0
    }

    /// The APIC global enable.
    #[must_use]
    pub fn enabled(self) -> bool {
        self.0 & (1 << 11) != 0
    }

    /// The physical base address of the register page.
    #[must_use]
    pub fn base(self) -> u64 {
        self.0 & !0xFFF
    }
}
