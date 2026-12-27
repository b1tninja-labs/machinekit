//! The limits, applied to a whole source before any of it is converted.
//!
//! The readers further on make a budget per structure or per processor, so this is where the sum is bounded.

use machinekit_core::{Budget, Error, Limits, Result};
use machinekit_model::codec::{Blob, OpaqueSection, VpState};
use machinekit_model::msr::MsrValue;

use crate::{Machine, Source};

struct Total(Budget);

impl Total {
    /// A list of `count` values of `T`.
    fn list<T>(&mut self, count: usize) -> Result<()> {
        let count = count as u64;
        let max = self.0.limits().max_count;
        if count > max {
            return Err(Error::Limit {
                limit: "max_count",
                value: count,
                max,
            });
        }
        self.0.charge_items::<T>(count)
    }

    /// A byte string: not a collection, so `max_count` does not apply.
    fn bytes(&mut self, len: usize) -> Result<()> {
        self.0.charge(len as u64)
    }

    fn machine(&mut self, machine: &Machine) -> Result<()> {
        let state = &machine.state;
        self.list::<VpState>(state.vps.len())?;
        for vp in &state.vps {
            if let Some(set) = &vp.msrs {
                self.list::<MsrValue>(set.entries().len())?;
            }
            if let Some(page) = &vp.lapic {
                self.bytes(page.as_bytes().len())?;
            }
            if let Some(area) = &vp.xsave {
                self.bytes(area.len())?;
            }
            self.list::<Blob>(vp.blobs.len())?;
            for blob in &vp.blobs {
                self.bytes(blob.bytes.len())?;
            }
        }
        self.list::<OpaqueSection>(state.sections.len())?;
        for section in &state.sections {
            self.bytes(section.body.len())?;
        }
        Ok(())
    }

    #[cfg(feature = "whp")]
    fn whp(&mut self, source: &machinekit_whp::plan::ImportSource) -> Result<()> {
        use machinekit_whp::plan::{GpaRange, VpImport};
        use machinekit_whp::props::CpuidResult;
        use machinekit_whp::regmap::Register;

        let properties = &source.properties;
        for banks in [
            &properties.processor_features,
            &properties.synthetic_features,
        ]
        .into_iter()
        .flatten()
        {
            self.list::<u64>(banks.len())?;
        }
        self.list::<CpuidResult>(properties.cpuid_results.len())?;
        for list in [&properties.other, &source.late_properties] {
            self.list::<(u32, Vec<u8>)>(list.len())?;
            for (_, value) in list {
                self.bytes(value.len())?;
            }
        }
        self.list::<GpaRange>(source.memory.len())?;
        self.list::<VpImport>(source.vps.len())?;
        for vp in &source.vps {
            self.list::<MsrValue>(vp.registers.msrs.entries().len())?;
            self.list::<Register>(vp.registers.kept.len())?;
            self.list::<(u32, Vec<u8>)>(vp.states.len())?;
            for (_, blob) in &vp.states {
                self.bytes(blob.len())?;
            }
        }
        Ok(())
    }

    #[cfg(feature = "kvm")]
    fn kvm(&mut self, source: &crate::KvmSource) -> Result<()> {
        use machinekit_kvm::{CpuidEntry, Irqchip, MsrEntry};

        self.list::<crate::KvmVcpu>(source.vcpus.len())?;
        for vcpu in &source.vcpus {
            if let Some(msrs) = &vcpu.state.msrs {
                self.list::<MsrEntry>(msrs.entries.len())?;
            }
            if let Some(xsave) = &vcpu.state.xsave {
                self.bytes(xsave.bytes.len())?;
            }
            if let Some(cpuid) = &vcpu.cpuid {
                self.list::<CpuidEntry>(cpuid.entries.len())?;
            }
        }
        self.list::<Irqchip>(source.irqchips.len())?;
        for chip in &source.irqchips {
            self.bytes(chip.tail.len())?;
        }
        Ok(())
    }
}

pub(crate) fn admit(source: &Source, limits: &Limits) -> Result<()> {
    let mut total = Total(Budget::new(limits));
    match source {
        Source::Machine(machine) => total.machine(machine),
        #[cfg(feature = "whp")]
        Source::Whp(source) => total.whp(source),
        #[cfg(feature = "kvm")]
        Source::Kvm(source) => total.kvm(source),
    }
}
