//! ROADMAP M1: every entry of the MSR table against a written-out list taken from the sources.
//!
//! The list was taken through `primarysource`, not from `src/msr.rs`:
//!
//! - Architectural index and name: AMD APM 24593 Appendix A, Table A-1 (`amd` `apm-2:42847-43375`; shadow stack
//!   MSRs also Table A-10). Table A-1 does not list `3BH`, `1A0H` or `6E0H`; those are from Intel SDM 325462
//!   vol. 4 (`§vol4.msr.IA32_TSC_ADJUST`, `§vol4.msr.IA32_MISC_ENABLE-2.11`, `§vol4.msr.IA32_TSC_DEADLINE`).
//!   `1BH` carries the SDM's name, `IA32_APIC_BASE` (`§vol4.msr.IA32_APIC_BASE`); the APM calls it `APIC_BASE`.
//! - Synthetic index, name and access: TLFS 6.0b §19 appendix C (`hvspec` `tlfs-6.0b§19`), with §16.6 for the
//!   names appendix C wraps and `msdocs:tlfs-timers` for the two time-unhalted timer names.
//! - Width: MSRs are 64-bit (APM `§vol2.6.2.5`). The one exception is `SYSENTER_CS`, 32 as the VMCS field of
//!   that name (SDM `§vol3.27.4.1`); the AMD VMCB holds it in a qword (APM Table B-2).
//!
//! - Access, the last column: APM `§vol2.3.2.9` (`PRED_CMD` write-only) and `§vol2.7.7.3` (`MTRRcap` read-only); TLFS
//!   appendix C for the synthetic ones. The other architectural entries are readable and writable: APM `§vol2.13.2.4`,
//!   `§vol2.3.2.9`, `§vol2.13.1.1.6`, `§vol2.7.7.2`, `§vol2.3.1.7`, `§vol2.6.1.1`, `§vol2.6.3.2`; SDM `§vol3.20.17.3`
//!   and the vol. 4 `R/W` marks. `CSTAR`'s read access rests on the general `RDMSR`/`WRMSR` statement (APM `§vol2.6.2.5`).
//!
//! No source defines the saved flag; it is this project's choice, and the library names the reason for each entry that
//! is not saved (`msr::not_saved`). The test derives the reason from the access mode and from what a source says a
//! write or the register does, and compares.
//!
//! Every entry is confirmed for index, name, width and class, so there is no unconfirmed list.
//! The list is the scope of the table: the sources define architectural MSRs that neither one holds.

use std::collections::BTreeMap;

use machinekit_model::msr::{self, MsrClass, NotSaved, TABLE};

/// The access a source gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    R,
    W,
    Rw,
}

use Access::{R, Rw, W};
use MsrClass::{Architectural as Arch, HyperV as Hv};

/// Index, name, width in bits, class, access.
type Row = (u32, &'static str, u8, MsrClass, Access);

/// Writes that a source describes as asking the hypervisor to act: reset (TLFS appendix C, a reboot operation) and crash
/// control (`§4.3`).
const WRITE_ACTS: &[u32] = &[0x4000_0003, 0x4000_0105];
/// Accelerated views of local APIC registers (TLFS `§10.2`). `EOI` is the third; it is write-only.
const APIC_VIEWS: &[u32] = &[0x4000_0071, 0x4000_0072];
/// Queried to learn what the hypervisor is doing: TSC emulation status (TLFS `§16.6`).
const STATUS: &[u32] = &[0x4000_0108];

/// The reason an entry is not saved, from the source facts alone.
fn reason(index: u32, access: Access) -> Option<NotSaved> {
    match access {
        R => Some(NotSaved::ReadOnly),
        W => Some(NotSaved::WriteOnly),
        Rw if WRITE_ACTS.contains(&index) => Some(NotSaved::WriteTrigger),
        Rw if APIC_VIEWS.contains(&index) => Some(NotSaved::ApicRegisterView),
        Rw if STATUS.contains(&index) => Some(NotSaved::PlatformStatus),
        Rw => None,
    }
}

#[rustfmt::skip]
const EXPECTED: &[Row] = &[
    (0x10, "TSC", 64, Arch, Rw),
    (0x1B, "IA32_APIC_BASE", 64, Arch, Rw),
    (0x3B, "IA32_TSC_ADJUST", 64, Arch, Rw),
    (0x48, "SPEC_CTRL", 64, Arch, Rw),
    (0x49, "PRED_CMD", 64, Arch, W),
    (0xFE, "MTRRcap", 64, Arch, R),
    (0x174, "SYSENTER_CS", 32, Arch, Rw),
    (0x175, "SYSENTER_ESP", 64, Arch, Rw),
    (0x176, "SYSENTER_EIP", 64, Arch, Rw),
    (0x1A0, "IA32_MISC_ENABLE", 64, Arch, Rw),
    (0x1D9, "DebugCtl", 64, Arch, Rw),
    (0x200, "MTRRphysBase0", 64, Arch, Rw),
    (0x201, "MTRRphysMask0", 64, Arch, Rw),
    (0x202, "MTRRphysBase1", 64, Arch, Rw),
    (0x203, "MTRRphysMask1", 64, Arch, Rw),
    (0x204, "MTRRphysBase2", 64, Arch, Rw),
    (0x205, "MTRRphysMask2", 64, Arch, Rw),
    (0x206, "MTRRphysBase3", 64, Arch, Rw),
    (0x207, "MTRRphysMask3", 64, Arch, Rw),
    (0x208, "MTRRphysBase4", 64, Arch, Rw),
    (0x209, "MTRRphysMask4", 64, Arch, Rw),
    (0x20A, "MTRRphysBase5", 64, Arch, Rw),
    (0x20B, "MTRRphysMask5", 64, Arch, Rw),
    (0x20C, "MTRRphysBase6", 64, Arch, Rw),
    (0x20D, "MTRRphysMask6", 64, Arch, Rw),
    (0x20E, "MTRRphysBase7", 64, Arch, Rw),
    (0x20F, "MTRRphysMask7", 64, Arch, Rw),
    (0x250, "MTRRfix64K_00000", 64, Arch, Rw),
    (0x258, "MTRRfix16K_80000", 64, Arch, Rw),
    (0x259, "MTRRfix16K_A0000", 64, Arch, Rw),
    (0x268, "MTRRfix4K_C0000", 64, Arch, Rw),
    (0x269, "MTRRfix4K_C8000", 64, Arch, Rw),
    (0x26A, "MTRRfix4K_D0000", 64, Arch, Rw),
    (0x26B, "MTRRfix4K_D8000", 64, Arch, Rw),
    (0x26C, "MTRRfix4K_E0000", 64, Arch, Rw),
    (0x26D, "MTRRfix4K_E8000", 64, Arch, Rw),
    (0x26E, "MTRRfix4K_F0000", 64, Arch, Rw),
    (0x26F, "MTRRfix4K_F8000", 64, Arch, Rw),
    (0x277, "PAT", 64, Arch, Rw),
    (0x2FF, "MTRRdefType", 64, Arch, Rw),
    (0x6A0, "U_CET", 64, Arch, Rw),
    (0x6A2, "S_CET", 64, Arch, Rw),
    (0x6A4, "PL0_SSP", 64, Arch, Rw),
    (0x6A5, "PL1_SSP", 64, Arch, Rw),
    (0x6A6, "PL2_SSP", 64, Arch, Rw),
    (0x6A7, "PL3_SSP", 64, Arch, Rw),
    (0x6A8, "ISST_ADDR", 64, Arch, Rw),
    (0x6E0, "IA32_TSC_DEADLINE", 64, Arch, Rw),
    (0xDA0, "XSS", 64, Arch, Rw),
    (0x4000_0000, "HV_X64_MSR_GUEST_OS_ID", 64, Hv, Rw),
    (0x4000_0001, "HV_X64_MSR_HYPERCALL", 64, Hv, Rw),
    (0x4000_0002, "HV_X64_MSR_VP_INDEX", 64, Hv, R),
    (0x4000_0003, "HV_X64_MSR_RESET", 64, Hv, Rw),
    (0x4000_0010, "HV_X64_MSR_VP_RUNTIME", 64, Hv, R),
    (0x4000_0020, "HV_X64_MSR_TIME_REF_COUNT", 64, Hv, R),
    // The sources disagree: TLFS 6.0b appendix C marks 0x40000021 R. Its §12.7 and `msdocs:tlfs-timers` mark the fields
    // read/write, give the value at creation as zero (disabled) and have the guest enable the page by setting bit 0.
    (0x4000_0021, "HV_X64_MSR_REFERENCE_TSC", 64, Hv, Rw),
    (0x4000_0022, "HV_X64_MSR_TSC_FREQUENCY", 64, Hv, R),
    (0x4000_0023, "HV_X64_MSR_APIC_FREQUENCY", 64, Hv, R),
    (0x4000_0040, "HV_X64_MSR_NPIEP_CONFIG", 64, Hv, Rw),
    (0x4000_0070, "HV_X64_MSR_EOI", 64, Hv, W),
    (0x4000_0071, "HV_X64_MSR_ICR", 64, Hv, Rw),
    (0x4000_0072, "HV_X64_MSR_TPR", 64, Hv, Rw),
    (0x4000_0073, "HV_X64_MSR_VP_ASSIST_PAGE", 64, Hv, Rw),
    (0x4000_0080, "HV_X64_MSR_SCONTROL", 64, Hv, Rw),
    (0x4000_0081, "HV_X64_MSR_SVERSION", 64, Hv, R),
    (0x4000_0082, "HV_X64_MSR_SIEFP", 64, Hv, Rw),
    (0x4000_0083, "HV_X64_MSR_SIMP", 64, Hv, Rw),
    (0x4000_0084, "HV_X64_MSR_EOM", 64, Hv, W),
    (0x4000_0090, "HV_X64_MSR_SINT0", 64, Hv, Rw),
    (0x4000_0091, "HV_X64_MSR_SINT1", 64, Hv, Rw),
    (0x4000_0092, "HV_X64_MSR_SINT2", 64, Hv, Rw),
    (0x4000_0093, "HV_X64_MSR_SINT3", 64, Hv, Rw),
    (0x4000_0094, "HV_X64_MSR_SINT4", 64, Hv, Rw),
    (0x4000_0095, "HV_X64_MSR_SINT5", 64, Hv, Rw),
    (0x4000_0096, "HV_X64_MSR_SINT6", 64, Hv, Rw),
    (0x4000_0097, "HV_X64_MSR_SINT7", 64, Hv, Rw),
    (0x4000_0098, "HV_X64_MSR_SINT8", 64, Hv, Rw),
    (0x4000_0099, "HV_X64_MSR_SINT9", 64, Hv, Rw),
    (0x4000_009A, "HV_X64_MSR_SINT10", 64, Hv, Rw),
    (0x4000_009B, "HV_X64_MSR_SINT11", 64, Hv, Rw),
    (0x4000_009C, "HV_X64_MSR_SINT12", 64, Hv, Rw),
    (0x4000_009D, "HV_X64_MSR_SINT13", 64, Hv, Rw),
    (0x4000_009E, "HV_X64_MSR_SINT14", 64, Hv, Rw),
    (0x4000_009F, "HV_X64_MSR_SINT15", 64, Hv, Rw),
    (0x4000_00B0, "HV_X64_MSR_STIMER0_CONFIG", 64, Hv, Rw),
    (0x4000_00B1, "HV_X64_MSR_STIMER0_COUNT", 64, Hv, Rw),
    (0x4000_00B2, "HV_X64_MSR_STIMER1_CONFIG", 64, Hv, Rw),
    (0x4000_00B3, "HV_X64_MSR_STIMER1_COUNT", 64, Hv, Rw),
    (0x4000_00B4, "HV_X64_MSR_STIMER2_CONFIG", 64, Hv, Rw),
    (0x4000_00B5, "HV_X64_MSR_STIMER2_COUNT", 64, Hv, Rw),
    (0x4000_00B6, "HV_X64_MSR_STIMER3_CONFIG", 64, Hv, Rw),
    (0x4000_00B7, "HV_X64_MSR_STIMER3_COUNT", 64, Hv, Rw),
    (0x4000_00F0, "HV_X64_MSR_GUEST_IDLE", 64, Hv, R),
    (0x4000_0100, "HV_X64_MSR_CRASH_P0", 64, Hv, Rw),
    (0x4000_0101, "HV_X64_MSR_CRASH_P1", 64, Hv, Rw),
    (0x4000_0102, "HV_X64_MSR_CRASH_P2", 64, Hv, Rw),
    (0x4000_0103, "HV_X64_MSR_CRASH_P3", 64, Hv, Rw),
    (0x4000_0104, "HV_X64_MSR_CRASH_P4", 64, Hv, Rw),
    (0x4000_0105, "HV_X64_MSR_CRASH_CTL", 64, Hv, Rw),
    (0x4000_0106, "HV_X64_MSR_REENLIGHTENMENT_CONTROL", 64, Hv, Rw),
    (0x4000_0107, "HV_X64_MSR_TSC_EMULATION_CONTROL", 64, Hv, Rw),
    (0x4000_0108, "HV_X64_MSR_TSC_EMULATION_STATUS", 64, Hv, Rw),
    (0x4000_0114, "HV_X64_MSR_STIME_UNHALTED_TIMER_CONFIG", 64, Hv, Rw),
    (0x4000_0115, "HV_X64_MSR_STIME_UNHALTED_TIMER_COUNT", 64, Hv, Rw),
    (0x4000_1002, "HV_X64_MSR_NESTED_VP_INDEX", 64, Hv, R),
    (0x4000_1080, "HV_X64_MSR_NESTED_SCONTROL", 64, Hv, Rw),
    (0x4000_1081, "HV_X64_MSR_NESTED_SVERSION", 64, Hv, R),
    (0x4000_1082, "HV_X64_MSR_NESTED_SIEFP", 64, Hv, Rw),
    (0x4000_1083, "HV_X64_MSR_NESTED_SIMP", 64, Hv, Rw),
    (0x4000_1084, "HV_X64_MSR_NESTED_EOM", 64, Hv, W),
    (0x4000_1090, "HV_X64_MSR_NESTED_SINT0", 64, Hv, Rw),
    (0x4000_1091, "HV_X64_MSR_NESTED_SINT1", 64, Hv, Rw),
    (0x4000_1092, "HV_X64_MSR_NESTED_SINT2", 64, Hv, Rw),
    (0x4000_1093, "HV_X64_MSR_NESTED_SINT3", 64, Hv, Rw),
    (0x4000_1094, "HV_X64_MSR_NESTED_SINT4", 64, Hv, Rw),
    (0x4000_1095, "HV_X64_MSR_NESTED_SINT5", 64, Hv, Rw),
    (0x4000_1096, "HV_X64_MSR_NESTED_SINT6", 64, Hv, Rw),
    (0x4000_1097, "HV_X64_MSR_NESTED_SINT7", 64, Hv, Rw),
    (0x4000_1098, "HV_X64_MSR_NESTED_SINT8", 64, Hv, Rw),
    (0x4000_1099, "HV_X64_MSR_NESTED_SINT9", 64, Hv, Rw),
    (0x4000_109A, "HV_X64_MSR_NESTED_SINT10", 64, Hv, Rw),
    (0x4000_109B, "HV_X64_MSR_NESTED_SINT11", 64, Hv, Rw),
    (0x4000_109C, "HV_X64_MSR_NESTED_SINT12", 64, Hv, Rw),
    (0x4000_109D, "HV_X64_MSR_NESTED_SINT13", 64, Hv, Rw),
    (0x4000_109E, "HV_X64_MSR_NESTED_SINT14", 64, Hv, Rw),
    (0x4000_109F, "HV_X64_MSR_NESTED_SINT15", 64, Hv, Rw),
    (0xC000_0080, "EFER", 64, Arch, Rw),
    (0xC000_0081, "STAR", 64, Arch, Rw),
    (0xC000_0082, "LSTAR", 64, Arch, Rw),
    (0xC000_0083, "CSTAR", 64, Arch, Rw),
    (0xC000_0084, "SF_MASK", 64, Arch, Rw),
    (0xC000_0100, "FS.Base", 64, Arch, Rw),
    (0xC000_0101, "GS.Base", 64, Arch, Rw),
    (0xC000_0102, "KernelGSbase", 64, Arch, Rw),
    (0xC000_0103, "TSC_AUX", 64, Arch, Rw),
];

#[test]
fn the_table_matches_the_written_out_list() {
    let expected: BTreeMap<u32, _> = EXPECTED
        .iter()
        .map(|&(index, name, width, class, access)| {
            (index, (name, width, class, reason(index, access).is_none()))
        })
        .collect();
    assert_eq!(expected.len(), EXPECTED.len(), "an index is listed twice");

    // Table to list.
    for entry in TABLE {
        let got = (entry.name, entry.width, entry.class, entry.saved);
        assert_eq!(expected.get(&entry.index), Some(&got), "{:#x}", entry.index);
    }
    // List to table.
    for (&index, &want) in &expected {
        let got = msr::info(index).map(|e| (e.name, e.width, e.class, e.saved));
        assert_eq!(got, Some(want), "{index:#x}");
        assert_eq!(msr::class(index), want.2, "{index:#x}");
    }
    assert_eq!(TABLE.len(), EXPECTED.len(), "the table repeats an index");
}

#[test]
fn every_reason_agrees_with_the_access_the_sources_give() {
    for &(index, name, _, _, access) in EXPECTED {
        assert_eq!(msr::not_saved(index), reason(index, access), "{name}");
    }
    // Each listed source fact is about an entry that is both readable and writable.
    for index in [WRITE_ACTS, APIC_VIEWS, STATUS].concat() {
        let row = EXPECTED.iter().find(|row| row.0 == index);
        assert_eq!(row.map(|row| row.4), Some(Rw), "{index:#x}");
    }
    assert_eq!(msr::not_saved(0x1234), None, "an unlisted index");
}
