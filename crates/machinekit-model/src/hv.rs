//! Partition-wide Hyper-V state: guest OS identity, hypercall page, reference TSC, privileges, CPUID leaves.
//!
//! Sources. `tlfs` is the Hyper-V Top Level Functional Specification as served by `primarysource` (`msdocs`);
//! `tlfs-6.0b` is Microsoft's 6.0b PDF, read from a local copy.
//!
//! - Guest OS identity and hypercall MSR: `msdocs:tlfs-hypercall-interface` §reporting-the-guest-os-identity and
//!   §establishing-the-hypercall-interface-x86x64.
//! - Reference TSC MSR and page: `msdocs:tlfs-timers` §partition-reference-time-enlightenment.
//! - CPUID leaves: `msdocs:tlfs-feature-discovery` §microsoft-hypervisor-cpuid-leaves; the `ECX` and `EDX` fields
//!   of leaf `0x40000002` are only in `tlfs-6.0b` §2.4.
//! - Privilege bits: `msdocs:tlfs-datatypes-hv_partition_privilege_mask`. The bit numbers are the positions of the
//!   C bit fields in declaration order, first field lowest (an assumption about the compiler's layout). The page's
//!   block lacks two semicolons and its table lists `PostMessages` twice; the block sums to 64 bits.

use machinekit_core::{Limits, Result};

use crate::msr::{self, MsrSet};
use crate::synic::{self, PAGE_LEN, PageRegister};

/// `EAX` of CPUID leaf `0x40000001` on a conforming hypervisor: `Hv#1`.
pub const HV1_SIGNATURE: u32 = 0x3123_7648;

/// `HV_X64_MSR_GUEST_OS_ID`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuestOsId(pub u64);

impl GuestOsId {
    /// Bit 63.
    #[must_use]
    pub const fn open_source(self) -> bool {
        self.0 >> 63 != 0
    }

    /// Bits 62:48 of a proprietary identity.
    #[must_use]
    pub const fn vendor(self) -> u16 {
        ((self.0 >> 48) & 0x7FFF) as u16
    }

    /// Bits 62:56 of an open-source identity.
    #[must_use]
    pub const fn os_type(self) -> u8 {
        self.0.to_le_bytes()[7] & 0x7F
    }

    /// Bits 15:0.
    #[must_use]
    pub const fn build(self) -> u16 {
        (self.0 & 0xFFFF) as u16
    }
}

/// `HV_X64_MSR_HYPERCALL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HypercallMsr(pub u64);

impl HypercallMsr {
    /// Bit 0.
    #[must_use]
    pub const fn enabled(self) -> bool {
        self.0 & 1 != 0
    }

    /// Bit 1: the register cannot change until reset.
    #[must_use]
    pub const fn locked(self) -> bool {
        self.0 & 2 != 0
    }

    /// Guest-physical address of the hypercall page, bits 63:12.
    #[must_use]
    pub const fn gpa(self) -> u64 {
        self.0 & !0xFFF
    }
}

/// The reference TSC page (`HV_REFERENCE_TSC_PAGE`), held as bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceTscPage(Box<[u8; PAGE_LEN]>);

impl ReferenceTscPage {
    /// Take exactly one page.
    ///
    /// # Errors
    ///
    /// [`machinekit_core::Error::Truncated`] if short, `Invalid` if long, `Limit` if `limits` do not allow a page.
    pub fn from_bytes(bytes: &[u8], limits: &Limits) -> Result<Self> {
        synic::page(bytes, limits, "reference tsc page").map(Self)
    }

    /// The page.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; PAGE_LEN] {
        &self.0
    }

    /// `TscSequence`; 0 means the page is not a usable time source.
    #[must_use]
    pub fn sequence(&self) -> u32 {
        u32::from_le_bytes(synic::le(&self.0, 0))
    }

    /// `TscScale`.
    #[must_use]
    pub fn scale(&self) -> u64 {
        u64::from_le_bytes(synic::le(&self.0, 8))
    }

    /// `TscOffset`.
    #[must_use]
    pub fn offset(&self) -> i64 {
        i64::from_le_bytes(synic::le(&self.0, 16))
    }

    /// Reference time in 100 ns units for a virtual TSC value: `((tsc * scale) >> 64) + offset`, wrapping.
    /// `None` when the sequence is 0.
    #[must_use]
    pub fn reference_time(&self, tsc: u64) -> Option<u64> {
        if self.sequence() == 0 {
            return None;
        }
        let scaled = (u128::from(tsc) * u128::from(self.scale())) >> 64;
        Some((scaled as u64).wrapping_add_signed(self.offset()))
    }
}

/// `HV_PARTITION_PRIVILEGE_MASK`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Privileges(pub u64);

impl Privileges {
    /// `HV_X64_MSR_VP_RUNTIME`.
    pub const VP_RUNTIME: u32 = 0;
    /// The reference counter MSR.
    pub const REFERENCE_COUNTER: u32 = 1;
    /// The `SynIC` MSRs.
    pub const SYNIC_REGS: u32 = 2;
    /// The synthetic timer MSRs.
    pub const SYNTHETIC_TIMER_REGS: u32 = 3;
    /// The `EOI`, `ICR` and `TPR` MSRs.
    pub const INTR_CTRL_REGS: u32 = 4;
    /// The guest OS identity and hypercall MSRs.
    pub const HYPERCALL_MSRS: u32 = 5;
    /// The VP index MSR.
    pub const VP_INDEX: u32 = 6;
    /// The reset MSR.
    pub const RESET_REG: u32 = 7;
    /// The statistics page MSRs.
    pub const STATS_REG: u32 = 8;
    /// The reference TSC page.
    pub const REFERENCE_TSC: u32 = 9;
    /// The guest idle MSR.
    pub const GUEST_IDLE_REG: u32 = 10;
    /// The TSC and APIC frequency MSRs.
    pub const FREQUENCY_REGS: u32 = 11;
    /// Reenlightenment controls.
    pub const REENLIGHTENMENT: u32 = 13;
    /// `HvCallPostMessage`.
    pub const POST_MESSAGES: u32 = 36;
    /// `HvCallSignalEvent`.
    pub const SIGNAL_EVENTS: u32 = 37;
    /// Virtual secure mode.
    pub const VSM: u32 = 48;
    /// `HvCallGetVpRegisters` and `HvCallSetVpRegisters`.
    pub const VP_REGISTERS: u32 = 49;
    /// The extended hypercall interface.
    pub const EXTENDED_HYPERCALLS: u32 = 52;
    /// `HvCallStartVirtualProcessor`.
    pub const START_VIRTUAL_PROCESSOR: u32 = 53;

    /// Whether bit `bit` is set; bits above 63 are not.
    #[must_use]
    pub const fn has(self, bit: u32) -> bool {
        bit < 64 && self.0 & (1 << bit) != 0
    }
}

/// The four registers of one CPUID leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuidRegs {
    /// `EAX`.
    pub eax: u32,
    /// `EBX`.
    pub ebx: u32,
    /// `ECX`.
    pub ecx: u32,
    /// `EDX`.
    pub edx: u32,
}

/// The hypervisor version of leaf `0x40000002`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HypervisorVersion {
    /// Major version.
    pub major: u16,
    /// Minor version.
    pub minor: u16,
    /// Build number.
    pub build: u32,
    /// Service pack.
    pub service_pack: u32,
    /// Service branch.
    pub service_branch: u8,
    /// Service number, 24 bits.
    pub service_number: u32,
}

/// The hypervisor CPUID leaves a guest was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HypervisorCpuid {
    /// Leaf `0x40000000`: maximum leaf and vendor signature.
    pub vendor: CpuidRegs,
    /// Leaf `0x40000001`: interface signature.
    pub interface: CpuidRegs,
    /// Leaf `0x40000002`: version.
    pub version: CpuidRegs,
    /// Leaf `0x40000003`: privileges and features.
    pub features: CpuidRegs,
    /// Leaf `0x40000004`: recommendations.
    pub recommendations: CpuidRegs,
}

impl HypervisorCpuid {
    /// The highest hypervisor leaf.
    #[must_use]
    pub const fn max_leaf(&self) -> u32 {
        self.vendor.eax
    }

    /// The twelve vendor signature bytes, `EBX`, `ECX`, `EDX`.
    #[must_use]
    pub fn vendor_id(&self) -> [u8; 12] {
        let mut out = [0; 12];
        let words = [self.vendor.ebx, self.vendor.ecx, self.vendor.edx];
        for (chunk, word) in out.chunks_exact_mut(4).zip(words) {
            chunk.copy_from_slice(&word.to_le_bytes());
        }
        out
    }

    /// Whether the interface signature is `Hv#1`.
    #[must_use]
    pub const fn is_hv1(&self) -> bool {
        self.interface.eax == HV1_SIGNATURE
    }

    /// The version leaf, taken apart. `None` unless [`Self::is_hv1`], as for [`Self::privileges`].
    #[must_use]
    pub const fn hypervisor_version(&self) -> Option<HypervisorVersion> {
        if !self.is_hv1() {
            return None;
        }
        let v = self.version;
        Some(HypervisorVersion {
            major: (v.ebx >> 16) as u16,
            minor: (v.ebx & 0xFFFF) as u16,
            build: v.eax,
            service_pack: v.ecx,
            service_branch: v.edx.to_le_bytes()[3],
            service_number: v.edx & 0x00FF_FFFF,
        })
    }

    /// The privilege mask: `EAX` is bits 31:0 and `EBX` bits 63:32. `None` unless [`Self::is_hv1`]: the interface
    /// signature decides what the leaves from `0x40000002` on mean (`msdocs:tlfs-feature-discovery`
    /// §hypervisor-vendor-neutral-interface-identification---0x40000001).
    #[must_use]
    pub fn privileges(&self) -> Option<Privileges> {
        self.is_hv1().then(|| {
            Privileges((u64::from(self.features.ebx) << 32) | u64::from(self.features.eax))
        })
    }
}

/// Something in a [`HvState`] that the specification does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HvProblem {
    /// The hypercall page is enabled while the guest OS identity is zero.
    HypercallWithoutGuestOsId,
    /// The reference TSC page is enabled without the privilege for it.
    ReferenceTscWithoutPrivilege,
}

/// The partition-wide state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HvState {
    /// The guest OS identity.
    pub guest_os_id: GuestOsId,
    /// The hypercall page MSR.
    pub hypercall: HypercallMsr,
    /// The reference TSC MSR.
    pub reference_tsc: PageRegister,
    /// The reference TSC page, if captured.
    pub reference_tsc_page: Option<ReferenceTscPage>,
    /// The CPUID leaves, if captured.
    pub cpuid: Option<HypervisorCpuid>,
}

impl HvState {
    /// The MSRs found in `msrs`; an absent one is zero.
    #[must_use]
    pub fn from_msrs(msrs: &MsrSet) -> Self {
        let get = |index| msrs.get(index).unwrap_or(0);
        Self {
            guest_os_id: GuestOsId(get(msr::HV_GUEST_OS_ID)),
            hypercall: HypercallMsr(get(msr::HV_HYPERCALL)),
            reference_tsc: PageRegister(get(msr::HV_REFERENCE_TSC)),
            reference_tsc_page: None,
            cpuid: None,
        }
    }

    /// Write the three MSRs at the end of `msrs`, the identity first: while it is zero the enable bit of the
    /// hypercall MSR stays zero (`msdocs:tlfs-hypercall-interface` §establishing-the-hypercall-interface-x86x64).
    pub fn store_msrs(&self, msrs: &mut MsrSet) {
        synic::store_in_order(
            msrs,
            &[
                (msr::HV_GUEST_OS_ID, self.guest_os_id.0),
                (msr::HV_HYPERCALL, self.hypercall.0),
                (msr::HV_REFERENCE_TSC, self.reference_tsc.0),
            ],
        );
    }

    /// Every inconsistency found.
    #[must_use]
    pub fn problems(&self) -> Vec<HvProblem> {
        let mut out = Vec::new();
        if self.hypercall.enabled() && self.guest_os_id.0 == 0 {
            out.push(HvProblem::HypercallWithoutGuestOsId);
        }
        let unprivileged = self
            .cpuid
            .and_then(|c| c.privileges())
            .is_some_and(|p| !p.has(Privileges::REFERENCE_TSC));
        if unprivileged && self.reference_tsc.enabled() {
            out.push(HvProblem::ReferenceTscWithoutPrivilege);
        }
        out
    }
}
