//! Conversion of virtual machine state between families, through the neutral model.
//!
//! [`convert`] takes a [`Source`] to the [`Machine`] of the neutral model and that to a [`Target`]. Whatever the
//! machine or the target cannot hold is an entry of the [`Report`]; nothing is left out without one. No layout is
//! defined here: state is read by the family crates and written by `machinekit_model::codec` (`mkstate`) and by
//! `machinekit_whp::regmap` (WHP register values).
//!
//! | Source | Feature | Read by |
//! |---|---|---|
//! | [`Source::Machine`] (`mkstate`, or values built by the caller) | none | [`Machine::from_mkstate`] |
//! | `Source::Whp` | `whp` | the caller, into `machinekit_whp::plan::ImportSource` |
//! | `Source::Kvm` | `kvm` | the caller, into `KvmSource` with the `machinekit_kvm` decoders |
//!
//! | Target | Feature | Written |
//! |---|---|---|
//! | [`Target::Mkstate`] | none | registers, MSRs, APIC page, XSAVE bytes, blobs (`SynIC` pages included) and opaque sections |
//! | [`Target::Whp`] | `whp` | register values to set, per processor; no state blob, property or memory |
//! | [`Target::Kvm`], [`Target::Xen`], [`Target::Qemu`], [`Target::HypervVmrs`] | | unsupported: no writer exists |

mod admit;
#[cfg(feature = "kvm")]
mod from_kvm;
mod report;
#[cfg(feature = "whp")]
mod whp;

use std::fmt;

use machinekit_core::{Error, Limits, Result};
use machinekit_model::chipset::{IoApic, Pic, PitChannel, Rtc};
use machinekit_model::codec::{MachineState, VpState};

#[cfg(feature = "kvm")]
pub use from_kvm::{KvmSource, KvmVcpu};
use report::Account;
pub use report::{At, Item, Loss, LossKind, Report, Stage};
#[cfg(feature = "whp")]
pub use whp::WhpVp;

/// One machine in the neutral model: what `mkstate` stores, and the chipset parts it has no section for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    /// Virtual processors in ascending index order, and opaque sections.
    pub state: MachineState,
    /// The I/O APIC.
    pub ioapic: Option<IoApic>,
    /// The first 8259A.
    pub pic_master: Option<Pic>,
    /// The second 8259A.
    pub pic_slave: Option<Pic>,
    /// The 8254 counters.
    pub pit: Option<[PitChannel; 3]>,
    /// RTC and CMOS.
    pub rtc: Option<Rtc>,
}

impl Machine {
    /// Reads an `mkstate` file.
    ///
    /// # Errors
    ///
    /// As [`MachineState::from_bytes`].
    pub fn from_mkstate(input: &[u8], limits: &Limits) -> Result<Self> {
        Ok(Self {
            state: MachineState::from_bytes(input, limits)?,
            ..Self::default()
        })
    }
}

/// Where the state comes from.
#[derive(Debug, Clone)]
pub enum Source {
    /// Already in the neutral model.
    Machine(Box<Machine>),
    /// WHP partition state.
    #[cfg(feature = "whp")]
    Whp(Box<machinekit_whp::plan::ImportSource>),
    /// KVM structures.
    #[cfg(feature = "kvm")]
    Kvm(Box<KvmSource>),
}

/// What to convert to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The `mkstate` container.
    Mkstate,
    /// WHP register values.
    Whp,
    /// KVM structures. No writer exists.
    Kvm,
    /// Xen HVM save records. No writer exists.
    Xen,
    /// A QEMU migration stream. No writer exists.
    Qemu,
    /// A Hyper-V saved state file. No writer exists.
    HypervVmrs,
}

impl Target {
    /// Why nothing can be written for this target in this build, or `None` if something can.
    #[must_use]
    pub fn unsupported(self) -> Option<&'static str> {
        match self {
            Self::Mkstate => None,
            Self::Whp if cfg!(feature = "whp") => None,
            Self::Whp => Some("the whp feature is not compiled in"),
            Self::Kvm => Some("the kvm family has readers only"),
            Self::Xen => Some("there is no xen family"),
            Self::Qemu => Some("there is no qemu family"),
            Self::HypervVmrs => Some("no saved state layout is established"),
        }
    }
}

/// What was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// An `mkstate` file.
    Mkstate(Vec<u8>),
    /// Registers to set, per virtual processor.
    #[cfg(feature = "whp")]
    Whp(Vec<WhpVp>),
}

/// The result of a conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversion {
    /// What was written.
    pub output: Output,
    /// The machine in the neutral model, including what the target does not hold.
    pub machine: Machine,
    /// What was not carried, or carried on an assumption.
    pub report: Report,
}

/// Why there is no conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// Nothing can be written for the target. Nothing was converted.
    Unsupported {
        /// The target.
        target: Target,
        /// Why.
        reason: &'static str,
    },
    /// The input is inconsistent, or a limit was exceeded.
    Input(Error),
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { target, reason } => {
                write!(f, "conversion to {target:?} is unsupported: {reason}")
            }
            Self::Input(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ConvertError {}

impl From<Error> for ConvertError {
    fn from(e: Error) -> Self {
        Self::Input(e)
    }
}

#[cfg(any(feature = "whp", feature = "kvm"))]
fn invalid(field: &'static str, reason: &'static str) -> Error {
    Error::Invalid {
        field,
        offset: 0,
        reason,
    }
}

/// Refuses processor indices that are not unique and ascending.
fn check_vps(vps: &[VpState]) -> Result<()> {
    if vps.windows(2).any(|w| w[0].index >= w[1].index) {
        return Err(Error::Invalid {
            field: "virtual processor",
            offset: 0,
            reason: "not ascending or repeated",
        });
    }
    Ok(())
}

/// Converts `source` to `target`.
///
/// `limits` are applied to the whole input before any of it is converted: `max_count` to every list, `max_alloc` to
/// every list and byte string, and `max_total_alloc` to their sum over all processors.
///
/// # Errors
///
/// [`ConvertError::Unsupported`] before anything is read if the target has no writer. [`ConvertError::Input`] for
/// a limit, a repeated processor or chip, or state the target writer refuses.
pub fn convert(
    source: &Source,
    target: Target,
    limits: &Limits,
) -> std::result::Result<Conversion, ConvertError> {
    let unsupported = |reason| ConvertError::Unsupported { target, reason };
    if let Some(reason) = target.unsupported() {
        return Err(unsupported(reason));
    }
    admit::admit(source, limits)?;
    let mut account = Account::new(limits);
    let machine = match source {
        Source::Machine(m) => (**m).clone(),
        #[cfg(feature = "whp")]
        Source::Whp(s) => whp::read(s, limits, &mut account)?,
        #[cfg(feature = "kvm")]
        Source::Kvm(s) => from_kvm::read(s, limits, &mut account)?,
    };
    check_vps(&machine.state.vps)?;
    let output = match target {
        Target::Mkstate => Output::Mkstate(write_mkstate(&machine, limits, &mut account)?),
        #[cfg(feature = "whp")]
        Target::Whp => Output::Whp(whp::write(&machine, limits, &mut account)?),
        // Refused above; an arm is still needed.
        _ => return Err(unsupported("no writer")),
    };
    Ok(Conversion {
        output,
        machine,
        report: account.finish(),
    })
}

fn write_mkstate(machine: &Machine, limits: &Limits, account: &mut Account) -> Result<Vec<u8>> {
    // Exhaustive, so that a new field cannot be left out without a decision.
    let Machine {
        state,
        ioapic,
        pic_master,
        pic_slave,
        pit,
        rtc,
    } = machine;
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
    let mut out = state.clone();
    let mut empty = Vec::new();
    out.vps.retain(|vp| {
        let keep = vp.registers.is_some()
            || vp.msrs.is_some()
            || vp.lapic.is_some()
            || vp.xsave.is_some()
            || !vp.blobs.is_empty();
        if !keep {
            empty.push(vp.index);
        }
        keep
    });
    for index in empty {
        account.target(At::Vp(index), Item::VirtualProcessor, LossKind::NoHome, &[])?;
    }
    out.to_bytes(limits)
}
