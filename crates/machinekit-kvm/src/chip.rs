//! The in-kernel interrupt controllers and timer (VM-wide).

use machinekit_core::{Cursor, Error, Limits, Result};

use crate::wire::{end, open, u64s};

/// Redirection entries of the KVM I/O APIC.
pub const IOAPIC_PINS: usize = 24;
/// Bytes of the union in `struct kvm_irqchip`.
const CHIP_LEN: usize = 512;

/// `struct kvm_pic_state`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PicState {
    /// Previous line levels, for edge detection.
    pub last_irr: u8,
    /// Requests.
    pub irr: u8,
    /// Mask.
    pub imr: u8,
    /// In service.
    pub isr: u8,
    /// Highest-priority level.
    pub priority_add: u8,
    /// Vector base.
    pub irq_base: u8,
    /// Which register a status read returns.
    pub read_reg_select: u8,
    /// Poll command outstanding.
    pub poll: u8,
    /// Special mask mode.
    pub special_mask: u8,
    /// Initialisation sequence position.
    pub init_state: u8,
    /// Automatic EOI.
    pub auto_eoi: u8,
    /// Rotate on automatic EOI.
    pub rotate_on_auto_eoi: u8,
    /// Special fully nested mode.
    pub special_fully_nested_mode: u8,
    /// Four-byte initialisation.
    pub init4: u8,
    /// Edge/level selection register (PIIX).
    pub elcr: u8,
    /// Writable bits of `elcr`.
    pub elcr_mask: u8,
}

impl PicState {
    fn read(c: &mut Cursor<'_>) -> Result<Self> {
        let b: [u8; 16] = c.array("kvm_pic_state")?;
        let [
            last_irr,
            irr,
            imr,
            isr,
            priority_add,
            irq_base,
            read_reg_select,
            poll,
            special_mask,
            init_state,
            auto_eoi,
            rotate_on_auto_eoi,
            special_fully_nested_mode,
            init4,
            elcr,
            elcr_mask,
        ] = b;
        Ok(Self {
            last_irr,
            irr,
            imr,
            isr,
            priority_add,
            irq_base,
            read_reg_select,
            poll,
            special_mask,
            init_state,
            auto_eoi,
            rotate_on_auto_eoi,
            special_fully_nested_mode,
            init4,
            elcr,
            elcr_mask,
        })
    }
}

/// `struct kvm_ioapic_state`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IoapicState {
    /// Guest-physical base of the register window.
    pub base_address: u64,
    /// Register select.
    pub ioregsel: u32,
    /// APIC ID.
    pub id: u32,
    /// Requests, one bit per pin.
    pub irr: u32,
    /// Padding.
    pub pad: u32,
    /// Redirection entries in the 82093AA bit layout.
    pub redirtbl: [u64; IOAPIC_PINS],
}

impl IoapicState {
    fn read(c: &mut Cursor<'_>) -> Result<Self> {
        Ok(Self {
            base_address: c.u64("ioapic base_address")?,
            ioregsel: c.u32("ioregsel")?,
            id: c.u32("ioapic id")?,
            irr: c.u32("ioapic irr")?,
            pad: c.u32("ioapic pad")?,
            redirtbl: u64s(c, "redirtbl")?,
        })
    }
}

/// Which chip a `kvm_irqchip` holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrqchipBody {
    /// `chip_id` 0.
    PicMaster(PicState),
    /// `chip_id` 1.
    PicSlave(PicState),
    /// `chip_id` 2.
    Ioapic(IoapicState),
}

/// `struct kvm_irqchip` (`KVM_GET_IRQCHIP`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Irqchip {
    /// Header padding.
    pub pad: u32,
    /// The chip.
    pub chip: IrqchipBody,
    /// The bytes of the 512-byte union after the chip's structure.
    pub tail: Vec<u8>,
}

impl Irqchip {
    /// Decodes exactly one structure (520 bytes).
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`], [`Error::Invalid`] for an unknown `chip_id` or extra bytes, or [`Error::Limit`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let id = c.u32("chip_id")?;
        let pad = c.u32("kvm_irqchip pad")?;
        let at = c.offset();
        let mut body = Cursor::new(c.take("kvm_irqchip chip", CHIP_LEN)?, at);
        let chip = match id {
            0 => IrqchipBody::PicMaster(PicState::read(&mut body)?),
            1 => IrqchipBody::PicSlave(PicState::read(&mut body)?),
            2 => IrqchipBody::Ioapic(IoapicState::read(&mut body)?),
            _ => {
                return Err(Error::Invalid {
                    field: "chip_id",
                    offset: 0,
                    reason: "not 0, 1 or 2",
                });
            }
        };
        let tail = body.take("kvm_irqchip tail", body.remaining())?.to_vec();
        end(&c, "kvm_irqchip")?;
        Ok(Self { pad, chip, tail })
    }
}

/// `struct kvm_pit_channel_state`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PitChannelState {
    /// Initial count; 65536 is possible.
    pub count: u32,
    /// Latched count.
    pub latched_count: u16,
    /// A count is latched.
    pub count_latched: u8,
    /// A status byte is latched.
    pub status_latched: u8,
    /// The latched status byte.
    pub status: u8,
    /// Read sequence position.
    pub read_state: u8,
    /// Write sequence position.
    pub write_state: u8,
    /// First byte of a two-byte write.
    pub write_latch: u8,
    /// Byte access.
    pub rw_mode: u8,
    /// Counter mode.
    pub mode: u8,
    /// BCD counting.
    pub bcd: u8,
    /// `GATE` input.
    pub gate: u8,
    /// Host time at which the count was loaded.
    pub count_load_time: i64,
}

impl PitChannelState {
    fn read(c: &mut Cursor<'_>) -> Result<Self> {
        Ok(Self {
            count: c.u32("pit count")?,
            latched_count: c.u16("latched_count")?,
            count_latched: c.u8("count_latched")?,
            status_latched: c.u8("status_latched")?,
            status: c.u8("pit status")?,
            read_state: c.u8("read_state")?,
            write_state: c.u8("write_state")?,
            write_latch: c.u8("write_latch")?,
            rw_mode: c.u8("rw_mode")?,
            mode: c.u8("pit mode")?,
            bcd: c.u8("pit bcd")?,
            gate: c.u8("pit gate")?,
            count_load_time: i64::from_le_bytes(c.array("count_load_time")?),
        })
    }
}

/// `struct kvm_pit_state2` (`KVM_GET_PIT2`), or `kvm_pit_state` (`KVM_GET_PIT`) without the trailing words.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PitState {
    /// Counters 0 to 2.
    pub channels: [PitChannelState; 3],
    /// `KVM_PIT_FLAGS_*`; `None` for `kvm_pit_state`.
    pub flags: Option<u32>,
    /// Reserved words of `kvm_pit_state2`.
    pub reserved: [u32; 9],
}

impl PitState {
    fn read_channels(c: &mut Cursor<'_>) -> Result<Self> {
        let mut out = Self::default();
        for ch in &mut out.channels {
            *ch = PitChannelState::read(c)?;
        }
        Ok(out)
    }

    /// Decodes exactly one `kvm_pit_state2` (112 bytes).
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`], [`Error::Invalid`] if longer, or [`Error::Limit`].
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let mut out = Self::read_channels(&mut c)?;
        out.flags = Some(c.u32("pit flags")?);
        for word in &mut out.reserved {
            *word = c.u32("pit reserved")?;
        }
        end(&c, "kvm_pit_state2")?;
        Ok(out)
    }

    /// Decodes exactly one `kvm_pit_state` (72 bytes).
    ///
    /// # Errors
    ///
    /// As [`PitState::decode`].
    pub fn decode_legacy(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut c = open(bytes, limits)?;
        let out = Self::read_channels(&mut c)?;
        end(&c, "kvm_pit_state")?;
        Ok(out)
    }
}
