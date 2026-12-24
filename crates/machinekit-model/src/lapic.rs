//! The local APIC register page (xAPIC, the 4 KiB space at the APIC base).
//!
//! Sources, read in `primarysource`:
//!
//! - Intel SDM 325462 Table 13-1, in the pages of §vol3.13.4 (offsets), §vol3.13.5.1 (LVT, timer mode bits
//!   18:17), §vol3.13.5.4 and §vol3.13.5.4.1 (timer, divide values, TSC-deadline), §vol3.13.8.3.1 (PPR),
//!   §vol3.13.8.4 (IRR, ISR, TMR).
//! - AMD APM 24593 §vol2.16.3.2 to §vol2.16.3.4 (offsets, ID, version), §vol2.16.4 (LVT bit fields, divide
//!   register), §vol2.16.4.7 (spurious vector register), §vol2.16.5 (ICR bit fields).
//!
//! This is the architectural page. The layout of the WHP `InterruptControllerState2` blob is **unconfirmed**
//! (`docs/notes-whp-state.md`, G1), and so is whether it equals this page. x2APIC widens the ID and the ICR
//! destination; that form is not modelled here.

use machinekit_core::{Error, Limits, Result};

/// Length of the register space.
pub const PAGE_LEN: usize = 4096;

/// Register offsets. Every register is a 32-bit word on a 16-byte boundary.
pub mod offset {
    /// APIC ID.
    pub const ID: usize = 0x20;
    /// Version.
    pub const VERSION: usize = 0x30;
    /// Task priority.
    pub const TPR: usize = 0x80;
    /// Arbitration priority.
    pub const APR: usize = 0x90;
    /// Processor priority.
    pub const PPR: usize = 0xA0;
    /// Logical destination.
    pub const LDR: usize = 0xD0;
    /// Destination format.
    pub const DFR: usize = 0xE0;
    /// Spurious interrupt vector.
    pub const SVR: usize = 0xF0;
    /// First of eight in-service registers.
    pub const ISR: usize = 0x100;
    /// First of eight trigger-mode registers.
    pub const TMR: usize = 0x180;
    /// First of eight interrupt-request registers.
    pub const IRR: usize = 0x200;
    /// Error status.
    pub const ESR: usize = 0x280;
    /// Corrected machine check LVT (Intel).
    pub const LVT_CMCI: usize = 0x2F0;
    /// Interrupt command, bits 31:0.
    pub const ICR_LOW: usize = 0x300;
    /// Interrupt command, bits 63:32.
    pub const ICR_HIGH: usize = 0x310;
    /// Timer LVT.
    pub const LVT_TIMER: usize = 0x320;
    /// Thermal LVT.
    pub const LVT_THERMAL: usize = 0x330;
    /// Performance counter LVT.
    pub const LVT_PERF: usize = 0x340;
    /// `LINT0` LVT.
    pub const LVT_LINT0: usize = 0x350;
    /// `LINT1` LVT.
    pub const LVT_LINT1: usize = 0x360;
    /// Error LVT.
    pub const LVT_ERROR: usize = 0x370;
    /// Timer initial count.
    pub const TIMER_INITIAL: usize = 0x380;
    /// Timer current count.
    pub const TIMER_CURRENT: usize = 0x390;
    /// Timer divide configuration.
    pub const TIMER_DIVIDE: usize = 0x3E0;
}

/// One of the three 256-bit vector registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bank {
    /// In service.
    Isr,
    /// Trigger mode (set: level).
    Tmr,
    /// Requested.
    Irr,
}

impl Bank {
    const fn base(self) -> usize {
        match self {
            Self::Isr => offset::ISR,
            Self::Tmr => offset::TMR,
            Self::Irr => offset::IRR,
        }
    }
}

/// The local vector table entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LvtKind {
    /// Corrected machine check.
    Cmci,
    /// APIC timer.
    Timer,
    /// Thermal sensor.
    Thermal,
    /// Performance counters.
    Performance,
    /// `LINT0` pin.
    Lint0,
    /// `LINT1` pin.
    Lint1,
    /// APIC error.
    Error,
}

impl LvtKind {
    /// Offset of the register.
    #[must_use]
    pub const fn offset(self) -> usize {
        match self {
            Self::Cmci => offset::LVT_CMCI,
            Self::Timer => offset::LVT_TIMER,
            Self::Thermal => offset::LVT_THERMAL,
            Self::Performance => offset::LVT_PERF,
            Self::Lint0 => offset::LVT_LINT0,
            Self::Lint1 => offset::LVT_LINT1,
            Self::Error => offset::LVT_ERROR,
        }
    }
}

/// A local vector table register. Which fields exist depends on the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lvt(pub u32);

impl Lvt {
    /// Bits 7:0.
    #[must_use]
    pub const fn vector(self) -> u8 {
        self.0.to_le_bytes()[0]
    }

    /// Bits 10:8.
    #[must_use]
    pub const fn delivery_mode(self) -> u8 {
        self.0.to_le_bytes()[1] & 7
    }

    /// Bit 12, send pending.
    #[must_use]
    pub const fn delivery_pending(self) -> bool {
        self.0 & (1 << 12) != 0
    }

    /// Bit 14, `LINT` only.
    #[must_use]
    pub const fn remote_irr(self) -> bool {
        self.0 & (1 << 14) != 0
    }

    /// Bit 15, `LINT` only.
    #[must_use]
    pub const fn level_triggered(self) -> bool {
        self.0 & (1 << 15) != 0
    }

    /// Bit 16.
    #[must_use]
    pub const fn masked(self) -> bool {
        self.0 & (1 << 16) != 0
    }

    /// Bits 18:17, timer entry only: 0 one-shot, 1 periodic, 2 TSC-deadline, 3 reserved.
    #[must_use]
    pub const fn timer_mode(self) -> u8 {
        (self.0.to_le_bytes()[2] >> 1) & 3
    }
}

/// The 64-bit interrupt command register, xAPIC form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icr(pub u64);

impl Icr {
    /// Bits 7:0.
    #[must_use]
    pub const fn vector(self) -> u8 {
        self.0.to_le_bytes()[0]
    }

    /// Bits 10:8.
    #[must_use]
    pub const fn message_type(self) -> u8 {
        self.0.to_le_bytes()[1] & 7
    }

    /// Bit 11.
    #[must_use]
    pub const fn logical_destination(self) -> bool {
        self.0 & (1 << 11) != 0
    }

    /// Bit 12.
    #[must_use]
    pub const fn delivery_pending(self) -> bool {
        self.0 & (1 << 12) != 0
    }

    /// Bit 14.
    #[must_use]
    pub const fn level_assert(self) -> bool {
        self.0 & (1 << 14) != 0
    }

    /// Bit 15.
    #[must_use]
    pub const fn level_triggered(self) -> bool {
        self.0 & (1 << 15) != 0
    }

    /// Bits 19:18.
    #[must_use]
    pub const fn shorthand(self) -> u8 {
        (self.0.to_le_bytes()[2] >> 2) & 3
    }

    /// Bits 63:56.
    #[must_use]
    pub const fn destination(self) -> u8 {
        self.0.to_le_bytes()[7]
    }
}

/// The register page, held as bytes so that nothing unmodelled is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LapicPage {
    page: Box<[u8; PAGE_LEN]>,
}

impl Default for LapicPage {
    /// An all-zero page. This is not the reset state.
    fn default() -> Self {
        Self {
            page: Box::new([0; PAGE_LEN]),
        }
    }
}

impl LapicPage {
    /// Take exactly one page of register bytes.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`] if short, [`Error::Invalid`] if long, [`Error::Limit`] if `limits` do not allow
    /// 4096 bytes.
    pub fn from_bytes(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let Ok(array) = <&[u8; PAGE_LEN]>::try_from(bytes) else {
            return Err(if bytes.len() < PAGE_LEN {
                Error::Truncated {
                    field: "apic page",
                    offset: 0,
                    need: PAGE_LEN as u64,
                    have: bytes.len() as u64,
                }
            } else {
                Error::Invalid {
                    field: "apic page",
                    offset: PAGE_LEN as u64,
                    reason: "longer than one page",
                }
            });
        };
        for (limit, max) in [
            ("max_input", limits.max_input),
            ("max_alloc", limits.max_alloc),
        ] {
            if PAGE_LEN as u64 > max {
                return Err(Error::Limit {
                    limit,
                    value: PAGE_LEN as u64,
                    max,
                });
            }
        }
        Ok(Self {
            page: Box::new(*array),
        })
    }

    /// The page.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; PAGE_LEN] {
        &self.page
    }

    /// The register at `offset`; `None` unless it is 16-byte aligned and inside the page.
    #[must_use]
    pub fn reg(&self, offset: usize) -> Option<u32> {
        if offset % 16 != 0 {
            return None;
        }
        let bytes = self.page.get(offset..offset.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }

    /// Store a register, read-only ones included (this is saved state, not the MMIO interface). `false` if
    /// `offset` names no register slot.
    pub fn set_reg(&mut self, offset: usize, value: u32) -> bool {
        if offset % 16 != 0 {
            return false;
        }
        let Some(slot) = offset
            .checked_add(4)
            .and_then(|end| self.page.get_mut(offset..end))
        else {
            return false;
        };
        slot.copy_from_slice(&value.to_le_bytes());
        true
    }

    fn at(&self, offset: usize) -> u32 {
        // Callers pass the aligned constants of `offset`.
        self.reg(offset).unwrap_or_default()
    }

    /// APIC ID, bits 31:24.
    #[must_use]
    pub fn id(&self) -> u8 {
        self.at(offset::ID).to_le_bytes()[3]
    }

    /// Version number, bits 7:0.
    #[must_use]
    pub fn version(&self) -> u8 {
        self.at(offset::VERSION).to_le_bytes()[0]
    }

    /// Number of LVT entries minus one, bits 23:16.
    #[must_use]
    pub fn max_lvt_entry(&self) -> u8 {
        self.at(offset::VERSION).to_le_bytes()[2]
    }

    /// Spurious vector, `SVR` bits 7:0.
    #[must_use]
    pub fn spurious_vector(&self) -> u8 {
        self.at(offset::SVR).to_le_bytes()[0]
    }

    /// `SVR` bit 8.
    #[must_use]
    pub fn software_enabled(&self) -> bool {
        self.at(offset::SVR) & (1 << 8) != 0
    }

    /// Task priority, bits 7:0.
    #[must_use]
    pub fn tpr(&self) -> u8 {
        self.at(offset::TPR).to_le_bytes()[0]
    }

    /// Processor priority, bits 7:0.
    #[must_use]
    pub fn ppr(&self) -> u8 {
        self.at(offset::PPR).to_le_bytes()[0]
    }

    /// Whether PPR is a value the architecture allows for this TPR and ISR. When the two classes are equal the
    /// sub-class is model-specific (the TPR's or zero).
    #[must_use]
    pub fn ppr_is_consistent(&self) -> bool {
        let tpr = self.tpr();
        let isr = self.highest(Bank::Isr).unwrap_or(0) & 0xF0;
        let class = tpr & 0xF0;
        let ppr = self.ppr();
        match class.cmp(&isr) {
            std::cmp::Ordering::Greater => ppr == tpr,
            std::cmp::Ordering::Less => ppr == isr,
            std::cmp::Ordering::Equal => ppr == tpr || ppr == class,
        }
    }

    /// Whether `vector`'s bit is set in `bank`.
    #[must_use]
    pub fn vector_bit(&self, bank: Bank, vector: u8) -> bool {
        self.at(bank.base() + 16 * usize::from(vector / 32)) & (1 << (vector % 32)) != 0
    }

    /// Set or clear `vector`'s bit in `bank`.
    pub fn set_vector_bit(&mut self, bank: Bank, vector: u8, set: bool) {
        let at = bank.base() + 16 * usize::from(vector / 32);
        let bit = 1 << (vector % 32);
        let old = self.at(at);
        self.set_reg(at, if set { old | bit } else { old & !bit });
    }

    /// The highest vector set in `bank`.
    #[must_use]
    pub fn highest(&self, bank: Bank) -> Option<u8> {
        (0..=255).rev().find(|&v| self.vector_bit(bank, v))
    }

    /// A local vector table entry.
    #[must_use]
    pub fn lvt(&self, kind: LvtKind) -> Lvt {
        Lvt(self.at(kind.offset()))
    }

    /// The interrupt command register.
    #[must_use]
    pub fn icr(&self) -> Icr {
        Icr((u64::from(self.at(offset::ICR_HIGH)) << 32) | u64::from(self.at(offset::ICR_LOW)))
    }

    /// Timer initial count.
    #[must_use]
    pub fn timer_initial_count(&self) -> u32 {
        self.at(offset::TIMER_INITIAL)
    }

    /// Timer current count.
    #[must_use]
    pub fn timer_current_count(&self) -> u32 {
        self.at(offset::TIMER_CURRENT)
    }

    /// The divisor the divide configuration register (bits 3, 1 and 0) selects.
    #[must_use]
    pub fn timer_divisor(&self) -> u32 {
        let reg = self.at(offset::TIMER_DIVIDE);
        match ((reg >> 1) & 4) | (reg & 3) {
            7 => 1,
            n => 2 << n,
        }
    }
}
