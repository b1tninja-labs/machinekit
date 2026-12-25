//! The account of what a conversion did not carry.

use machinekit_core::{Budget, Limits, Result};

/// Which half of the conversion an entry belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Reading the source into the neutral model.
    Source,
    /// Writing the neutral model for the target.
    Target,
}

/// Where an entry applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// The machine as a whole.
    Machine,
    /// One virtual processor, by index.
    Vp(u32),
}

/// What an entry is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// A field, by name. From the source stage it is the source reader's name (`machinekit_kvm::Gap::field`); from
    /// the target stage a model register: `gpr` (index: encoding number), `rip`, `segment.base` and the other
    /// segment parts (index: `es cs ss ds fs gs ldtr tr`), `table.base` and `table.limit` (index: `gdtr idtr`),
    /// `cr` and `dr` (index: number), `rflags`, `dr6`, `dr7`, `efer`.
    Field {
        /// The name.
        name: &'static str,
        /// The array position, 0 otherwise.
        index: u32,
    },
    /// An entry of the MSR set, by MSR number.
    Msr(u32),
    /// A whole virtual processor.
    VirtualProcessor,
    /// The register file.
    Registers,
    /// The local APIC page.
    Lapic,
    /// The XSAVE area.
    Xsave,
    /// A state blob, by `mkstate` blob kind.
    Blob(u32),
    /// An opaque `mkstate` section, by id.
    Section(u32),
    /// The container minor version.
    MinorVersion,
    /// The I/O APIC.
    IoApic,
    /// The first 8259A.
    PicMaster,
    /// The second 8259A.
    PicSlave,
    /// The 8254.
    Pit,
    /// RTC and CMOS.
    Rtc,
    /// A WHP register with no model field, by `WHV_REGISTER_NAME` code.
    WhpRegister(u32),
    /// A WHP state blob, by `WHV_VIRTUAL_PROCESSOR_STATE_TYPE` code.
    WhpState(u32),
    /// A WHP partition property, by `WHV_PARTITION_PROPERTY_CODE`.
    WhpProperty(u32),
    /// A guest-physical memory range, by its first address.
    MemoryRange(u64),
}

/// Why it is in the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossKind {
    /// Not carried: there is no place for it.
    NoHome,
    /// Not carried: there is a place, and no layout for it is established.
    NoLayout,
    /// Not carried, or carried changed: the value does not fit the place.
    DoesNotFit,
    /// Not carried: a destination is not given this (`machinekit_model::msr::MsrInfo::saved`, or an unlisted MSR).
    NotState,
    /// Not carried: it disagrees with another value.
    Conflict,
    /// Written, and on a documented or assumed behaviour the destination will not keep it.
    NotPreserved,
    /// Carried, inside another field.
    Folded,
    /// Carried, on a reading no source confirms.
    Assumed,
    /// The source does not supply it; the field holds a default, or the part is absent.
    NotSupplied,
}

impl LossKind {
    /// Whether a value of the input is missing or changed in what was written.
    #[must_use]
    pub const fn is_loss(self) -> bool {
        !matches!(self, Self::Folded | Self::Assumed | Self::NotSupplied)
    }
}

/// One entry of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loss {
    /// Which half.
    pub stage: Stage,
    /// Where.
    pub at: At,
    /// What.
    pub item: Item,
    /// Why.
    pub kind: LossKind,
    /// The value, little-endian. Empty for a structured part, which [`crate::Conversion::machine`] or the source
    /// the caller holds still has, and for [`LossKind::NotSupplied`].
    pub bytes: Vec<u8>,
}

/// The account of one conversion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Entries, the source stage first.
    pub entries: Vec<Loss>,
    /// Assumptions about a family that apply to the whole conversion.
    pub assumptions: Vec<&'static str>,
}

impl Report {
    /// The entries for which something of the input is missing or changed.
    pub fn lost(&self) -> impl Iterator<Item = &Loss> {
        self.entries.iter().filter(|e| e.kind.is_loss())
    }
}

/// A report being written, under the limits.
pub(crate) struct Account {
    budget: Budget,
    report: Report,
}

impl Account {
    pub(crate) fn new(limits: &Limits) -> Self {
        Self {
            budget: Budget::new(limits),
            report: Report::default(),
        }
    }

    pub(crate) fn add(
        &mut self,
        stage: Stage,
        at: At,
        item: Item,
        kind: LossKind,
        bytes: &[u8],
    ) -> Result<()> {
        // Twice, for the growth of the vector.
        self.budget.charge_items::<Loss>(2)?;
        let mut copy = self.budget.vec::<u8>(bytes.len() as u64)?;
        copy.extend_from_slice(bytes);
        self.report.entries.push(Loss {
            stage,
            at,
            item,
            kind,
            bytes: copy,
        });
        Ok(())
    }

    pub(crate) fn target(
        &mut self,
        at: At,
        item: Item,
        kind: LossKind,
        bytes: &[u8],
    ) -> Result<()> {
        self.add(Stage::Target, at, item, kind, bytes)
    }

    #[cfg(feature = "whp")]
    pub(crate) fn assume(&mut self, assumption: &'static str) {
        if !self.report.assumptions.contains(&assumption) {
            self.report.assumptions.push(assumption);
        }
    }

    pub(crate) fn finish(self) -> Report {
        self.report
    }
}
