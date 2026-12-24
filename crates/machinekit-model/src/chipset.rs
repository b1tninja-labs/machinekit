//! Legacy chipset state: I/O APIC, the 8259 pair, the 8254 channels and the RTC with its CMOS RAM.
//!
//! These are values a device model holds. No saved layout of any of them is documented, so this module defines no
//! byte encoding (other than the CMOS bytes themselves).
//!
//! Sources, read in `primarysource` (`x86platform`):
//!
//! - `ioapic-82093aa` §3 and §3.2.1 to §3.2.4 (registers, redirection entry fields).
//! - `8259a` (IRR, ISR, IMR, the ICW sequence, `OCW2` rotation, `OCW3`); `pch-200-vol2` §29.1.3 (`OCW3` read
//!   select), §29.1.4 (vector base bits 7:3), §29.1.5 (cascade on `IRQ2`), §29.1.6 (`ICW4` bits).
//! - `82c54` control word, counter latch command, read-back command and status byte.
//! - `m48t86` address map and registers A to D (an RTC with 128 bytes of clock and RAM); `pch-200-vol2` §25.1.2
//!   (index port 70h, bit 7 disables NMI) and §30.1 (standard and extended banks).

/// Number of I/O APIC redirection entries (82093AA).
pub const REDIRECTION_ENTRIES: usize = 24;

/// One 64-bit redirection table entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedirectionEntry(pub u64);

impl RedirectionEntry {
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

    /// Bit 11.
    #[must_use]
    pub const fn logical_destination(self) -> bool {
        self.0 & (1 << 11) != 0
    }

    /// Bit 12 (read only to the guest).
    #[must_use]
    pub const fn delivery_pending(self) -> bool {
        self.0 & (1 << 12) != 0
    }

    /// Bit 13.
    #[must_use]
    pub const fn active_low(self) -> bool {
        self.0 & (1 << 13) != 0
    }

    /// Bit 14 (read only to the guest).
    #[must_use]
    pub const fn remote_irr(self) -> bool {
        self.0 & (1 << 14) != 0
    }

    /// Bit 15.
    #[must_use]
    pub const fn level_triggered(self) -> bool {
        self.0 & (1 << 15) != 0
    }

    /// Bit 16.
    #[must_use]
    pub const fn masked(self) -> bool {
        self.0 & (1 << 16) != 0
    }

    /// Bits 63:56.
    #[must_use]
    pub const fn destination(self) -> u8 {
        self.0.to_le_bytes()[7]
    }
}

/// An I/O APIC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoApic {
    /// `IOREGSEL`.
    pub select: u8,
    /// `IOAPICID` (ID in bits 27:24).
    pub id: u32,
    /// `IOAPICVER` (version in bits 7:0, highest entry in bits 23:16).
    pub version: u32,
    /// `IOAPICARB`.
    pub arbitration: u32,
    /// The redirection table.
    pub redirection: [RedirectionEntry; REDIRECTION_ENTRIES],
    /// Input lines requesting service, one bit per pin. This is device-model state; the 82093AA has no register
    /// that shows it.
    pub irr: u32,
}

impl Default for IoApic {
    /// Version `0x0017_0011` (the datasheet default) and every entry masked.
    fn default() -> Self {
        Self {
            select: 0,
            id: 0,
            version: 0x0017_0011,
            arbitration: 0,
            redirection: [RedirectionEntry(1 << 16); REDIRECTION_ENTRIES],
            irr: 0,
        }
    }
}

impl IoApic {
    /// What `IOWIN` reads with `IOREGSEL` = `index`; `None` for an index with no register.
    #[must_use]
    pub fn read_register(&self, index: u8) -> Option<u32> {
        match index {
            0 => Some(self.id),
            1 => Some(self.version),
            2 => Some(self.arbitration),
            0x10..=0x3F => {
                let n = usize::from(index - 0x10);
                let entry = self.redirection[n / 2].0.to_le_bytes();
                let at = 4 * (n % 2);
                Some(u32::from_le_bytes([
                    entry[at],
                    entry[at + 1],
                    entry[at + 2],
                    entry[at + 3],
                ]))
            }
            _ => None,
        }
    }
}

/// One 8259A.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
// Each flag is a separate hardware latch.
#[allow(clippy::struct_excessive_bools)]
pub struct Pic {
    /// The initialization command words as last written, `ICW1` first.
    pub icw: [u8; 4],
    /// Which of `ICW2` to `ICW4` is expected next (2, 3 or 4), or 0 when initialized.
    pub awaiting_icw: u8,
    /// Interrupt mask (`OCW1`).
    pub imr: u8,
    /// Requests.
    pub irr: u8,
    /// In service.
    pub isr: u8,
    /// Level with lowest priority (7 after initialization; `OCW2` rotation changes it).
    pub lowest_priority: u8,
    /// Special mask mode (`OCW3`).
    pub special_mask: bool,
    /// Status reads return `ISR` rather than `IRR` (`OCW3`).
    pub read_isr: bool,
    /// A poll command is outstanding (`OCW3`).
    pub poll: bool,
    /// Rotate in automatic EOI mode (`OCW2`).
    pub rotate_on_auto_eoi: bool,
}

impl Pic {
    /// The vector of request level `level` (below 8): `ICW2` bits 7:3 joined with the level.
    #[must_use]
    pub const fn vector(&self, level: u8) -> u8 {
        (self.icw[1] & 0xF8) | (level & 7)
    }

    /// `ICW4` bit 1.
    #[must_use]
    pub const fn auto_eoi(&self) -> bool {
        self.icw[3] & 2 != 0
    }

    /// What a status read returns.
    #[must_use]
    pub const fn status(&self) -> u8 {
        if self.read_isr { self.isr } else { self.irr }
    }
}

/// The cascaded pair; the slave hangs off the master's `IR2`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PicPair {
    /// IRQ 0 to 7.
    pub master: Pic,
    /// IRQ 8 to 15.
    pub slave: Pic,
}

/// Which bytes of a count the guest reads and writes (control word bits 5:4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Access {
    /// Low byte only.
    Low,
    /// High byte only.
    High,
    /// Low byte then high byte.
    #[default]
    LowHigh,
}

/// One 8254 counter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
// Each flag is a separate hardware latch.
#[allow(clippy::struct_excessive_bools)]
pub struct PitChannel {
    /// Byte access.
    pub access: Access,
    /// Control word bits 3:1 as written (6 and 7 mean modes 2 and 3).
    pub mode_bits: u8,
    /// Binary-coded decimal counting.
    pub bcd: bool,
    /// The count register: the initial count last written.
    pub count: u16,
    /// The counting element: the current value.
    pub current: u16,
    /// A latched count not yet read.
    pub latched_count: Option<u16>,
    /// A latched status byte not yet read.
    pub latched_status: Option<u8>,
    /// The next read is the high byte (`LowHigh` only).
    pub read_high_next: bool,
    /// The next write is the high byte (`LowHigh` only).
    pub write_high_next: bool,
    /// The `OUT` pin.
    pub out: bool,
    /// The count register has not reached the counting element yet.
    pub null_count: bool,
    /// The `GATE` input.
    pub gate: bool,
}

impl PitChannel {
    /// The mode, 0 to 5.
    #[must_use]
    pub const fn mode(&self) -> u8 {
        let bits = self.mode_bits & 7;
        if bits >= 6 { bits - 4 } else { bits }
    }

    /// The read-back status byte: `OUT`, null count, then the control word bits 5:0.
    #[must_use]
    pub const fn status_byte(&self) -> u8 {
        let access = match self.access {
            Access::Low => 1,
            Access::High => 2,
            Access::LowHigh => 3,
        };
        ((self.out as u8) << 7)
            | ((self.null_count as u8) << 6)
            | (access << 4)
            | ((self.mode_bits & 7) << 1)
            | (self.bcd as u8)
    }
}

/// Size of one CMOS bank.
pub const CMOS_BANK: usize = 128;

/// The RTC and CMOS RAM. Offsets `0x00..0x0E` of the standard bank are the clock and registers A to D.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rtc {
    /// The standard bank (ports 70h/71h).
    pub bank: [u8; CMOS_BANK],
    /// The extended bank (ports 72h/73h), if the platform has one.
    pub extended: Option<[u8; CMOS_BANK]>,
    /// Selected index, port 70h bits 6:0.
    pub index: u8,
    /// Port 70h bit 7.
    pub nmi_disabled: bool,
}

impl Default for Rtc {
    fn default() -> Self {
        Self {
            bank: [0; CMOS_BANK],
            extended: None,
            index: 0,
            nmi_disabled: false,
        }
    }
}

/// The clock fields, decoded to binary with hours 0 to 23.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtcTime {
    /// Seconds.
    pub second: u8,
    /// Minutes.
    pub minute: u8,
    /// Hours, 0 to 23.
    pub hour: u8,
    /// Day of week, as stored.
    pub weekday: u8,
    /// Day of month.
    pub day: u8,
    /// Month.
    pub month: u8,
    /// Year within the century.
    pub year: u8,
}

impl Rtc {
    /// Register A (update in progress, oscillator, rate select).
    #[must_use]
    pub const fn register_a(&self) -> u8 {
        self.bank[0x0A]
    }

    /// Register B (`SET`, interrupt enables, data mode, 24/12, daylight saving).
    #[must_use]
    pub const fn register_b(&self) -> u8 {
        self.bank[0x0B]
    }

    /// Register C (interrupt flags).
    #[must_use]
    pub const fn register_c(&self) -> u8 {
        self.bank[0x0C]
    }

    /// Register D (bit 7: RAM and time valid).
    #[must_use]
    pub const fn register_d(&self) -> u8 {
        self.bank[0x0D]
    }

    /// The time registers, honouring register B's data mode (bit 2, set: binary) and hour format (bit 1, set:
    /// 24-hour; in 12-hour mode bit 7 of the hour means PM). `None` if a byte is not a valid digit pair or an
    /// hour is out of range for the format.
    #[must_use]
    pub fn time(&self) -> Option<RtcTime> {
        let binary = self.register_b() & 4 != 0;
        let decode = |byte: u8| {
            if binary {
                Some(byte)
            } else {
                (byte >> 4 <= 9 && byte & 0x0F <= 9).then(|| (byte >> 4) * 10 + (byte & 0x0F))
            }
        };
        let raw_hour = self.bank[4];
        let hour = if self.register_b() & 2 != 0 {
            decode(raw_hour).filter(|h| *h < 24)?
        } else {
            let h = decode(raw_hour & 0x7F).filter(|h| (1..=12).contains(h))?;
            h % 12 + if raw_hour & 0x80 != 0 { 12 } else { 0 }
        };
        Some(RtcTime {
            second: decode(self.bank[0])?,
            minute: decode(self.bank[2])?,
            hour,
            weekday: decode(self.bank[6])?,
            day: decode(self.bank[7])?,
            month: decode(self.bank[8])?,
            year: decode(self.bank[9])?,
        })
    }
}

/// The whole legacy chipset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chipset {
    /// I/O APIC.
    pub ioapic: IoApic,
    /// Interrupt controllers.
    pub pic: PicPair,
    /// Interval timer counters 0 to 2.
    pub pit: [PitChannel; 3],
    /// RTC and CMOS.
    pub rtc: Rtc,
}
