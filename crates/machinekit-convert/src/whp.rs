//! WHP partition state to the neutral model, and the model to WHP register values.
//!
//! Registers go through `machinekit_whp::regmap`. No page states the layout of a state blob
//! (`machinekit_whp::statetypes`), so no blob is read or written here: the APIC page and the XSAVE area of the model
//! are not turned into `InterruptControllerState2` or `XsaveState`, nor back.

use machinekit_core::{Limits, Result};
use machinekit_model::codec::{MachineState, VpState};
use machinekit_model::msr::{self, MsrSet, MsrValue};
use machinekit_model::regs::{Registers, Segment, SegmentAttributes, TableRegister};
use machinekit_whp::plan::{GpaRange, ImportSource, VpImport};
use machinekit_whp::props::{CpuidResult, PartitionProperties, code};
use machinekit_whp::regmap::{self, Register, VpRegisters};

use crate::report::{Account, At, Item, LossKind, Stage};
use crate::{Machine, invalid};

const TSC_ADJUST: u32 = 0x3B;
const TSC_DEADLINE: u32 = 0x6E0;

const NAMES: &str =
    "a WHP register holds the MSR or model field of the same name (inferred; no page states it)";
const ORDER: &str = "WHP applies the registers of one set call in array order (no page states it)";

/// The registers to set on one virtual processor, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhpVp {
    /// Virtual processor index.
    pub index: u32,
    /// Names and values for `WHvSetVirtualProcessorRegisters`.
    pub registers: Vec<Register>,
}

fn le(words: &[u64]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

pub(crate) fn read(source: &ImportSource, account: &mut Account) -> Result<Machine> {
    // Exhaustive, so that a new field cannot be left out without a decision.
    let ImportSource {
        properties,
        late_properties,
        vps,
        memory,
    } = source;
    account.assume(NAMES);
    read_properties(properties, vps.len(), account)?;
    for (property, value) in late_properties {
        no_home(account, At::Machine, Item::WhpProperty(*property), value)?;
    }
    for &GpaRange { gpa, size, flags } in memory {
        let bytes = le(&[gpa, size, u64::from(flags)]);
        no_home(account, At::Machine, Item::MemoryRange(gpa), &bytes)?;
    }

    let mut order: Vec<&VpImport> = vps.iter().collect();
    order.sort_by_key(|vp| vp.index);
    if order.windows(2).any(|w| w[0].index == w[1].index) {
        return Err(invalid("virtual processor", "appears twice"));
    }
    let mut state = MachineState::default();
    for vp in order {
        let VpImport {
            index,
            registers: split,
            states,
        } = vp;
        let VpRegisters {
            registers,
            msrs,
            kept,
        } = split;
        let at = At::Vp(*index);
        for (name, value) in kept {
            no_home(account, at, Item::WhpRegister(name.0), value)?;
        }
        for (kind, blob) in states {
            let item = Item::WhpState(kind.code());
            account.add(Stage::Source, at, item, LossKind::NoLayout, blob)?;
        }
        state.vps.push(VpState {
            index: *index,
            registers: Some(registers.clone()),
            msrs: (!msrs.entries().is_empty()).then(|| msrs.clone()),
            ..VpState::default()
        });
    }
    Ok(Machine {
        state,
        ..Machine::default()
    })
}

fn no_home(account: &mut Account, at: At, item: Item, bytes: &[u8]) -> Result<()> {
    account.add(Stage::Source, at, item, LossKind::NoHome, bytes)
}

/// The model has no place for partition properties.
fn read_properties(
    properties: &PartitionProperties,
    vps: usize,
    account: &mut Account,
) -> Result<()> {
    let PartitionProperties {
        processor_count,
        processor_features,
        xsave_features,
        synthetic_features,
        apic_mode,
        cpuid_results,
        other,
    } = properties;
    let mut put = |property, kind, bytes: &[u8]| {
        let item = Item::WhpProperty(property);
        account.add(Stage::Source, At::Machine, item, kind, bytes)
    };
    if let Some(count) = *processor_count {
        // The number of processors says the same when they agree.
        let kind = if u64::from(count) == vps as u64 {
            LossKind::Folded
        } else {
            LossKind::NoHome
        };
        put(code::PROCESSOR_COUNT, kind, &count.to_le_bytes())?;
    }
    if let Some(banks) = processor_features {
        put(code::PROCESSOR_FEATURES_BANKS, LossKind::NoHome, &le(banks))?;
    }
    if let Some(features) = *xsave_features {
        let bytes = features.to_le_bytes();
        put(code::PROCESSOR_XSAVE_FEATURES, LossKind::NoHome, &bytes)?;
    }
    if let Some(banks) = synthetic_features {
        put(code::SYNTHETIC_FEATURES_BANKS, LossKind::NoHome, &le(banks))?;
    }
    if apic_mode.is_some() {
        put(code::LOCAL_APIC_EMULATION_MODE, LossKind::NoHome, &[])?;
    }
    for result in cpuid_results {
        let CpuidResult {
            function,
            reserved: [r0, r1, r2],
            eax,
            ebx,
            ecx,
            edx,
        } = *result;
        let bytes: Vec<u8> = [function, r0, r1, r2, eax, ebx, ecx, edx]
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect();
        put(code::CPUID_RESULT_LIST, LossKind::NoHome, &bytes)?;
    }
    for (property, value) in other {
        put(*property, LossKind::NoHome, value)?;
    }
    Ok(())
}

pub(crate) fn write(
    machine: &Machine,
    limits: &Limits,
    account: &mut Account,
) -> Result<Vec<WhpVp>> {
    let Machine {
        state,
        ioapic,
        pic_master,
        pic_slave,
        pit,
        rtc,
    } = machine;
    let MachineState {
        minor,
        vps,
        sections,
    } = state;
    for (item, present) in [
        (Item::IoApic, ioapic.is_some()),
        (Item::PicMaster, pic_master.is_some()),
        (Item::PicSlave, pic_slave.is_some()),
        (Item::Pit, pit.is_some()),
        (Item::Rtc, rtc.is_some()),
    ] {
        if present {
            account.target(At::Machine, item, LossKind::NoHome, &[])?;
        }
    }
    if *minor != 0 {
        let bytes = minor.to_le_bytes();
        account.target(At::Machine, Item::MinorVersion, LossKind::NoHome, &bytes)?;
    }
    for section in sections {
        let item = Item::Section(section.id);
        account.target(At::Machine, item, LossKind::NoHome, &section.body)?;
    }

    let mut out = Vec::new();
    for vp in vps {
        let VpState {
            index,
            registers,
            msrs,
            lapic,
            xsave,
            blobs,
        } = vp;
        let at = At::Vp(*index);
        if let Some(page) = lapic {
            account.target(at, Item::Lapic, LossKind::NoLayout, page.as_bytes())?;
        }
        if let Some(area) = xsave {
            account.target(at, Item::Xsave, LossKind::NoLayout, area)?;
        }
        for blob in blobs {
            account.target(at, Item::Blob(blob.kind), LossKind::NoHome, &blob.bytes)?;
        }
        let entries = msrs.as_ref().map_or(&[][..], MsrSet::entries);
        let Some(registers) = registers else {
            // A register file or nothing: MSRs alone would leave a processor half set.
            account.target(at, Item::Registers, LossKind::NotSupplied, &[])?;
            for entry in entries {
                let bytes = entry.value.to_le_bytes();
                account.target(at, Item::Msr(entry.index), LossKind::NoHome, &bytes)?;
            }
            if lapic.is_none() && xsave.is_none() && blobs.is_empty() && entries.is_empty() {
                account.target(at, Item::VirtualProcessor, LossKind::NoHome, &[])?;
            }
            continue;
        };
        out.push(WhpVp {
            index: *index,
            registers: write_vp(at, registers, entries, limits, account)?,
        });
    }
    if !out.is_empty() {
        account.assume(NAMES);
        account.assume(ORDER);
    }
    Ok(out)
}

fn write_vp(
    at: At,
    registers: &Registers,
    entries: &[MsrValue],
    limits: &Limits,
    account: &mut Account,
) -> Result<Vec<Register>> {
    // The entries the register file also holds are settled here; the exporter refuses a disagreement.
    let mut set = MsrSet::new();
    for entry in entries {
        let held = match entry.index {
            msr::EFER => Some(registers.efer),
            msr::FS_BASE => Some(registers.fs.base),
            msr::GS_BASE => Some(registers.gs.base),
            _ => None,
        };
        match held {
            None => set.push(entry.index, entry.value),
            Some(value) => {
                let kind = if value == entry.value {
                    LossKind::Folded
                } else {
                    LossKind::Conflict
                };
                let bytes = entry.value.to_le_bytes();
                account.target(at, Item::Msr(entry.index), kind, &bytes)?;
            }
        }
    }
    let export = regmap::export(&VpRegisters {
        registers: registers.clone(),
        msrs: set.clone(),
        kept: Vec::new(),
    })?;

    for entry in &export.unexported {
        let saved = msr::info(entry.index).is_some_and(|i| i.saved);
        let kind = if !saved {
            LossKind::NotState
        } else if set.get(entry.index) != Some(entry.value) {
            // A later entry for an index that was written with another value.
            LossKind::Conflict
        } else {
            LossKind::NoHome
        };
        let bytes = entry.value.to_le_bytes();
        account.target(at, Item::Msr(entry.index), kind, &bytes)?;
    }

    // Read the values back, so that whatever a WHP register cannot hold is seen without a list of cases.
    let back = regmap::import_bounded(&export.registers, limits)?;
    differences(at, registers, &back.registers, account)?;

    let written = |index| back.msrs.get(index);
    if let (Some(adjust), Some(_)) = (written(TSC_ADJUST), written(msr::TSC)) {
        // The exporter sets the adjust value first; the TSC write then moves it.
        let bytes = adjust.to_le_bytes();
        account.target(at, Item::Msr(TSC_ADJUST), LossKind::NotPreserved, &bytes)?;
    }
    if let Some(deadline) = written(TSC_DEADLINE).filter(|&d| d != 0) {
        // The write is ignored unless the APIC timer is in deadline mode, and no APIC state is written.
        let bytes = deadline.to_le_bytes();
        account.target(at, Item::Msr(TSC_DEADLINE), LossKind::NotPreserved, &bytes)?;
    }
    Ok(export.registers)
}

/// Accounts for every part of `a` that `b` does not hold.
fn differences(at: At, a: &Registers, b: &Registers, account: &mut Account) -> Result<()> {
    let Registers {
        gpr,
        rip,
        rflags,
        es,
        cs,
        ss,
        ds,
        fs,
        gs,
        ldtr,
        tr,
        gdtr,
        idtr,
        cr0,
        cr2,
        cr3,
        cr4,
        cr8,
        dr,
        dr6,
        dr7,
        efer,
    } = a;
    let mut check = |name, index, x, y| check(account, at, (name, index), x, y);
    for (i, (&x, &y)) in (0..).zip(gpr.iter().zip(&b.gpr)) {
        check("gpr", i, x, y)?;
    }
    for (i, (&x, &y)) in (0..).zip(dr.iter().zip(&b.dr)) {
        check("dr", i, x, y)?;
    }
    for (name, index, x, y) in [
        ("rip", 0, *rip, b.rip),
        ("rflags", 0, *rflags, b.rflags),
        ("cr", 0, *cr0, b.cr0),
        ("cr", 2, *cr2, b.cr2),
        ("cr", 3, *cr3, b.cr3),
        ("cr", 4, *cr4, b.cr4),
        ("cr", 8, *cr8, b.cr8),
        ("dr6", 0, *dr6, b.dr6),
        ("dr7", 0, *dr7, b.dr7),
        ("efer", 0, *efer, b.efer),
    ] {
        check(name, index, x, y)?;
    }
    for (i, (x, y)) in (0..).zip([(gdtr, &b.gdtr), (idtr, &b.idtr)]) {
        let TableRegister { base, limit } = *x;
        check("table.base", i, base, y.base)?;
        check("table.limit", i, limit.into(), y.limit.into())?;
    }
    let segments: [(&Segment, &Segment); 8] = [
        (es, &b.es),
        (cs, &b.cs),
        (ss, &b.ss),
        (ds, &b.ds),
        (fs, &b.fs),
        (gs, &b.gs),
        (ldtr, &b.ldtr),
        (tr, &b.tr),
    ];
    for (i, (x, y)) in (0..).zip(segments) {
        segment_differences(at, i, x, y, account)?;
    }
    Ok(())
}

fn check(
    account: &mut Account,
    at: At,
    (name, index): (&'static str, u32),
    a: u64,
    b: u64,
) -> Result<()> {
    if a == b {
        return Ok(());
    }
    let item = Item::Field { name, index };
    account.target(at, item, LossKind::DoesNotFit, &a.to_le_bytes())
}

fn segment_differences(
    at: At,
    i: u32,
    x: &Segment,
    y: &Segment,
    account: &mut Account,
) -> Result<()> {
    let Segment {
        selector,
        base,
        limit,
        attributes,
    } = *x;
    let SegmentAttributes {
        kind,
        code_or_data,
        dpl,
        present,
        avl,
        long,
        db,
        granularity,
        unusable,
    } = attributes;
    let z = y.attributes;
    for (name, x, y) in [
        ("segment.selector", selector.into(), y.selector.into()),
        ("segment.base", base, y.base),
        ("segment.limit", limit.into(), y.limit.into()),
        ("segment.type", kind.into(), z.kind.into()),
        ("segment.s", code_or_data.into(), z.code_or_data.into()),
        ("segment.dpl", dpl.into(), z.dpl.into()),
        ("segment.present", present.into(), z.present.into()),
        ("segment.avl", avl.into(), z.avl.into()),
        ("segment.l", long.into(), z.long.into()),
        ("segment.db", db.into(), z.db.into()),
        ("segment.g", granularity.into(), z.granularity.into()),
        ("segment.unusable", unusable.into(), z.unusable.into()),
    ] {
        check(account, at, (name, i), x, y)?;
    }
    Ok(())
}
