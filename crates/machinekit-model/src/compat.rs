//! Compatibility of a source guest with a target, as data: [`MATRIX`] lists the checks, [`check`] runs them.
//!
//! Both profiles are supplied by the caller. A refusal names the first blocker, in matrix order, and lists all of
//! them. A value the caller did not supply is a blocker, not a pass, and nothing is adjusted to make a target fit.
//! A clear result means "no blocker found among these checks", not "compatible".
//!
//! Sources, read through `primarysource`:
//!
//! - `msdocs:msvm-processorsettingdata` §properties: `LimitCPUID` lowers the CPU identifier;
//!   `LimitProcessorFeatures` limits the features the guest sees, which lets the VM move between hosts with
//!   different processors; migration between processor vendors is not supported.
//! - `msdocs:msvm-virtualsystemsettingdata` §properties: `Version` is "major.minor"; `VirtualSystemSubType`
//!   `SubType:1` is generation 1 and `SubType:2` generation 2.
//! - `msdocs:hyperv-generation`: a VM's generation cannot be changed after it is created.
//! - `sdm` §vol1.CPUID.00H and AMD PPR 57238 `CPUID_Fn00000000`: the vendor string is `EBX`, `EDX`, `ECX` of leaf 0.
//! - `linuxhv:vmbus§5`: class and instance GUIDs identify a device; a guest treats an offer after a rescind as a new
//!   device.
//! - `linuxhv:hibernation§5`: relids can differ at every boot; on resume from hibernation a Linux guest matches the
//!   offered primary channels to those it had and takes the new relids; it closes sub-channels before and opens new
//!   ones after. The v6.6 code matches by instance GUID (`linuxsrc:drivers/hv/channel_mgmt.c@ffc253263a13`
//!   §`find_primary_channel_by_offer`).
//!
//! Everything else a row requires is this crate's conservative choice and is marked in [`Row::unconfirmed`].
//!
//! Not checked: XSAVE area size, partition privileges, hypervisor interface and version, memory layout, APIC mode
//! and ids, open `VMBus` channels and their rings, storage, in-flight IO and time.

use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

/// A GUID as its sixteen bytes. Only equality and order are used, so the byte order is the caller's to keep.
pub type Guid = [u8; 16];

/// A processor vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    /// `GenuineIntel`.
    Intel,
    /// `AuthenticAMD`.
    Amd,
    /// Any other vendor string.
    Other([u8; 12]),
}

impl Vendor {
    /// The vendor that CPUID leaf 0 names.
    #[must_use]
    pub fn from_leaf0(ebx: u32, ecx: u32, edx: u32) -> Self {
        let mut text = [0; 12];
        for (chunk, register) in text.chunks_exact_mut(4).zip([ebx, edx, ecx]) {
            chunk.copy_from_slice(&register.to_le_bytes());
        }
        match &text {
            b"GenuineIntel" => Self::Intel,
            b"AuthenticAMD" => Self::Amd,
            _ => Self::Other(text),
        }
    }
}

/// The virtual machine generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Generation {
    /// `Microsoft:Hyper-V:SubType:1`.
    One,
    /// `Microsoft:Hyper-V:SubType:2`.
    Two,
}

/// A configuration version, "major.minor".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConfigVersion {
    /// Before the point.
    pub major: u16,
    /// After the point.
    pub minor: u16,
}

/// One CPUID result as the guest sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuidLeaf {
    /// `EAX` on input.
    pub leaf: u32,
    /// `ECX` on input; 0 for a leaf without sub-leaves.
    pub subleaf: u32,
    /// `EAX`, `EBX`, `ECX`, `EDX` on output.
    pub registers: [u32; 4],
}

/// The two processor limit settings of `Msvm_ProcessorSettingData`. `None` is "not known".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessorLimits {
    /// `LimitProcessorFeatures`.
    pub limit_processor_features: Option<bool>,
    /// `LimitCPUID`.
    pub limit_cpuid: Option<bool>,
}

/// A device, by kind and instance.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Device {
    /// What it is, in the caller's vocabulary.
    pub kind: String,
    /// Which one.
    pub id: String,
}

/// One `VMBus` channel offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    /// The channel's relid.
    pub relid: u32,
    /// Interface type GUID.
    pub interface: Guid,
    /// Interface instance GUID.
    pub instance: Guid,
    /// 0 for a primary channel. A sub-channel has its primary's GUIDs and an index of its own
    /// ([`vmbus`](crate::vmbus) gives the sources).
    pub subchannel_index: u16,
}

/// What the guest has seen on the source. `None` is "not known"; an empty set is "none".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceProfile {
    /// The host processor's vendor.
    pub vendor: Option<Vendor>,
    /// The host processor's own `CPUID.01H:EAX`, not the value presented to the guest.
    pub host_signature: Option<u32>,
    /// The VM generation.
    pub generation: Option<Generation>,
    /// The VM configuration version.
    pub version: Option<ConfigVersion>,
    /// The VM's limit settings.
    pub limits: ProcessorLimits,
    /// Every CPUID result the guest can read.
    pub cpuid: Option<Vec<CpuidLeaf>>,
    /// Synthetic processor features presented to the guest.
    pub synthetic_features: Option<BTreeSet<String>>,
    /// Devices the guest has.
    pub devices: Option<BTreeSet<Device>>,
    /// Channels offered to the guest.
    pub offers: Option<Vec<Offer>>,
}

/// What the target would give this guest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TargetProfile {
    /// The host processor's vendor.
    pub vendor: Option<Vendor>,
    /// The host processor's own `CPUID.01H:EAX`.
    pub host_signature: Option<u32>,
    /// The generation of the VM that would receive the state.
    pub generation: Option<Generation>,
    /// Every configuration version the target runs. A list, not a maximum.
    pub supported_versions: Option<BTreeSet<ConfigVersion>>,
    /// The receiving VM's limit settings.
    pub limits: ProcessorLimits,
    /// Every CPUID result the target would present.
    pub cpuid: Option<Vec<CpuidLeaf>>,
    /// Synthetic processor features the target can present.
    pub synthetic_features: Option<BTreeSet<String>>,
    /// Devices the target implements for this VM.
    pub devices: Option<BTreeSet<Device>>,
    /// Channels the target would offer.
    pub offers: Option<Vec<Offer>>,
    /// Instances the target will rescind and offer again, or newly offer, with the guest told. Excuses a changed
    /// relid or an added channel only, never a missing channel or a changed interface. It covers the instance's
    /// sub-channels too. A running Linux guest removes a rescinded device and sets the new offer up from nothing
    /// (`linuxhv:vmbus§5`), so nothing here says that the device's state survives.
    pub reoffered: BTreeSet<Guid>,
}

/// One comparison axis, in the order blockers are reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Check {
    /// Processor vendor.
    Vendor,
    /// VM generation.
    Generation,
    /// Configuration version.
    Version,
    /// Processor limit settings.
    ProcessorLimits,
    /// Guest-visible CPUID.
    Cpuid,
    /// Synthetic processor features.
    SyntheticFeatures,
    /// Devices.
    Devices,
    /// `VMBus` offers.
    Vmbus,
}

/// A row of the matrix.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    /// The comparison.
    pub check: Check,
    /// What it requires.
    pub requires: &'static str,
    /// The `primarysource` pages behind it.
    pub cites: &'static [&'static str],
    /// The part of the requirement no page read states.
    pub unconfirmed: Option<&'static str>,
}

const PROCESSOR: &str = "msdocs:msvm-processorsettingdata";
const SETTINGS: &str = "msdocs:msvm-virtualsystemsettingdata";

/// Every check [`check`] runs.
pub const MATRIX: &[Row] = &[
    Row {
        check: Check::Vendor,
        requires: "the same processor vendor, agreeing with CPUID leaf 0",
        cites: &[PROCESSOR, "sdm§vol1.CPUID.00H"],
        unconfirmed: None,
    },
    Row {
        check: Check::Generation,
        requires: "the same generation",
        cites: &[SETTINGS, "msdocs:hyperv-generation"],
        unconfirmed: None,
    },
    Row {
        check: Check::Version,
        requires: "the source's configuration version is one the target lists",
        cites: &[SETTINGS],
        unconfirmed: Some("which versions a host runs, and what it does with another"),
    },
    Row {
        check: Check::ProcessorLimits,
        requires: "the same limit settings; different host processors only with LimitProcessorFeatures",
        cites: &[PROCESSOR],
        unconfirmed: Some(
            "that a changed setting, or a different processor without the limit, prevents the move; \
             comparing processors by CPUID.01H:EAX",
        ),
    },
    Row {
        check: Check::Cpuid,
        requires: "every leaf identical, an absent leaf counting as all zero",
        cites: &[],
        unconfirmed: Some("that every difference matters to a guest"),
    },
    Row {
        check: Check::SyntheticFeatures,
        requires: "the target presents every feature the source did",
        cites: &[],
        unconfirmed: Some("the whole rule"),
    },
    Row {
        check: Check::Devices,
        requires: "the target implements every device the source had",
        cites: &[],
        unconfirmed: Some("the whole rule"),
    },
    Row {
        check: Check::Vmbus,
        requires: "the same channels, by instance and sub-channel index, with the same interface and relid, unless \
                   declared re-offered; every sub-channel with its primary",
        cites: &["linuxhv:vmbus§5", "linuxhv:hibernation§5"],
        unconfirmed: Some(
            "that a difference prevents the move, and that a driver keeps its state across a rescind and re-offer",
        ),
    },
];

/// Which profile a blocker is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The source.
    Source,
    /// The target.
    Target,
}

/// A reason to refuse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocker {
    /// A value the check needs was not supplied.
    Unknown {
        /// The check that could not run.
        check: Check,
        /// The profile that lacks the value.
        side: Side,
        /// The missing value.
        what: &'static str,
    },
    /// The vendors differ.
    Vendor {
        /// Source.
        source: Vendor,
        /// Target.
        target: Vendor,
    },
    /// A profile's vendor is not the one its CPUID leaf 0 names.
    VendorContradiction(Side),
    /// The generations differ.
    Generation {
        /// Source.
        source: Generation,
        /// Target.
        target: Generation,
    },
    /// The target does not list the source's version.
    Version(ConfigVersion),
    /// A limit setting differs.
    LimitSetting {
        /// The property name.
        setting: &'static str,
        /// The source's value; the target has the other.
        source: bool,
    },
    /// The host processors differ and `LimitProcessorFeatures` is not on at both ends.
    ProcessorWithoutLimit {
        /// Source `CPUID.01H:EAX`.
        source: u32,
        /// Target `CPUID.01H:EAX`.
        target: u32,
    },
    /// A profile lists a leaf twice.
    DuplicateLeaf {
        /// The profile.
        side: Side,
        /// The leaf.
        leaf: u32,
        /// The sub-leaf.
        subleaf: u32,
    },
    /// A leaf reads differently.
    Cpuid {
        /// The leaf.
        leaf: u32,
        /// The sub-leaf.
        subleaf: u32,
        /// Source registers; `None` when absent.
        source: Option<[u32; 4]>,
        /// Target registers; `None` when absent.
        target: Option<[u32; 4]>,
    },
    /// A synthetic feature the target lacks.
    SyntheticFeature(String),
    /// A device the target lacks.
    Device(Device),
    /// A profile offers a relid, or an instance and sub-channel index, twice.
    DuplicateOffer {
        /// The profile.
        side: Side,
        /// The second offer of the pair.
        offer: Offer,
    },
    /// A profile offers a sub-channel without the primary channel of its interface and instance.
    SubchannelWithoutPrimary {
        /// The profile.
        side: Side,
        /// The sub-channel.
        offer: Offer,
    },
    /// The target does not offer this channel.
    OfferMissing(Offer),
    /// The target offers a channel the source did not.
    OfferAdded(Offer),
    /// The same channel with another interface type.
    OfferInterface {
        /// The instance.
        instance: Guid,
        /// The sub-channel index.
        subchannel_index: u16,
    },
    /// The same channel with another relid.
    Relid {
        /// The instance.
        instance: Guid,
        /// The sub-channel index.
        subchannel_index: u16,
        /// Source relid.
        source: u32,
        /// Target relid.
        target: u32,
    },
}

impl Blocker {
    /// The matrix row that raised it.
    #[must_use]
    pub fn check(&self) -> Check {
        match self {
            Self::Unknown { check, .. } => *check,
            Self::Vendor { .. } | Self::VendorContradiction(_) => Check::Vendor,
            Self::Generation { .. } => Check::Generation,
            Self::Version(_) => Check::Version,
            Self::LimitSetting { .. } | Self::ProcessorWithoutLimit { .. } => {
                Check::ProcessorLimits
            }
            Self::DuplicateLeaf { .. } | Self::Cpuid { .. } => Check::Cpuid,
            Self::SyntheticFeature(_) => Check::SyntheticFeatures,
            Self::Device(_) => Check::Devices,
            Self::DuplicateOffer { .. }
            | Self::SubchannelWithoutPrimary { .. }
            | Self::OfferMissing(_)
            | Self::OfferAdded(_)
            | Self::OfferInterface { .. }
            | Self::Relid { .. } => Check::Vmbus,
        }
    }
}

/// A channel change the caller declared the guest will be told about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reoffer {
    /// The instance.
    pub instance: Guid,
    /// The sub-channel index.
    pub subchannel_index: u16,
    /// The relid before; `None` for an added channel.
    pub source: Option<u32>,
    /// The relid after.
    pub target: u32,
}

/// No blocker was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clear {
    /// The checks that ran.
    pub checks: Vec<Check>,
    /// Changes that were accepted because the caller declared them.
    pub reoffered: Vec<Reoffer>,
}

/// The move is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    first: Blocker,
    rest: Vec<Blocker>,
}

impl Refusal {
    /// The first blocker in matrix order.
    #[must_use]
    pub fn first(&self) -> &Blocker {
        &self.first
    }

    /// Every blocker, the first included.
    pub fn blockers(&self) -> impl Iterator<Item = &Blocker> {
        core::iter::once(&self.first).chain(&self.rest)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "refused: {:?}", self.first)?;
        write!(f, "\n{} blocker(s):", 1 + self.rest.len())?;
        for blocker in self.blockers() {
            write!(f, "\n  {:?}: {blocker:?}", blocker.check())?;
        }
        Ok(())
    }
}

impl std::error::Error for Refusal {}

/// Runs every row of [`MATRIX`].
///
/// # Errors
///
/// A [`Refusal`] listing every blocker.
pub fn check(source: &SourceProfile, target: &TargetProfile) -> Result<Clear, Refusal> {
    let mut run = Run {
        check: Check::Vendor,
        blockers: Vec::new(),
        reoffered: Vec::new(),
    };
    for row in MATRIX {
        run.check = row.check;
        match row.check {
            Check::Vendor => run.vendor(source, target),
            Check::Generation => run.generation(source, target),
            Check::Version => run.version(source, target),
            Check::ProcessorLimits => run.limits(source, target),
            Check::Cpuid => run.cpuid(source, target),
            Check::SyntheticFeatures => run.subset(
                source.synthetic_features.as_ref(),
                target.synthetic_features.as_ref(),
                "synthetic_features",
                Blocker::SyntheticFeature,
            ),
            Check::Devices => run.subset(
                source.devices.as_ref(),
                target.devices.as_ref(),
                "devices",
                Blocker::Device,
            ),
            Check::Vmbus => run.vmbus(source, target),
        }
    }
    let mut blockers = run.blockers.into_iter();
    match blockers.next() {
        Some(first) => Err(Refusal {
            first,
            rest: blockers.collect(),
        }),
        None => Ok(Clear {
            checks: MATRIX.iter().map(|row| row.check).collect(),
            reoffered: run.reoffered,
        }),
    }
}

struct Run {
    check: Check,
    blockers: Vec<Blocker>,
    reoffered: Vec<Reoffer>,
}

impl Run {
    fn push(&mut self, blocker: Blocker) {
        self.blockers.push(blocker);
    }

    /// Both values, or a blocker for each that is missing.
    fn both<A, B>(
        &mut self,
        source: Option<A>,
        target: Option<B>,
        what: &'static str,
    ) -> Option<(A, B)> {
        let check = self.check;
        for (missing, side) in [
            (source.is_none(), Side::Source),
            (target.is_none(), Side::Target),
        ] {
            if missing {
                self.push(Blocker::Unknown { check, side, what });
            }
        }
        source.zip(target)
    }

    fn vendor(&mut self, source: &SourceProfile, target: &TargetProfile) {
        if let Some((ours, theirs)) = self.both(source.vendor, target.vendor, "vendor") {
            if ours != theirs {
                self.push(Blocker::Vendor {
                    source: ours,
                    target: theirs,
                });
            }
        }
        for (side, vendor, cpuid) in [
            (Side::Source, source.vendor, &source.cpuid),
            (Side::Target, target.vendor, &target.cpuid),
        ] {
            let contradicted = cpuid
                .iter()
                .flatten()
                .filter(|l| l.leaf == 0 && l.subleaf == 0)
                .map(|l| Vendor::from_leaf0(l.registers[1], l.registers[2], l.registers[3]))
                .any(|named| vendor.is_some_and(|v| v != named));
            if contradicted {
                self.push(Blocker::VendorContradiction(side));
            }
        }
    }

    fn generation(&mut self, source: &SourceProfile, target: &TargetProfile) {
        let found = self.both(source.generation, target.generation, "generation");
        if let Some((source, target)) = found.filter(|(a, b)| a != b) {
            self.push(Blocker::Generation { source, target });
        }
    }

    fn version(&mut self, source: &SourceProfile, target: &TargetProfile) {
        let supported = target.supported_versions.as_ref();
        let found = self.both(source.version, supported, "version");
        if let Some((version, _)) = found.filter(|(v, list)| !list.contains(v)) {
            self.push(Blocker::Version(version));
        }
    }

    fn limits(&mut self, source: &SourceProfile, target: &TargetProfile) {
        let (ours, theirs) = (source.limits, target.limits);
        for (setting, ours, theirs) in [
            (
                "LimitProcessorFeatures",
                ours.limit_processor_features,
                theirs.limit_processor_features,
            ),
            ("LimitCPUID", ours.limit_cpuid, theirs.limit_cpuid),
        ] {
            let found = self.both(ours, theirs, setting);
            if let Some((ours, _)) = found.filter(|(a, b)| a != b) {
                self.push(Blocker::LimitSetting {
                    setting,
                    source: ours,
                });
            }
        }
        // With the limit on at both ends the host processors may differ; CPUID is still compared.
        if ours.limit_processor_features == Some(true)
            && theirs.limit_processor_features == Some(true)
        {
            return;
        }
        let found = self.both(
            source.host_signature,
            target.host_signature,
            "host_signature",
        );
        if let Some((source, target)) = found.filter(|(a, b)| a != b) {
            self.push(Blocker::ProcessorWithoutLimit { source, target });
        }
    }

    fn leaves(&mut self, list: &[CpuidLeaf], side: Side) -> BTreeMap<(u32, u32), [u32; 4]> {
        let mut map = BTreeMap::new();
        for &CpuidLeaf {
            leaf,
            subleaf,
            registers,
        } in list
        {
            if map.insert((leaf, subleaf), registers).is_some() {
                self.push(Blocker::DuplicateLeaf {
                    side,
                    leaf,
                    subleaf,
                });
            }
        }
        map
    }

    fn cpuid(&mut self, source: &SourceProfile, target: &TargetProfile) {
        // A processor always answers leaf 0, so an empty list is one nobody collected.
        let ours = source.cpuid.as_deref().filter(|l| !l.is_empty());
        let theirs = target.cpuid.as_deref().filter(|l| !l.is_empty());
        let Some((ours, theirs)) = self.both(ours, theirs, "cpuid") else {
            return;
        };
        let ours = self.leaves(ours, Side::Source);
        let theirs = self.leaves(theirs, Side::Target);
        let keys: BTreeSet<_> = ours.keys().chain(theirs.keys()).copied().collect();
        for key @ (leaf, subleaf) in keys {
            let (source, target) = (ours.get(&key).copied(), theirs.get(&key).copied());
            if source.unwrap_or_default() != target.unwrap_or_default() {
                self.push(Blocker::Cpuid {
                    leaf,
                    subleaf,
                    source,
                    target,
                });
            }
        }
    }

    fn subset<T: Ord + Clone>(
        &mut self,
        source: Option<&BTreeSet<T>>,
        target: Option<&BTreeSet<T>>,
        what: &'static str,
        blocker: fn(T) -> Blocker,
    ) {
        if let Some((source, target)) = self.both(source, target, what) {
            for item in source.difference(target) {
                self.push(blocker(item.clone()));
            }
        }
    }

    fn offers(&mut self, list: &[Offer], side: Side) -> BTreeMap<(Guid, u16), Offer> {
        let mut map = BTreeMap::new();
        let mut relids = BTreeSet::new();
        for &offer in list {
            let new_relid = relids.insert(offer.relid);
            let key = (offer.instance, offer.subchannel_index);
            if map.insert(key, offer).is_some() || !new_relid {
                self.push(Blocker::DuplicateOffer { side, offer });
            }
        }
        let primaries: BTreeSet<_> = list
            .iter()
            .filter(|o| o.subchannel_index == 0)
            .map(|o| (o.interface, o.instance))
            .collect();
        for &offer in list {
            if offer.subchannel_index != 0
                && !primaries.contains(&(offer.interface, offer.instance))
            {
                self.push(Blocker::SubchannelWithoutPrimary { side, offer });
            }
        }
        map
    }

    fn vmbus(&mut self, source: &SourceProfile, target: &TargetProfile) {
        let Some((ours, theirs)) =
            self.both(source.offers.as_deref(), target.offers.as_deref(), "offers")
        else {
            return;
        };
        let ours = self.offers(ours, Side::Source);
        let theirs = self.offers(theirs, Side::Target);
        for (&key @ (instance, subchannel_index), &offer) in &ours {
            let Some(other) = theirs.get(&key) else {
                self.push(Blocker::OfferMissing(offer));
                continue;
            };
            if other.interface != offer.interface {
                self.push(Blocker::OfferInterface {
                    instance,
                    subchannel_index,
                });
            }
            if other.relid == offer.relid {
                continue;
            }
            if target.reoffered.contains(&instance) {
                self.reoffered.push(Reoffer {
                    instance,
                    subchannel_index,
                    source: Some(offer.relid),
                    target: other.relid,
                });
            } else {
                self.push(Blocker::Relid {
                    instance,
                    subchannel_index,
                    source: offer.relid,
                    target: other.relid,
                });
            }
        }
        for (&key @ (instance, subchannel_index), &offer) in &theirs {
            if ours.contains_key(&key) {
                continue;
            }
            if target.reoffered.contains(&instance) {
                self.reoffered.push(Reoffer {
                    instance,
                    subchannel_index,
                    source: None,
                    target: offer.relid,
                });
            } else {
                self.push(Blocker::OfferAdded(offer));
            }
        }
    }
}
