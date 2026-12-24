//! Consistency checks over one virtual processor's state. Every finding is returned, not only the first.
//!
//! [`Severity::Error`] is a state the manuals call illegal or unreachable. [`Severity::Warning`] is one that one
//! vendor's virtual-machine entry would refuse, or that is legal in a mode this model cannot see.
//!
//! Sources, read through `primarysource` (`sdm` is Intel SDM 325462, `apm-2` is AMD APM volume 2, publication 24593):
//!
//! - `apm-2` §vol2.15.5.1: the illegal guest states of `VMRUN`; a non-canonical `RIP` faults in the guest instead.
//! - `sdm` §vol3.29.3.1.1 to §vol3.29.3.1.4: VM-entry checks on control registers, `DR7`, `PAT`, `EFER`, segments,
//!   descriptor tables, `RIP` and `RFLAGS`.
//! - `sdm` §vol3.2.5 (`CR3` reserved bits and `LAM`, `CR8` as `TPR[7:4]`, `CR4.PCIDE`, `CR4.CET`).
//! - `sdm` §vol3.20.2.3 and §vol3.20.2.4 (`DR6`, `DR7`).
//! - `sdm` §vol3.4.5.3 (registers and MSRs that hold linear addresses), §vol3.3.4.4 (`FS`/`GS` bases are MSRs).
//! - `sdm` §vol3.13.12.5.1 (x2APIC without the global enable is invalid), §vol3.13.4.3 (global and software enable).
//!
//! Not checked: anything that needs the guest's memory contents (page tables, descriptor tables), features the
//! processor does not report, `CR0`/`CR4` bits that VMX operation fixes, and the XSAVE area.

use core::fmt;
use core::ops::Range;

use crate::msr::{self, ApicBase, MsrSet};
use crate::regs::{Registers, Segment, cr0, cr4, efer, rflags};

/// How sure the check is that the state is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Refused by one vendor, or legal in a mode not modelled.
    Warning,
    /// Illegal or unreachable.
    Error,
}

/// The rule a finding broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Undefined or upper bits of `CR0`.
    Cr0Reserved,
    /// `PG` without `PE`.
    Cr0PagingWithoutProtection,
    /// `NW` without `CD`.
    Cr0NotWriteThroughWithoutCacheDisable,
    /// Address bits of `CR3` above the physical width.
    Cr3Reserved,
    /// Paging is on and the top table is outside RAM.
    Cr3Unmapped,
    /// Reserved bits of `CR4`.
    Cr4Reserved,
    /// `CR4.CET` without `CR0.WP`.
    Cr4CetWithoutWriteProtect,
    /// A `CR4` bit that exists only in long mode.
    Cr4NeedsLongMode,
    /// `CR8` wider than four bits.
    Cr8Range,
    /// `CR8` disagrees with the APIC task priority.
    Cr8Tpr,
    /// Reserved bits of `EFER`.
    EferReserved,
    /// `LMA` disagrees with `LME` and `PG`.
    EferLongModeActive,
    /// Long mode without `CR4.PAE`.
    LongModeWithoutPae,
    /// A fixed bit of `RFLAGS` is wrong.
    RflagsReserved,
    /// Virtual-8086 mode where it cannot be.
    RflagsVm,
    /// `RIP` above 4 GiB outside 64-bit code.
    RipWidth,
    /// Reserved bits of `DR6` or `DR7`.
    DebugReserved,
    /// A linear address that is not canonical.
    NonCanonical,
    /// A segment type that does not fit its register.
    SegmentType,
    /// A required segment is not present.
    SegmentPresent,
    /// Privilege levels that disagree.
    SegmentPrivilege,
    /// A base above 4 GiB where only 32 bits exist.
    SegmentBase,
    /// `G` disagrees with the limit.
    SegmentGranularity,
    /// A system selector that points into the LDT.
    SegmentSelector,
    /// `CS.L` and `CS.D` together in long mode.
    CodeLongAndDefault32,
    /// Reserved bits of `IA32_APIC_BASE`.
    ApicBaseReserved,
    /// x2APIC enabled with the APIC disabled.
    ApicX2WithoutEnable,
    /// The APIC page and `IA32_APIC_BASE` disagree.
    ApicDisabledButSoftwareEnabled,
    /// A memory type `PAT` cannot hold.
    PatEncoding,
    /// One MSR listed twice.
    MsrDuplicate,
    /// An MSR disagrees with the register it mirrors.
    MsrMismatch,
}

/// One inconsistency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// How sure.
    pub severity: Severity,
    /// Which rule.
    pub rule: Rule,
    /// The values that broke it.
    pub detail: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{severity}: {:?}: {}", self.rule, self.detail)
    }
}

/// The address widths of the processor the state is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cpu {
    /// Physical address bits, at most 52.
    pub physical_bits: u8,
    /// Linear address bits, 48 or 57.
    pub linear_bits: u8,
}

impl Default for Cpu {
    /// The architectural maxima, so an unknown processor is judged leniently.
    fn default() -> Self {
        Self {
            physical_bits: 52,
            linear_bits: 57,
        }
    }
}

/// The two words of the local APIC page the checks use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Apic {
    /// Spurious-interrupt vector register; bit 8 is the software enable.
    pub svr: u32,
    /// Task-priority register.
    pub tpr: u32,
}

/// Everything known about one virtual processor. What is absent is not checked.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    /// The register file.
    pub registers: &'a Registers,
    /// The captured MSRs.
    pub msrs: &'a MsrSet,
    /// Address widths.
    pub cpu: Cpu,
    /// Local APIC words, if captured.
    pub apic: Option<Apic>,
    /// Guest-physical ranges that hold RAM, if the memory map is known.
    pub memory: Option<&'a [Range<u64>]>,
}

impl<'a> Input<'a> {
    /// Registers and MSRs only, on a processor of the architectural maximum widths.
    #[must_use]
    pub fn new(registers: &'a Registers, msrs: &'a MsrSet) -> Self {
        Self {
            registers,
            msrs,
            cpu: Cpu::default(),
            apic: None,
            memory: None,
        }
    }
}

struct Report(Vec<Finding>);

impl Report {
    fn error(&mut self, rule: Rule, detail: String) {
        self.0.push(Finding {
            severity: Severity::Error,
            rule,
            detail,
        });
    }

    fn warn(&mut self, rule: Rule, detail: String) {
        self.0.push(Finding {
            severity: Severity::Warning,
            rule,
            detail,
        });
    }
}

/// Check the state of one virtual processor and return every finding, in a fixed order.
#[must_use]
pub fn x64(input: &Input<'_>) -> Vec<Finding> {
    let mut out = Report(Vec::new());
    control_registers(input, &mut out);
    cr8_and_efer(input.registers, &mut out);
    flags_and_debug(input, &mut out);
    segments(input, &mut out);
    addresses(input, &mut out);
    apic(input, &mut out);
    msrs(input, &mut out);
    out.0
}

fn control_registers(input: &Input<'_>, out: &mut Report) {
    let r = input.registers;
    let paging = r.cr0 & cr0::PG != 0;

    if r.cr0 >> 32 != 0 {
        out.error(
            Rule::Cr0Reserved,
            format!("CR0 {:#x} sets bits 63:32", r.cr0),
        );
    }
    let ignored = r.cr0 & 0xFFFF_FFFF & !cr0::DEFINED;
    if ignored != 0 {
        out.warn(
            Rule::Cr0Reserved,
            format!("CR0 sets undefined bits {ignored:#x}"),
        );
    }
    if paging && r.cr0 & cr0::PE == 0 {
        out.error(
            Rule::Cr0PagingWithoutProtection,
            "CR0.PG is set and CR0.PE is clear".into(),
        );
    }
    if r.cr0 & cr0::NW != 0 && r.cr0 & cr0::CD == 0 {
        out.error(
            Rule::Cr0NotWriteThroughWithoutCacheDisable,
            "CR0.NW is set and CR0.CD is clear".into(),
        );
    }

    let lam = (1u64 << 61) | (1u64 << 62);
    let physical = u32::from(input.cpu.physical_bits.min(52));
    let cr3_reserved = r.cr3 & (!0u64 << physical) & !lam;
    if cr3_reserved != 0 {
        out.error(
            Rule::Cr3Reserved,
            format!("CR3 sets reserved bits {cr3_reserved:#x} for {physical} physical bits"),
        );
    }
    if let (true, Some(memory)) = (paging, input.memory) {
        let table = r.cr3 & !0xFFF & !(!0u64 << physical);
        // PAE paging outside long mode takes a 32-byte table, not a page.
        let table = if !r.long_mode() && r.cr4 & cr4::PAE != 0 {
            r.cr3 & 0xFFFF_FFE0
        } else {
            table
        };
        if !memory.iter().any(|range| range.contains(&table)) {
            out.error(
                Rule::Cr3Unmapped,
                format!("CR0.PG is set and no RAM holds the table at {table:#x}"),
            );
        }
    }

    let cr4_reserved = r.cr4 & !cr4::DEFINED;
    if cr4_reserved != 0 {
        out.error(
            Rule::Cr4Reserved,
            format!("CR4 sets reserved bits {cr4_reserved:#x}"),
        );
    }
    if r.cr4 & cr4::CET != 0 && r.cr0 & cr0::WP == 0 {
        out.error(
            Rule::Cr4CetWithoutWriteProtect,
            "CR4.CET is set and CR0.WP is clear".into(),
        );
    }
    for (bit, name) in [(cr4::PCIDE, "PCIDE"), (cr4::FRED, "FRED")] {
        if r.cr4 & bit != 0 && !r.long_mode() {
            out.error(
                Rule::Cr4NeedsLongMode,
                format!("CR4.{name} is set outside long mode"),
            );
        }
    }
}

fn cr8_and_efer(r: &Registers, out: &mut Report) {
    let paging = r.cr0 & cr0::PG != 0;
    if r.cr8 > 15 {
        out.error(
            Rule::Cr8Range,
            format!("CR8 {:#x} does not fit in bits 3:0", r.cr8),
        );
    }

    let reserved = r.efer & !(efer::DEFINED | efer::READ_AS_ZERO);
    if reserved != 0 {
        out.error(
            Rule::EferReserved,
            format!("EFER sets reserved bits {reserved:#x}"),
        );
    }
    if r.efer & efer::READ_AS_ZERO != 0 {
        out.warn(
            Rule::EferReserved,
            format!("EFER {:#x} sets bits 7:1", r.efer),
        );
    }
    let lme = r.efer & efer::LME != 0;
    let lma = r.long_mode();
    if lma && !lme {
        out.error(
            Rule::EferLongModeActive,
            "EFER.LMA is set without EFER.LME".into(),
        );
    }
    if lma && !paging {
        out.error(
            Rule::EferLongModeActive,
            "EFER.LMA is set without CR0.PG".into(),
        );
    }
    if lme && paging && !lma {
        out.error(
            Rule::EferLongModeActive,
            "EFER.LME and CR0.PG are set and EFER.LMA is clear".into(),
        );
    }
    if (lma || (lme && paging)) && r.cr4 & cr4::PAE == 0 {
        out.error(
            Rule::LongModeWithoutPae,
            "long mode with paging needs CR4.PAE".into(),
        );
    }
}

fn flags_and_debug(input: &Input<'_>, out: &mut Report) {
    let r = input.registers;
    if r.rflags & rflags::FIXED_ONE == 0 {
        out.error(Rule::RflagsReserved, "RFLAGS bit 1 is clear".into());
    }
    let reserved = r.rflags & rflags::RESERVED_ZERO;
    if reserved != 0 {
        out.error(
            Rule::RflagsReserved,
            format!("RFLAGS sets reserved bits {reserved:#x}"),
        );
    }
    if r.rflags & rflags::VM != 0 && (r.long_mode() || r.cr0 & cr0::PE == 0) {
        out.error(
            Rule::RflagsVm,
            "RFLAGS.VM is set in long mode or without CR0.PE".into(),
        );
    }
    if !r.in_64_bit_code() && r.rip >> 32 != 0 {
        out.error(
            Rule::RipWidth,
            format!("RIP {:#x} has bits 63:32 outside 64-bit code", r.rip),
        );
    }

    if r.dr6 >> 32 != 0 {
        out.error(
            Rule::DebugReserved,
            format!("DR6 {:#x} sets bits 63:32", r.dr6),
        );
    }
    if r.dr7 >> 36 != 0 {
        out.error(
            Rule::DebugReserved,
            format!("DR7 {:#x} sets bits 63:36", r.dr7),
        );
    }
    if (r.dr7 >> 32) & 0xF != 0 {
        // Intel defines these for Processor Trace triggers; VMRUN refuses them.
        out.warn(
            Rule::DebugReserved,
            format!("DR7 {:#x} sets bits 35:32", r.dr7),
        );
    }
}

fn granularity(name: &str, segment: Segment, out: &mut Report) {
    let g = segment.attributes.granularity;
    if g && segment.limit & 0xFFF != 0xFFF {
        out.warn(
            Rule::SegmentGranularity,
            format!("{name}: G is set with limit {:#x}", segment.limit),
        );
    }
    if !g && segment.limit >> 20 != 0 {
        out.warn(
            Rule::SegmentGranularity,
            format!("{name}: G is clear with limit {:#x}", segment.limit),
        );
    }
}

fn segments(input: &Input<'_>, out: &mut Report) {
    let r = input.registers;
    system_segments(r, out);

    // Real mode: no descriptor was loaded, so the protected-mode rules say nothing.
    if r.cr0 & cr0::PE == 0 {
        return;
    }
    if r.rflags & rflags::VM != 0 {
        for (name, s) in [
            ("CS", r.cs),
            ("SS", r.ss),
            ("DS", r.ds),
            ("ES", r.es),
            ("FS", r.fs),
            ("GS", r.gs),
        ] {
            if s.base != u64::from(s.selector) << 4
                || s.limit != 0xFFFF
                || s.attributes.to_vmx() != 0xF3
            {
                out.warn(
                    Rule::SegmentType,
                    format!("{name} is not a virtual-8086 segment"),
                );
            }
        }
        return;
    }

    let cs = r.cs.attributes;
    let ss = r.ss.attributes;
    if cs.unusable || !cs.present {
        out.error(Rule::SegmentPresent, "CS is not present".into());
    }
    if !cs.code_or_data || !matches!(cs.kind, 3 | 9 | 11 | 13 | 15) {
        out.warn(
            Rule::SegmentType,
            format!("CS type {} is not accessed code", cs.kind),
        );
    }
    if r.long_mode() && cs.long && cs.db {
        out.error(
            Rule::CodeLongAndDefault32,
            "CS.L and CS.D are both set in long mode".into(),
        );
    }
    let privilege_ok = match cs.kind {
        3 => cs.dpl == 0,
        9 | 11 => cs.dpl == ss.dpl,
        13 | 15 => cs.dpl <= ss.dpl,
        _ => true,
    };
    if !privilege_ok {
        out.warn(
            Rule::SegmentPrivilege,
            format!("CS.DPL {} disagrees with SS.DPL {}", cs.dpl, ss.dpl),
        );
    }
    if ss.dpl != r.ss.rpl() || r.ss.rpl() != r.cs.rpl() {
        out.warn(
            Rule::SegmentPrivilege,
            format!(
                "SS.DPL {}, SS.RPL {} and CS.RPL {} differ",
                ss.dpl,
                r.ss.rpl(),
                r.cs.rpl()
            ),
        );
    }
    granularity("CS", r.cs, out);

    for (name, s) in [
        ("SS", r.ss),
        ("DS", r.ds),
        ("ES", r.es),
        ("FS", r.fs),
        ("GS", r.gs),
    ] {
        let a = s.attributes;
        if a.unusable {
            continue;
        }
        if !a.present {
            // A VMCB marks a null segment with P clear and has no unusable bit.
            out.warn(
                Rule::SegmentPresent,
                format!("{name} is usable and not present"),
            );
            continue;
        }
        let type_ok = if name == "SS" {
            matches!(a.kind, 3 | 7)
        } else {
            a.kind & 1 != 0 && (a.kind & 8 == 0 || a.kind & 2 != 0)
        };
        if !a.code_or_data || !type_ok {
            out.warn(
                Rule::SegmentType,
                format!("{name} type {} is not allowed", a.kind),
            );
        }
        granularity(name, s, out);
    }
}

fn system_segments(r: &Registers, out: &mut Report) {
    let tr = r.tr.attributes;
    let protected = r.cr0 & cr0::PE != 0;
    if r.tr.table_indicator() {
        out.error(Rule::SegmentSelector, "TR selects the LDT".into());
    }
    if protected {
        if tr.unusable || !tr.present {
            out.error(Rule::SegmentPresent, "TR is not present".into());
        }
        let busy = tr.kind == 11 || (!r.long_mode() && tr.kind == 3);
        if tr.code_or_data || !busy {
            out.warn(
                Rule::SegmentType,
                format!("TR type {} is not a busy TSS", tr.kind),
            );
        }
        granularity("TR", r.tr, out);
    }

    let ldtr = r.ldtr.attributes;
    if ldtr.unusable || !ldtr.present {
        return;
    }
    if r.ldtr.table_indicator() {
        out.error(Rule::SegmentSelector, "LDTR selects the LDT".into());
    }
    if ldtr.code_or_data || ldtr.kind != 2 {
        out.warn(
            Rule::SegmentType,
            format!("LDTR type {} is not an LDT", ldtr.kind),
        );
    }
    granularity("LDTR", r.ldtr, out);
}

fn canonical(address: u64, bits: u8) -> bool {
    // Bits 63 down to the sign bit are all alike.
    let shift = u32::from(bits.clamp(1, 64)) - 1;
    let high = address >> shift;
    high == 0 || high == u64::MAX >> shift
}

fn addresses(input: &Input<'_>, out: &mut Report) {
    let r = input.registers;
    let bits = input.cpu.linear_bits;
    let ldtr_usable = !r.ldtr.attributes.unusable && r.ldtr.attributes.present;
    for (name, address, applies) in [
        ("GDTR.base", r.gdtr.base, true),
        ("IDTR.base", r.idtr.base, true),
        ("TR.base", r.tr.base, true),
        ("FS.base", r.fs.base, true),
        ("GS.base", r.gs.base, true),
        ("LDTR.base", r.ldtr.base, ldtr_usable),
    ] {
        if applies && !canonical(address, bits) {
            out.error(
                Rule::NonCanonical,
                format!("{name} {address:#x} is not canonical"),
            );
        }
    }
    if r.in_64_bit_code() && !canonical(r.rip, bits) {
        // Legal to load; the guest takes #GP at its first fetch.
        out.warn(
            Rule::NonCanonical,
            format!("RIP {:#x} is not canonical", r.rip),
        );
    }
    for index in [
        msr::SYSENTER_ESP,
        msr::SYSENTER_EIP,
        msr::LSTAR,
        msr::FS_BASE,
        msr::GS_BASE,
        msr::KERNEL_GS_BASE,
    ] {
        if let Some(value) = input.msrs.get(index) {
            if !canonical(value, bits) {
                out.error(
                    Rule::NonCanonical,
                    format!("MSR {index:#x} holds {value:#x}, not canonical"),
                );
            }
        }
    }
    for (name, segment) in [("CS", r.cs), ("SS", r.ss), ("DS", r.ds), ("ES", r.es)] {
        let usable = name == "CS" || !segment.attributes.unusable;
        if usable && segment.base >> 32 != 0 {
            out.error(
                Rule::SegmentBase,
                format!("{name}.base {:#x} has bits 63:32", segment.base),
            );
        }
    }
}

fn apic(input: &Input<'_>, out: &mut Report) {
    let base = input.msrs.get(msr::APIC_BASE).map(ApicBase);
    if let Some(base) = base {
        let physical = u32::from(input.cpu.physical_bits.min(52));
        let reserved = base.0 & (0xFF | (1 << 9) | (!0u64 << physical));
        if reserved != 0 {
            out.error(
                Rule::ApicBaseReserved,
                format!("IA32_APIC_BASE sets reserved bits {reserved:#x}"),
            );
        }
        if base.x2apic() && !base.enabled() {
            out.error(
                Rule::ApicX2WithoutEnable,
                "x2APIC enable is set and the global enable is clear".into(),
            );
        }
    }
    let Some(apic) = input.apic else {
        return;
    };
    if base.is_some_and(|b| !b.enabled()) {
        if apic.svr & (1 << 8) != 0 {
            out.warn(
                Rule::ApicDisabledButSoftwareEnabled,
                "the APIC is globally disabled and its page says software enabled".into(),
            );
        }
        return;
    }
    let class = u64::from((apic.tpr >> 4) & 0xF);
    if input.registers.cr8 != class {
        out.error(
            Rule::Cr8Tpr,
            format!(
                "CR8 is {} and TPR bits 7:4 are {class}",
                input.registers.cr8
            ),
        );
    }
}

fn msrs(input: &Input<'_>, out: &mut Report) {
    let r = input.registers;
    let mut seen: Vec<u32> = input.msrs.entries().iter().map(|e| e.index).collect();
    seen.sort_unstable();
    let mut repeated: Vec<u32> = seen
        .windows(2)
        .filter(|w| w[0] == w[1])
        .map(|w| w[0])
        .collect();
    repeated.dedup();
    for index in repeated {
        out.error(
            Rule::MsrDuplicate,
            format!("MSR {index:#x} is listed more than once"),
        );
    }

    for (index, name, register) in [
        (msr::EFER, "EFER", r.efer),
        (msr::FS_BASE, "FS.base", r.fs.base),
        (msr::GS_BASE, "GS.base", r.gs.base),
    ] {
        if let Some(value) = input.msrs.get(index) {
            if value != register {
                out.error(
                    Rule::MsrMismatch,
                    format!("MSR {index:#x} is {value:#x} and {name} is {register:#x}"),
                );
            }
        }
    }

    if let Some(pat) = input.msrs.get(msr::PAT) {
        for (entry, byte) in pat.to_le_bytes().into_iter().enumerate() {
            if !matches!(byte, 0 | 1 | 4..=7) {
                out.error(
                    Rule::PatEncoding,
                    format!("PAT entry {entry} holds {byte:#x}"),
                );
            }
        }
    }
}
