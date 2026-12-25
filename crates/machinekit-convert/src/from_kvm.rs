//! KVM structures to the neutral model, by `machinekit_kvm::map`, with its account.

use machinekit_core::{Error, Limits, Result};
use machinekit_kvm::map::Vcpu;
use machinekit_kvm::{Cpuid, CpuidEntry, Gap, GapKind, Irqchip, IrqchipBody, PitState, Xcr};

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
    let count = vcpus.len() as u64;
    if count > limits.max_count {
        return Err(Error::Limit {
            limit: "max_count",
            value: count,
            max: limits.max_count,
        });
    }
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
        unused_xcrs(state, at, account)?;
        if let Some(cpuid) = cpuid {
            read_cpuid(cpuid, at, account)?;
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
    Ok(machine)
}

/// The reader reports the slots in use; a slot past `nr_xcrs` that is not zero is reported here.
fn unused_xcrs(state: &Vcpu, at: At, account: &mut Account) -> Result<()> {
    let Some(x) = &state.xcrs else {
        return Ok(());
    };
    for (i, slot) in (0..).zip(&x.xcrs) {
        let Xcr {
            xcr,
            reserved,
            value,
        } = *slot;
        if i >= x.nr_xcrs && (xcr != 0 || reserved != 0 || value != 0) {
            let mut bytes = words(&[xcr, reserved]);
            bytes.extend(value.to_le_bytes());
            extra(account, at, "xcrs.unused_slot", i, &bytes)?;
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
