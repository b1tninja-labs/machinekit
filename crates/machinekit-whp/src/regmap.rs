//! WHP register names and values to the fields of the neutral model, and back.
//!
//! Sources. Register codes: [`crate::regnames`]; they were compared with `WinHvPlatformDefs.h` (SDK
//! 10.0.26100.0). The layouts of `WHV_X64_SEGMENT_REGISTER` and `WHV_X64_TABLE_REGISTER` inside the 16-byte
//! `WHV_REGISTER_VALUE` are from the same header. `SynIC` MSR addresses:
//! `msdocs:tlfs-inter-partition-communication` §synic-registers; guest OS id and hypercall:
//! `msdocs:tlfs-hypercall-interface`; reference TSC: `msdocs:tlfs-timers`; VP assist page and VP runtime
//! (read-only): `msdocs:tlfs-vp-properties`. The other mapped MSR addresses are the ones
//! [`machinekit_model::msr`] cites. The addresses in [`KeptReason::UnlistedMsr`] are from `sdm` §vol4 (Intel SDM
//! 325462) and, for `VM_CR` and `VM_HSAVE_PA`, `apm-2` §vol2.15.30 (AMD APM 24593).
//!
//! **Inference:** that a register holds the MSR or field of the same name. No page states it.
//!
//! A code with no field here is kept with all 16 bytes and written back unchanged. For every code in
//! [`crate::regnames::REGISTERS`] without a field, [`kept_reason`] says why; unknown codes are kept too.

use crate::regnames::RegisterName;
use machinekit_core::{Budget, Error, Limits, Result};
use machinekit_model::msr::{self, MsrSet, MsrValue};
use machinekit_model::regs::{Gpr, Registers, Segment, SegmentAttributes, TableRegister};

/// The bytes of one `WHV_REGISTER_VALUE`, little-endian.
pub type Value = [u8; 16];

/// A register name with its value.
pub type Register = (RegisterName, Value);

/// The segment registers, in the order of their codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum SegmentName {
    Es,
    Cs,
    Ss,
    Ds,
    Fs,
    Gs,
    Ldtr,
    Tr,
}

const SEGMENTS: [SegmentName; 8] = [
    SegmentName::Es,
    SegmentName::Cs,
    SegmentName::Ss,
    SegmentName::Ds,
    SegmentName::Fs,
    SegmentName::Gs,
    SegmentName::Ldtr,
    SegmentName::Tr,
];

/// Where a register lives in the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelField {
    /// A general-purpose register.
    Gpr(Gpr),
    /// `RIP`.
    Rip,
    /// `RFLAGS`.
    Rflags,
    /// A segment register.
    Segment(SegmentName),
    /// `IDTR`.
    Idtr,
    /// `GDTR`.
    Gdtr,
    /// `CR0`, `CR2`, `CR3`, `CR4` or `CR8`, by number.
    Cr(u8),
    /// `DR0` to `DR3`.
    Dr(u8),
    /// `DR6`.
    Dr6,
    /// `DR7`.
    Dr7,
    /// `EFER`, a field of [`Registers`] and not of the MSR set.
    Efer,
    /// An entry of the [`MsrSet`], by MSR index.
    Msr(u32),
}

/// Why a known register has no model field and is kept as its 16 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptReason {
    /// FP, MMX, XMM and their control words. The model holds this state only as a whole XSAVE area
    /// (`VpState::xsave`), and no page read says how a register value corresponds to the bytes of that area.
    XsaveArea,
    /// The model has no field for `XCR0`, which is not part of the XSAVE area either.
    ExtendedControl,
    /// Virtual `CR0`, `CR3`, `CR4` and `CR8`: no model field, and no page read says what they hold.
    VirtualControl,
    /// APIC and x2APIC registers. The model holds the APIC as a register page (`LapicPage`), and no page read
    /// says which member of the value each register uses or how it corresponds to the page. `APIC_BASE` is an
    /// MSR and is mapped.
    ApicPage,
    /// Pending interruptions and events, interrupt and activity state: no model field.
    Event,
    /// Nested virtualization state and operations: no model field.
    Nested,
    /// A value of the processor or the hypervisor for which no MSR address was identified, so the MSR set cannot
    /// hold it: the initial APIC ID, the TSC virtual offset, `SSP` and the reference TSC sequence.
    NoMsrAddress,
    /// An MSR, with the address it was identified with, that [`machinekit_model::msr`] does not list.
    /// [`export`] does not set unlisted entries of the MSR set, so mapping it would drop the value.
    /// That the register holds this MSR is an inference from the names.
    UnlistedMsr(u32),
}

/// Why a known register has no model field; `None` for a register with one and for an unknown code.
#[must_use]
pub fn kept_reason(name: RegisterName) -> Option<KeptReason> {
    use KeptReason::{
        ApicPage, Event, ExtendedControl, Nested, NoMsrAddress, UnlistedMsr, VirtualControl,
        XsaveArea,
    };
    name.info()?;
    let code = name.0;
    Some(match code {
        0x27 => ExtendedControl,
        0x28..=0x2B => VirtualControl,
        0x1000..=0x1019 => XsaveArea,
        0x200C | 0x2087 | 0x208E | 0x501A => NoMsrAddress,
        // MTRR pairs 8 to F.
        0x2018..=0x201F => UnlistedMsr(0x200 + (code - 0x2010) * 2),
        0x2048..=0x204F => UnlistedMsr(0x201 + (code - 0x2040) * 2),
        0x207C => UnlistedMsr(0xD90), // BNDCFGS
        0x207E => UnlistedMsr(0xE7),  // MPERF, `MCount`
        0x207F => UnlistedMsr(0xE8),  // APERF, `ACount`
        0x2088 => UnlistedMsr(0x122), // TSX_CTRL
        0x2098 => UnlistedMsr(0xE1),  // UMWAIT_CONTROL
        0x2099 => UnlistedMsr(0x1C4), // XFD
        0x209A => UnlistedMsr(0x1C5), // XFD_ERR
        0x20A1 => UnlistedMsr(0x3A),  // FEATURE_CONTROL
        // The VMX capability MSRs, from VMX_BASIC to VMX_TRUE_ENTRY_CTLS.
        0x20A2..=0x20B2 => UnlistedMsr(0x480 + (code - 0x20A2)),
        0x20B3 => UnlistedMsr(0xC001_0117), // VM_HSAVE_PA
        0x20B4 => UnlistedMsr(0xC001_0114), // VM_CR
        0x3002..=0x303F => ApicPage,
        0x5050..=0x5053 => Nested,
        0x8000_0000..=0x8000_0008 => Event,
        _ => return None,
    })
}

/// Register code and MSR index for the MSRs that are not runs.
const MSRS: &[(u32, u32)] = &[
    (0x2000, msr::TSC),
    (0x2002, msr::KERNEL_GS_BASE),
    (0x2003, msr::APIC_BASE),
    (0x2004, msr::PAT),
    (0x2005, msr::SYSENTER_CS),
    (0x2006, msr::SYSENTER_EIP),
    (0x2007, msr::SYSENTER_ESP),
    (0x2008, msr::STAR),
    (0x2009, msr::LSTAR),
    (0x200A, msr::CSTAR),
    (0x200B, msr::SF_MASK),
    (0x200D, 0xFE),
    (0x200E, 0x2FF),
    (0x2070, 0x250),
    (0x2071, 0x258),
    (0x2072, 0x259),
    (0x207B, msr::TSC_AUX),
    (0x2084, 0x48),
    (0x2085, 0x49),
    (0x208B, 0xDA0),
    (0x208C, 0x6A0),
    (0x208D, 0x6A2),
    (0x208F, 0x6A4),
    (0x2090, 0x6A5),
    (0x2091, 0x6A6),
    (0x2092, 0x6A7),
    (0x2093, 0x6A8),
    (0x2095, 0x6E0),
    (0x2096, 0x3B),
    (0x20A0, 0x1A0),
    (0x4010, 0x4000_0080),
    (0x4011, 0x4000_0081),
    (0x4012, 0x4000_0082),
    (0x4013, 0x4000_0083),
    (0x4014, 0x4000_0084),
    (0x5001, 0x4000_0001),
    (0x5000, 0x4000_0010),
    (0x5002, 0x4000_0000),
    (0x5013, 0x4000_0073),
    (0x5017, 0x4000_0021),
];

/// Runs of consecutive register codes over evenly spaced MSR indices: first code, count, first index, step.
const MSR_RUNS: &[(u32, u32, u32, u32)] = &[
    // PhysBase0..7 and PhysMask0..7. The model's table has no pair 8 to F.
    (0x2010, 8, 0x200, 2),
    (0x2040, 8, 0x201, 2),
    (0x2073, 8, 0x268, 1),
    (0x4000, 16, 0x4000_0090, 1),
];

const CONTROL: [u8; 5] = [0, 2, 3, 4, 8];

fn msr_of(code: u32) -> Option<u32> {
    MSRS.iter()
        .find(|&&(c, _)| c == code)
        .map(|&(_, index)| index)
        .or_else(|| {
            MSR_RUNS
                .iter()
                .find(|&&(first, count, ..)| (first..first + count).contains(&code))
                .map(|&(first, _, index, step)| index + (code - first) * step)
        })
}

fn code_of_msr(index: u32) -> Option<u32> {
    MSRS.iter()
        .find(|&&(_, i)| i == index)
        .map(|&(code, _)| code)
        .or_else(|| {
            MSR_RUNS.iter().find_map(|&(code, count, first, step)| {
                let offset = index.checked_sub(first)?;
                (offset % step == 0 && offset / step < count).then(|| code + offset / step)
            })
        })
}

/// The model field of a register, or `None` if the model has none.
#[must_use]
#[allow(clippy::cast_possible_truncation)] // every index is below 16
pub fn field_of(name: RegisterName) -> Option<ModelField> {
    let code = name.0;
    Some(match code {
        0x00..=0x0F => ModelField::Gpr(Gpr::ALL[code as usize]),
        0x10 => ModelField::Rip,
        0x11 => ModelField::Rflags,
        0x12..=0x19 => ModelField::Segment(SEGMENTS[(code - 0x12) as usize]),
        0x1A => ModelField::Idtr,
        0x1B => ModelField::Gdtr,
        0x1C..=0x20 => ModelField::Cr(CONTROL[(code - 0x1C) as usize]),
        0x21..=0x24 => ModelField::Dr((code - 0x21) as u8),
        0x25 => ModelField::Dr6,
        0x26 => ModelField::Dr7,
        0x2001 => ModelField::Efer,
        _ => ModelField::Msr(msr_of(code)?),
    })
}

/// The register holding a model field, or `None` if WHP has no name for it.
#[must_use]
#[allow(clippy::cast_possible_truncation)] // positions in arrays of at most 16
pub fn name_of(field: ModelField) -> Option<RegisterName> {
    let code = match field {
        ModelField::Gpr(g) => g as u32,
        ModelField::Rip => 0x10,
        ModelField::Rflags => 0x11,
        ModelField::Segment(s) => 0x12 + s as u32,
        ModelField::Idtr => 0x1A,
        ModelField::Gdtr => 0x1B,
        ModelField::Cr(n) => 0x1C + CONTROL.iter().position(|&c| c == n)? as u32,
        ModelField::Dr(n) if n < 4 => 0x21 + u32::from(n),
        ModelField::Dr(_) => return None,
        ModelField::Dr6 => 0x25,
        ModelField::Dr7 => 0x26,
        ModelField::Efer => 0x2001,
        ModelField::Msr(index) => code_of_msr(index)?,
    };
    Some(RegisterName(code))
}

/// The registers of one virtual processor, split between the model and what it has no field for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VpRegisters {
    /// The register file.
    pub registers: Registers,
    /// MSRs, in the order given.
    pub msrs: MsrSet,
    /// Registers with no model field, in the order given.
    pub kept: Vec<Register>,
}

/// What [`export`] produced, and what it could not express.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Export {
    /// Registers to set.
    pub registers: Vec<Register>,
    /// MSR entries that are not set: no register name, not state a destination is given
    /// ([`msr::MsrInfo::saved`]), or a repeat of an earlier index.
    pub unexported: Vec<MsrValue>,
}

fn invalid<T>(field: &'static str, reason: &'static str) -> Result<T> {
    Err(Error::Invalid {
        field,
        offset: 0,
        reason,
    })
}

fn u64_at(value: &Value, at: usize) -> u64 {
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&value[at..at + 8]);
    u64::from_le_bytes(bytes)
}

fn scalar(value: u64) -> Value {
    let mut out = [0; 16];
    out[..8].copy_from_slice(&value.to_le_bytes());
    out
}

fn segment_from(value: &Value) -> Result<Segment> {
    let attributes = u16::from_le_bytes([value[14], value[15]]);
    if attributes & 0x0F00 != 0 {
        return invalid("segment attributes", "reserved bits are set");
    }
    Ok(Segment {
        base: u64_at(value, 0),
        limit: u32::from_le_bytes([value[8], value[9], value[10], value[11]]),
        selector: u16::from_le_bytes([value[12], value[13]]),
        attributes: SegmentAttributes::from_vmx(u32::from(attributes)),
    })
}

#[allow(clippy::cast_possible_truncation)] // the reserved bits and bit 16 are masked off
fn segment_to(segment: Segment) -> Value {
    let mut attributes = segment.attributes;
    // The WHP layout has no unusable bit; a null segment is one that is not present.
    if attributes.unusable {
        attributes.present = false;
    }
    let mut out = scalar(segment.base);
    out[8..12].copy_from_slice(&segment.limit.to_le_bytes());
    out[12..14].copy_from_slice(&segment.selector.to_le_bytes());
    out[14..16].copy_from_slice(&((attributes.to_vmx() & 0xF0FF) as u16).to_le_bytes());
    out
}

fn table_from(value: &Value) -> TableRegister {
    TableRegister {
        limit: u16::from_le_bytes([value[6], value[7]]),
        base: u64_at(value, 8),
    }
}

fn table_to(table: TableRegister) -> Value {
    let mut out = [0; 16];
    out[6..8].copy_from_slice(&table.limit.to_le_bytes());
    out[8..].copy_from_slice(&table.base.to_le_bytes());
    out
}

fn segment_mut(r: &mut Registers, name: SegmentName) -> &mut Segment {
    match name {
        SegmentName::Es => &mut r.es,
        SegmentName::Cs => &mut r.cs,
        SegmentName::Ss => &mut r.ss,
        SegmentName::Ds => &mut r.ds,
        SegmentName::Fs => &mut r.fs,
        SegmentName::Gs => &mut r.gs,
        SegmentName::Ldtr => &mut r.ldtr,
        SegmentName::Tr => &mut r.tr,
    }
}

fn cr_mut(r: &mut Registers, n: u8) -> &mut u64 {
    match n {
        0 => &mut r.cr0,
        2 => &mut r.cr2,
        3 => &mut r.cr3,
        4 => &mut r.cr4,
        _ => &mut r.cr8,
    }
}

/// The codes that fill [`Registers`]: every one must be captured.
fn register_file_codes() -> impl Iterator<Item = u32> {
    (0x00..=0x26).chain([0x2001])
}

/// Read captured registers into the model, under [`Limits::default`].
///
/// # Errors
///
/// [`Error::Invalid`] if a name repeats, a segment has reserved attribute bits set, or a register of the
/// register file is missing (the model would otherwise hold a zero that was never read).
pub fn import(values: &[Register]) -> Result<VpRegisters> {
    import_bounded(values, &Limits::default())
}

/// [`import`] under the caller's limits.
///
/// # Errors
///
/// As [`import`], and [`Error::Limit`] naming `max_count`, `max_alloc` or `max_total_alloc`.
pub fn import_bounded(values: &[Register], limits: &Limits) -> Result<VpRegisters> {
    let count = values.len() as u64;
    if count > limits.max_count {
        return Err(Error::Limit {
            limit: "max_count",
            value: count,
            max: limits.max_count,
        });
    }
    // No list built below is longer than the input; twice, for growth.
    Budget::new(limits).charge_items::<Register>(count.saturating_mul(2))?;
    let mut out = VpRegisters::default();
    let mut seen = std::collections::BTreeSet::new();
    for &(name, value) in values {
        if !seen.insert(name.0) {
            return invalid("register name", "appears twice");
        }
        let low = u64_at(&value, 0);
        let r = &mut out.registers;
        match field_of(name) {
            None => out.kept.push((name, value)),
            Some(ModelField::Gpr(g)) => r.set_gpr(g, low),
            Some(ModelField::Rip) => r.rip = low,
            Some(ModelField::Rflags) => r.rflags = low,
            Some(ModelField::Segment(s)) => *segment_mut(r, s) = segment_from(&value)?,
            Some(ModelField::Idtr) => r.idtr = table_from(&value),
            Some(ModelField::Gdtr) => r.gdtr = table_from(&value),
            Some(ModelField::Cr(n)) => *cr_mut(r, n) = low,
            Some(ModelField::Dr(n)) => r.dr[usize::from(n)] = low,
            Some(ModelField::Dr6) => r.dr6 = low,
            Some(ModelField::Dr7) => r.dr7 = low,
            Some(ModelField::Efer) => r.efer = low,
            Some(ModelField::Msr(index)) => out.msrs.push(index, low),
        }
    }
    if register_file_codes().any(|code| !seen.contains(&code)) {
        return invalid("register file", "a register was not captured");
    }
    Ok(out)
}

/// Pairs of register codes that have to be set in this order, whatever order the MSR set holds them in.
const SET_BEFORE: [(u32, u32); 2] = [
    // `WHvRegisterGuestOsId`, `WHvX64RegisterHypercall`: with a zero identity the enable bit of the hypercall MSR
    // stays zero (`msdocs:tlfs-hypercall-interface`).
    (0x5002, 0x5001),
    // `TscAdjust`, `Tsc`: on a processor a write to either moves the other by the same amount (`sdm`
    // §vol3.20.17.3), so the one written last reads back as captured, and that has to be the TSC. The adjust
    // value then differs from the captured one. **Assumption:** WHP register writes behave like these MSR writes.
    (0x2096, 0x2000),
];

/// Turn the model back into registers to set: the register file, then MSRs, then the kept registers. The guest OS
/// identity is moved before the hypercall MSR, and `TscAdjust` before `Tsc`. **Assumption:** the registers of one
/// call are applied in array order; no page states it.
///
/// # Errors
///
/// [`Error::Invalid`] if the MSR set disagrees with the register file about `EFER`, `FS.Base` or `GS.Base`,
/// or a kept register names a model field.
pub fn export(vp: &VpRegisters) -> Result<Export> {
    let mut registers = vp.registers.clone();
    let mut out = Export::default();
    for code in register_file_codes() {
        let name = RegisterName(code);
        let r = &mut registers;
        let value = match field_of(name) {
            Some(ModelField::Gpr(g)) => scalar(r.gpr(g)),
            Some(ModelField::Rip) => scalar(r.rip),
            Some(ModelField::Rflags) => scalar(r.rflags),
            Some(ModelField::Segment(s)) => segment_to(*segment_mut(r, s)),
            Some(ModelField::Idtr) => table_to(r.idtr),
            Some(ModelField::Gdtr) => table_to(r.gdtr),
            Some(ModelField::Cr(n)) => scalar(*cr_mut(r, n)),
            Some(ModelField::Dr(n)) => scalar(r.dr[usize::from(n)]),
            Some(ModelField::Dr6) => scalar(r.dr6),
            Some(ModelField::Dr7) => scalar(r.dr7),
            Some(ModelField::Efer) => scalar(r.efer),
            Some(ModelField::Msr(_)) | None => continue,
        };
        out.registers.push((name, value));
    }
    let mut seen = std::collections::BTreeSet::new();
    for &entry in vp.msrs.entries() {
        let first = seen.insert(entry.index);
        let covered_by = match entry.index {
            msr::EFER => Some(vp.registers.efer),
            msr::FS_BASE => Some(vp.registers.fs.base),
            msr::GS_BASE => Some(vp.registers.gs.base),
            _ => None,
        };
        if let Some(field) = covered_by {
            if field != entry.value {
                return invalid("msr", "disagrees with the register file");
            }
            continue;
        }
        let saved = msr::info(entry.index).is_some_and(|i| i.saved);
        match code_of_msr(entry.index) {
            Some(code) if first && saved => out
                .registers
                .push((RegisterName(code), scalar(entry.value))),
            _ => out.unexported.push(entry),
        }
    }
    for &(name, value) in &vp.kept {
        if field_of(name).is_some() {
            return invalid("kept register", "names a model field");
        }
        out.registers.push((name, value));
    }
    for (first, then) in SET_BEFORE {
        let at = |code| out.registers.iter().position(|r| r.0.0 == code);
        match (at(first), at(then)) {
            (Some(first), Some(then)) if first > then => {
                let moved = out.registers.remove(first);
                out.registers.insert(then, moved);
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regnames::{REGISTERS, RegisterGroup};

    #[test]
    fn import_bounded_refuses_past_the_limits() {
        let all = captured();
        for (limit, limits) in [
            (
                "max_count",
                Limits {
                    max_count: 4,
                    ..Limits::default()
                },
            ),
            (
                "max_total_alloc",
                Limits {
                    max_total_alloc: 100,
                    ..Limits::default()
                },
            ),
        ] {
            let got = import_bounded(&all, &limits);
            assert!(
                matches!(got, Err(Error::Limit { limit: l, .. }) if l == limit),
                "{limit}: {got:?}"
            );
        }
        assert!(import_bounded(&all, &Limits::default()).is_ok());
    }

    #[test]
    fn every_mapped_name_maps_back() {
        let mut mapped = 0;
        for row in REGISTERS {
            let name = RegisterName(row.code);
            if let Some(field) = field_of(name) {
                assert_eq!(name_of(field), Some(name), "{}", row.name);
                mapped += 1;
            }
        }
        // 39 register-file codes and EFER, 40 single MSRs, and 8 + 8 + 8 + 16 in runs.
        assert_eq!(mapped, 39 + 1 + 40 + 40);
    }

    #[test]
    fn every_known_name_has_a_field_or_a_reason_but_not_both() {
        for row in REGISTERS {
            let name = RegisterName(row.code);
            let reason = kept_reason(name);
            assert_ne!(
                field_of(name).is_some(),
                reason.is_some(),
                "{}: {reason:?}",
                row.name
            );
            if let Some(KeptReason::UnlistedMsr(index)) = reason {
                assert!(msr::info(index).is_none(), "{} {index:#x}", row.name);
            }
        }
        for code in [0x002C, 0x1020, 0x200F, 0x3004, 0x8000_0009] {
            assert_eq!(kept_reason(RegisterName(code)), None, "{code:#x}");
        }
    }

    #[test]
    fn unlisted_msr_addresses_are_distinct() {
        let mut seen = std::collections::BTreeSet::new();
        for row in REGISTERS {
            if let Some(KeptReason::UnlistedMsr(index)) = kept_reason(RegisterName(row.code)) {
                assert!(seen.insert(index), "{} {index:#x}", row.name);
            }
        }
        // 16 MTRR, 8 single, 17 VMX and 2 SVM.
        assert_eq!(seen.len(), 16 + 8 + 17 + 2);
    }

    /// Written out from the sources the module cites, not computed from register codes.
    #[test]
    #[rustfmt::skip]
    fn unlisted_msr_addresses_are_pinned_by_name() {
        let expected = std::collections::BTreeMap::from([
            ("WHvX64RegisterMsrMtrrPhysBase8", 0x210), ("WHvX64RegisterMsrMtrrPhysMask8", 0x211),
            ("WHvX64RegisterMsrMtrrPhysBase9", 0x212), ("WHvX64RegisterMsrMtrrPhysMask9", 0x213),
            ("WHvX64RegisterMsrMtrrPhysBaseA", 0x214), ("WHvX64RegisterMsrMtrrPhysMaskA", 0x215),
            ("WHvX64RegisterMsrMtrrPhysBaseB", 0x216), ("WHvX64RegisterMsrMtrrPhysMaskB", 0x217),
            ("WHvX64RegisterMsrMtrrPhysBaseC", 0x218), ("WHvX64RegisterMsrMtrrPhysMaskC", 0x219),
            ("WHvX64RegisterMsrMtrrPhysBaseD", 0x21A), ("WHvX64RegisterMsrMtrrPhysMaskD", 0x21B),
            ("WHvX64RegisterMsrMtrrPhysBaseE", 0x21C), ("WHvX64RegisterMsrMtrrPhysMaskE", 0x21D),
            ("WHvX64RegisterMsrMtrrPhysBaseF", 0x21E), ("WHvX64RegisterMsrMtrrPhysMaskF", 0x21F),
            ("WHvX64RegisterBndcfgs", 0xD90),
            ("WHvX64RegisterMCount", 0xE7),
            ("WHvX64RegisterACount", 0xE8),
            ("WHvX64RegisterTsxCtrl", 0x122),
            ("WHvX64RegisterUmwaitControl", 0xE1),
            ("WHvX64RegisterXfd", 0x1C4),
            ("WHvX64RegisterXfdErr", 0x1C5),
            ("WHvX64RegisterIa32FeatureControl", 0x3A),
            ("WHvX64RegisterIa32VmxBasic", 0x480),
            ("WHvX64RegisterIa32VmxPinbasedCtls", 0x481),
            ("WHvX64RegisterIa32VmxProcbasedCtls", 0x482),
            ("WHvX64RegisterIa32VmxExitCtls", 0x483),
            ("WHvX64RegisterIa32VmxEntryCtls", 0x484),
            ("WHvX64RegisterIa32VmxMisc", 0x485),
            ("WHvX64RegisterIa32VmxCr0Fixed0", 0x486),
            ("WHvX64RegisterIa32VmxCr0Fixed1", 0x487),
            ("WHvX64RegisterIa32VmxCr4Fixed0", 0x488),
            ("WHvX64RegisterIa32VmxCr4Fixed1", 0x489),
            ("WHvX64RegisterIa32VmxVmcsEnum", 0x48A),
            ("WHvX64RegisterIa32VmxProcbasedCtls2", 0x48B),
            ("WHvX64RegisterIa32VmxEptVpidCap", 0x48C),
            ("WHvX64RegisterIa32VmxTruePinbasedCtls", 0x48D),
            ("WHvX64RegisterIa32VmxTrueProcbasedCtls", 0x48E),
            ("WHvX64RegisterIa32VmxTrueExitCtls", 0x48F),
            ("WHvX64RegisterIa32VmxTrueEntryCtls", 0x490),
            ("WHvX64RegisterAmdVmHsavePa", 0xC001_0117),
            ("WHvX64RegisterAmdVmCr", 0xC001_0114),
        ]);
        let got: std::collections::BTreeMap<&str, u32> = REGISTERS
            .iter()
            .filter_map(|row| match kept_reason(RegisterName(row.code)) {
                Some(KeptReason::UnlistedMsr(index)) => Some((row.name, index)),
                _ => None,
            })
            .collect();
        assert_eq!(got, expected);
    }

    #[test]
    fn msr_indices_match_the_model_table() {
        for row in REGISTERS {
            if let Some(ModelField::Msr(index)) = field_of(RegisterName(row.code)) {
                assert!(msr::info(index).is_some(), "{} {index:#x}", row.name);
            }
        }
    }

    #[test]
    fn chosen_names_reach_the_expected_msr() {
        for (name, index) in [
            ("WHvX64RegisterSysenterEip", 0x176),
            ("WHvX64RegisterSysenterEsp", 0x175),
            ("WHvX64RegisterMsrMtrrPhysBase7", 0x20E),
            ("WHvX64RegisterMsrMtrrPhysMask7", 0x20F),
            ("WHvX64RegisterMsrMtrrFix4kF8000", 0x26F),
            ("WHvRegisterSint15", 0x4000_009F),
            ("WHvRegisterSimp", 0x4000_0083),
            ("WHvRegisterGuestOsId", 0x4000_0000),
            ("WHvRegisterReferenceTsc", 0x4000_0021),
            ("WHvRegisterVpRuntime", 0x4000_0010),
            ("WHvRegisterVpAssistPage", 0x4000_0073),
        ] {
            let code = RegisterName::from_name(name).unwrap();
            assert_eq!(field_of(code), Some(ModelField::Msr(index)), "{name}");
        }
    }

    #[test]
    fn groups_without_a_field_are_unmapped() {
        for row in REGISTERS {
            if matches!(
                row.group,
                RegisterGroup::FpVector | RegisterGroup::Apic | RegisterGroup::EventInterrupt
            ) {
                assert_eq!(field_of(RegisterName(row.code)), None, "{}", row.name);
            }
        }
    }

    /// Every known name with a distinct value, segments and tables with their padding zero.
    fn captured() -> Vec<Register> {
        REGISTERS
            .iter()
            .map(|row| {
                let n = u64::from(row.code);
                let value = match field_of(RegisterName(row.code)) {
                    Some(ModelField::Segment(_)) => segment_to(Segment {
                        base: n << 32,
                        limit: row.code + 1,
                        selector: 8,
                        attributes: SegmentAttributes::from_vmx(0xA09B),
                    }),
                    Some(ModelField::Idtr | ModelField::Gdtr) => table_to(TableRegister {
                        base: n << 40,
                        limit: 0xFFF,
                    }),
                    Some(_) => scalar(n + 1),
                    None => {
                        let mut v = [0xA5; 16];
                        v[..4].copy_from_slice(&row.code.to_le_bytes());
                        v
                    }
                };
                (RegisterName(row.code), value)
            })
            .collect()
    }

    #[test]
    fn import_then_export_returns_every_saved_register_unchanged() {
        let mut input = captured();
        input.push((RegisterName(0x0002_0000), [7; 16]));
        let vp = import(&input).unwrap();
        assert!(vp.kept.contains(&(RegisterName(0x0002_0000), [7; 16])));
        let out = export(&vp).unwrap();
        let mut back = out.registers.clone();
        for entry in &out.unexported {
            let name = name_of(ModelField::Msr(entry.index)).unwrap();
            back.push((name, scalar(entry.value)));
        }
        back.sort_by_key(|r| r.0);
        input.sort_by_key(|r| r.0);
        assert_eq!(back, input);
        // MTRRcap, PRED_CMD, SVERSION, EOM and VP_RUNTIME are not state to give a destination.
        let skipped: Vec<u32> = out.unexported.iter().map(|e| e.index).collect();
        assert_eq!(skipped, [0xFE, 0x49, 0x4000_0081, 0x4000_0084, 0x4000_0010]);
    }

    #[test]
    fn segment_layout_follows_the_header() {
        let mut v = [0; 16];
        v[..8].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
        v[8..].copy_from_slice(&[0xFF, 0xFF, 0x0F, 0, 0x10, 0, 0x9B, 0xA0]);
        let s = segment_from(&v).unwrap();
        assert_eq!(s.base, 0x1122_3344_5566_7788);
        assert_eq!((s.limit, s.selector), (0xF_FFFF, 0x10));
        assert!(s.attributes.present && s.attributes.long && s.attributes.granularity);
        assert_eq!(segment_to(s), v);
        v[15] |= 0x01;
        assert!(segment_from(&v).is_err());
    }

    #[test]
    fn partial_repeated_and_conflicting_input_is_refused() {
        let all = captured();
        let without_rip: Vec<_> = all.iter().copied().filter(|r| r.0.0 != 0x10).collect();
        assert!(import(&without_rip).is_err());
        let mut twice = all.clone();
        twice.push(all[0]);
        assert!(import(&twice).is_err());

        let mut vp = import(&all).unwrap();
        vp.msrs.push(msr::FS_BASE, vp.registers.fs.base);
        assert!(export(&vp).is_ok());
        vp.msrs.push(msr::GS_BASE, vp.registers.gs.base ^ 1);
        assert!(export(&vp).is_err());
    }
}
