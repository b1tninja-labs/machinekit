//! KVM structures to the neutral model, by `machinekit_kvm::map`, with its account.

use machinekit_core::{Limits, Result};
use machinekit_kvm::map::Vcpu;
use machinekit_kvm::{Cpuid, CpuidEntry, Gap, GapKind, Irqchip, IrqchipBody, PitState};

use crate::report::{Account, At, Item, LossKind, Stage};
use crate::{Machine, invalid};

/// One vCPU of a KVM source.
#[derive(Debug, Clone, Default)]
pub struct KvmVcpu {
    /// Virtual processor index.
    pub index: u32,
    /// The structures read.
    pub state: Vcpu,
    /// `KVM_GET_CPUID2`. The model holds no CPUID results, so every entry is reported.
    pub cpuid: Option<Cpuid>,
}

/// The KVM structures of one VM.
#[derive(Debug, Clone, Default)]
pub struct KvmSource {
    /// The vCPUs, in any order.
    pub vcpus: Vec<KvmVcpu>,
    /// `KVM_GET_IRQCHIP` results, at most one per chip.
    pub irqchips: Vec<Irqchip>,
    /// `KVM_GET_PIT` or `KVM_GET_PIT2`.
    pub pit: Option<PitState>,
}

fn kind(kind: GapKind) -> LossKind {
    match kind {
        GapKind::NoHome => LossKind::NoHome,
        GapKind::DoesNotFit => LossKind::DoesNotFit,
        GapKind::Assumed => LossKind::Assumed,
        GapKind::NotSupplied => LossKind::NotSupplied,
        GapKind::Conflict => LossKind::Conflict,
    }
}

/// Takes over the reader's account. `chip` replaces the index where the reader's is always 0.
fn gaps(account: &mut Account, at: At, gaps: &[Gap], chip: Option<u32>) -> Result<()> {
    for gap in gaps {
        let item = Item::Field {
            name: gap.field,
            index: chip.unwrap_or(gap.index),
        };
        account.add(Stage::Source, at, item, kind(gap.kind), &gap.value)?;
    }
    Ok(())
}

fn extra(
    account: &mut Account,
    at: At,
    name: &'static str,
    index: u32,
    bytes: &[u8],
) -> Result<()> {
    let item = Item::Field { name, index };
    account.add(Stage::Source, at, item, LossKind::NoHome, bytes)
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub(crate) fn read(source: &KvmSource, limits: &Limits, account: &mut Account) -> Result<Machine> {
    // Exhaustive, so that a new field cannot be left out without a decision.
    let KvmSource {
        vcpus,
        irqchips,
        pit,
    } = source;
    let mut order: Vec<&KvmVcpu> = vcpus.iter().collect();
    order.sort_by_key(|v| v.index);
    if order.windows(2).any(|w| w[0].index == w[1].index) {
        return Err(invalid("virtual processor", "appears twice"));
    }

    let mut machine = Machine::default();
    for vcpu in order {
        let KvmVcpu {
            index,
            state,
            cpuid,
        } = vcpu;
        let at = At::Vp(*index);
        let mapped = state.to_model(*index, limits)?;
        gaps(account, at, &mapped.gaps, None)?;
        absent_structures(state, at, account)?;
        if let Some(cpuid) = cpuid {
            read_cpuid(cpuid, at, account)?;
        } else {
            absent(account, at, "cpuid")?;
        }
        machine.state.vps.push(mapped.vp);
    }

    for irqchip in irqchips {
        let Irqchip { pad, chip, tail } = irqchip;
        let (id, repeated, mapped) = match chip {
            IrqchipBody::PicMaster(state) => {
                let (pic, found) = state.to_model();
                (0, machine.pic_master.replace(pic).is_some(), found)
            }
            IrqchipBody::PicSlave(state) => {
                let (pic, found) = state.to_model();
                (1, machine.pic_slave.replace(pic).is_some(), found)
            }
            IrqchipBody::Ioapic(state) => {
                let (ioapic, found) = state.to_model();
                (2, machine.ioapic.replace(ioapic).is_some(), found)
            }
        };
        if repeated {
            return Err(invalid("irqchip", "a chip appears twice"));
        }
        // The reader's PIC entries do not say which PIC. There is one I/O APIC, so its entries keep their index.
        gaps(account, At::Machine, &mapped, (id < 2).then_some(id))?;
        if *pad != 0 {
            extra(account, At::Machine, "irqchip.pad", id, &pad.to_le_bytes())?;
        }
        if tail.iter().any(|&b| b != 0) {
            extra(account, At::Machine, "irqchip.tail", id, tail)?;
        }
    }
    if let Some(pit) = pit {
        let (channels, found) = pit.to_model();
        machine.pit = Some(channels);
        gaps(account, At::Machine, &found, None)?;
    }
    for (item, present) in [
        (Item::PicMaster, machine.pic_master.is_some()),
        (Item::PicSlave, machine.pic_slave.is_some()),
        (Item::IoApic, machine.ioapic.is_some()),
        (Item::Pit, machine.pit.is_some()),
    ] {
        if !present {
            account.add(Stage::Source, At::Machine, item, LossKind::NotSupplied, &[])?;
        }
    }
    Ok(machine)
}

fn absent(account: &mut Account, at: At, name: &'static str) -> Result<()> {
    let item = Item::Field { name, index: 0 };
    account.add(Stage::Source, at, item, LossKind::NotSupplied, &[])
}

/// The reader maps what it is given; which structures were not given is said here, one entry each.
fn absent_structures(state: &Vcpu, at: At, account: &mut Account) -> Result<()> {
    // Exhaustive, so that a new structure cannot be left out without a decision.
    let Vcpu {
        regs,
        sregs,
        sregs2,
        debugregs,
        msrs,
        lapic,
        xsave,
        xcrs,
        fpu,
        events,
        mp_state,
    } = state;
    let no_sregs = sregs.is_none() && sregs2.is_none();
    for (name, missing) in [
        // With special registers and no general ones the reader says so itself.
        ("regs", regs.is_none() && no_sregs),
        ("sregs", no_sregs),
        // With a register file the reader says so itself.
        (
            "debugregs",
            debugregs.is_none() && (regs.is_none() || no_sregs),
        ),
        ("msrs", msrs.is_none()),
        ("lapic", lapic.is_none()),
        ("xsave", xsave.is_none()),
        ("xcrs", xcrs.is_none()),
        ("fpu", fpu.is_none()),
        ("events", events.is_none()),
        ("mp_state", mp_state.is_none()),
    ] {
        if missing {
            absent(account, at, name)?;
        }
    }
    Ok(())
}

fn read_cpuid(cpuid: &Cpuid, at: At, account: &mut Account) -> Result<()> {
    let Cpuid { padding, entries } = cpuid;
    if *padding != 0 {
        extra(account, at, "cpuid.padding", 0, &padding.to_le_bytes())?;
    }
    for (i, entry) in (0..).zip(entries) {
        let CpuidEntry {
            function,
            index,
            flags,
            eax,
            ebx,
            ecx,
            edx,
            padding: [p0, p1, p2],
        } = *entry;
        let bytes = words(&[function, index, flags, eax, ebx, ecx, edx, p0, p1, p2]);
        extra(account, at, "cpuid", i, &bytes)?;
    }
    Ok(())
}
