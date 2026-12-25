//! The synthetic interrupt controller (`SynIC`) and synthetic timers of one virtual processor, and its two pages.
//!
//! Sources. `tlfs` is the Hyper-V Top Level Functional Specification as served by `primarysource` (`msdocs`);
//! `tlfs-6.0b` is Microsoft's 6.0b PDF, read from a local copy.
//!
//! - Registers and their bits: `msdocs:tlfs-inter-partition-communication` §synic-registers.
//! - Message page, event-flag page: the same document, §sim-page and §sief-page;
//!   `msdocs:tlfs-datatypes-hv_message`, `msdocs:tlfs-datatypes-hv_synic_event_flags`.
//! - Timer registers, expiry message: `msdocs:tlfs-timers`, `msdocs:tlfs-datatypes-hv_timer_message_payload`.
//! - `SVERSION` value 1, message type values: `tlfs-6.0b` §11.8, §11.10 (not on the pages above).
//!
//! `EOM` is a write-only trigger that reads as zero, so it holds no state. Messages queued inside the hypervisor
//! and the expiry bookkeeping of the timers are not visible here. The layout of the WHP `SynicTimerState` blob is
//! **unconfirmed**, as is whether the WHP page blobs are exactly these 4096 bytes.

use machinekit_core::{Error, Limits, Result};

use crate::msr::{self, MsrSet};

/// Synthetic interrupt sources per virtual processor.
pub const SINT_COUNT: usize = 16;
/// Synthetic timers per virtual processor.
pub const TIMER_COUNT: usize = 4;
/// Size of the message page and of the event-flag page.
pub const PAGE_LEN: usize = 4096;
/// Size of one message slot, and of one source's event flags.
pub const SLOT_LEN: usize = 256;
/// Largest message payload.
pub const MAX_PAYLOAD: usize = 240;
/// Event flags per source.
pub const FLAGS_PER_SINT: u16 = 2048;
/// The `SVERSION` value of the first hypervisor version.
pub const SYNIC_VERSION: u64 = 1;
/// Message type of an empty slot.
pub const MESSAGE_NONE: u32 = 0;
/// Message type of a synthetic timer expiry.
pub const MESSAGE_TIMER_EXPIRED: u32 = 0x8000_0010;

const SINT_MASKED: u64 = 1 << 16;

/// One 4096-byte page, checked against `limits` before it is copied.
pub(crate) fn page(
    bytes: &[u8],
    limits: &Limits,
    field: &'static str,
) -> Result<Box<[u8; PAGE_LEN]>> {
    let Ok(array) = <&[u8; PAGE_LEN]>::try_from(bytes) else {
        return Err(if bytes.len() < PAGE_LEN {
            Error::Truncated {
                field,
                offset: 0,
                need: PAGE_LEN as u64,
                have: bytes.len() as u64,
            }
        } else {
            Error::Invalid {
                field,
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
    Ok(Box::new(*array))
}

pub(crate) fn le<const N: usize>(page: &[u8; PAGE_LEN], at: usize) -> [u8; N] {
    // Callers pass offsets inside the page.
    let mut out = [0; N];
    out.copy_from_slice(&page[at..at + N]);
    out
}

/// `SCONTROL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Scontrol(pub u64);

impl Scontrol {
    /// Bit 0: messages and event flags may be posted to this processor.
    #[must_use]
    pub const fn enabled(self) -> bool {
        self.0 & 1 != 0
    }
}

/// `SIEFP` or `SIMP`: where an overlay page is and whether it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageRegister(pub u64);

impl PageRegister {
    /// Bit 0.
    #[must_use]
    pub const fn enabled(self) -> bool {
        self.0 & 1 != 0
    }

    /// The guest-physical address, bits 63:12.
    #[must_use]
    pub const fn gpa(self) -> u64 {
        self.0 & !0xFFF
    }
}

/// One `SINTx` register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sint(pub u64);

impl Default for Sint {
    /// The value at processor creation: masked.
    fn default() -> Self {
        Self(SINT_MASKED)
    }
}

impl Sint {
    /// Bits 7:0.
    #[must_use]
    pub const fn vector(self) -> u8 {
        self.0.to_le_bytes()[0]
    }

    /// Bit 16.
    #[must_use]
    pub const fn masked(self) -> bool {
        self.0 & SINT_MASKED != 0
    }

    /// Bit 17.
    #[must_use]
    pub const fn auto_eoi(self) -> bool {
        self.0 & (1 << 17) != 0
    }

    /// Bit 18: unmasked without raising an interrupt.
    #[must_use]
    pub const fn polling(self) -> bool {
        self.0 & (1 << 18) != 0
    }
}

/// A synthetic timer configuration register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimerConfig(pub u64);

impl TimerConfig {
    /// Bit 0.
    #[must_use]
    pub const fn enabled(self) -> bool {
        self.0 & 1 != 0
    }

    /// Bit 1.
    #[must_use]
    pub const fn periodic(self) -> bool {
        self.0 & 2 != 0
    }

    /// Bit 2.
    #[must_use]
    pub const fn lazy(self) -> bool {
        self.0 & 4 != 0
    }

    /// Bit 3: writing a non-zero count enables the timer.
    #[must_use]
    pub const fn auto_enable(self) -> bool {
        self.0 & 8 != 0
    }

    /// Bits 11:4, used in direct mode.
    #[must_use]
    pub const fn apic_vector(self) -> u8 {
        (self.0 >> 4).to_le_bytes()[0]
    }

    /// Bit 12: raise `apic_vector` instead of sending a message.
    #[must_use]
    pub const fn direct(self) -> bool {
        self.0 & (1 << 12) != 0
    }

    /// Bits 19:16: the source that receives the message.
    #[must_use]
    pub const fn sint(self) -> u8 {
        self.0.to_le_bytes()[2] & 0xF
    }
}

/// One synthetic timer's registers. The count is in 100 ns units of partition reference time: the expiry time of
/// a one-shot timer, the period of a periodic one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyntheticTimer {
    /// The configuration register.
    pub config: TimerConfig,
    /// The count register.
    pub count: u64,
}

/// The header and payload of one message slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message<'a> {
    /// Message type; [`MESSAGE_NONE`] for an empty slot.
    pub message_type: u32,
    /// Whether more messages are queued behind this one.
    pub pending: bool,
    /// The port or sending partition.
    pub origin: u64,
    /// The payload bytes in use.
    pub payload: &'a [u8],
}

/// The payload of a timer expiry message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerExpiry {
    /// Which of the four timers.
    pub timer_index: u32,
    /// The reference time at which it was due.
    pub expiration_time: u64,
    /// The reference time at which the message was placed in the slot.
    pub delivery_time: u64,
}

impl Message<'_> {
    /// The payload of a timer expiry; `None` for another type or a short payload.
    #[must_use]
    pub fn timer_expiry(&self) -> Option<TimerExpiry> {
        if self.message_type != MESSAGE_TIMER_EXPIRED {
            return None;
        }
        let word = |at: usize| {
            let bytes = self.payload.get(at..at + 8)?;
            Some(u64::from_le_bytes(bytes.try_into().ok()?))
        };
        Some(TimerExpiry {
            timer_index: u32::from_le_bytes(self.payload.get(..4)?.try_into().ok()?),
            expiration_time: word(8)?,
            delivery_time: word(16)?,
        })
    }
}

/// The synthetic interrupt message page, held as bytes so that nothing is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagePage(Box<[u8; PAGE_LEN]>);

impl Default for MessagePage {
    fn default() -> Self {
        Self(Box::new([0; PAGE_LEN]))
    }
}

impl MessagePage {
    /// Take exactly one page.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`] if short, [`Error::Invalid`] if long or a slot in use claims more than
    /// [`MAX_PAYLOAD`] bytes, [`Error::Limit`] if `limits` do not allow a page.
    pub fn from_bytes(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let out = Self(page(bytes, limits, "message page")?);
        for slot in 0..SINT_COUNT {
            let at = slot * SLOT_LEN;
            if u32::from_le_bytes(le(&out.0, at)) != MESSAGE_NONE
                && usize::from(out.0[at + 4]) > MAX_PAYLOAD
            {
                return Err(Error::Invalid {
                    field: "message payload size",
                    offset: at as u64 + 4,
                    reason: "larger than 240",
                });
            }
        }
        Ok(out)
    }

    /// The page.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; PAGE_LEN] {
        &self.0
    }

    /// The message slot of a source; `None` if `sint` is 16 or more. The payload of an empty slot is empty.
    #[must_use]
    pub fn slot(&self, sint: usize) -> Option<Message<'_>> {
        if sint >= SINT_COUNT {
            return None;
        }
        let at = sint * SLOT_LEN;
        let message_type = u32::from_le_bytes(le(&self.0, at));
        let size = if message_type == MESSAGE_NONE {
            0
        } else {
            usize::from(self.0[at + 4]).min(MAX_PAYLOAD)
        };
        Some(Message {
            message_type,
            pending: self.0[at + 5] & 1 != 0,
            origin: u64::from_le_bytes(le(&self.0, at + 8)),
            payload: &self.0[at + 16..at + 16 + size],
        })
    }
}

/// The synthetic interrupt event-flag page: 2048 flags for each source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventFlagPage(Box<[u8; PAGE_LEN]>);

impl Default for EventFlagPage {
    fn default() -> Self {
        Self(Box::new([0; PAGE_LEN]))
    }
}

impl EventFlagPage {
    /// Take exactly one page.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`], [`Error::Invalid`] if long, or [`Error::Limit`].
    pub fn from_bytes(bytes: &[u8], limits: &Limits) -> Result<Self> {
        page(bytes, limits, "event flag page").map(Self)
    }

    /// The page.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; PAGE_LEN] {
        &self.0
    }

    fn position(sint: usize, flag: u16) -> Option<(usize, u8)> {
        (sint < SINT_COUNT && flag < FLAGS_PER_SINT)
            .then(|| (sint * SLOT_LEN + usize::from(flag / 8), 1 << (flag % 8)))
    }

    /// Whether a flag is set; `None` if `sint` or `flag` is out of range.
    #[must_use]
    pub fn flag(&self, sint: usize, flag: u16) -> Option<bool> {
        Self::position(sint, flag).map(|(at, bit)| self.0[at] & bit != 0)
    }

    /// Set or clear a flag. `false` if `sint` or `flag` is out of range.
    pub fn set_flag(&mut self, sint: usize, flag: u16, set: bool) -> bool {
        let Some((at, bit)) = Self::position(sint, flag) else {
            return false;
        };
        if set {
            self.0[at] |= bit;
        } else {
            self.0[at] &= !bit;
        }
        true
    }

    /// The flags set for a source, in ascending order.
    pub fn set_flags(&self, sint: usize) -> impl Iterator<Item = u16> + '_ {
        (0..FLAGS_PER_SINT).filter(move |&flag| self.flag(sint, flag) == Some(true))
    }
}

/// Something in a [`SynicState`] that the specification does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SynicProblem {
    /// An unmasked, non-polling source has a vector below 16.
    BadVector {
        /// The source.
        sint: usize,
    },
    /// An enabled timer that sends a message names source 0.
    TimerWithoutSint {
        /// The timer.
        timer: usize,
    },
    /// Both pages are enabled at one guest-physical address.
    PagesOverlap,
}

/// The `SynIC` state of one virtual processor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynicState {
    /// `SCONTROL`.
    pub scontrol: Scontrol,
    /// `SVERSION`, read-only.
    pub sversion: u64,
    /// `SIEFP`.
    pub siefp: PageRegister,
    /// `SIMP`.
    pub simp: PageRegister,
    /// `SINT0` to `SINT15`.
    pub sints: [Sint; SINT_COUNT],
    /// The four synthetic timers.
    pub timers: [SyntheticTimer; TIMER_COUNT],
    /// The message page, if captured.
    pub message_page: Option<MessagePage>,
    /// The event-flag page, if captured.
    pub event_flag_page: Option<EventFlagPage>,
}

impl Default for SynicState {
    /// The state at processor creation and reset, pages not captured.
    fn default() -> Self {
        Self {
            scontrol: Scontrol(0),
            sversion: SYNIC_VERSION,
            siefp: PageRegister(0),
            simp: PageRegister(0),
            sints: [Sint::default(); SINT_COUNT],
            timers: [SyntheticTimer::default(); TIMER_COUNT],
            message_page: None,
            event_flag_page: None,
        }
    }
}

/// Puts `writes` at the end of `msrs` in the order given, dropping any earlier entry of the same indices:
/// [`MsrSet::set`] would keep an entry where it is, and these registers have to be written in this order.
pub(crate) fn store_in_order(msrs: &mut MsrSet, writes: &[(u32, u64)]) {
    let mut out = MsrSet::new();
    for entry in msrs.entries() {
        if writes.iter().all(|&(index, _)| index != entry.index) {
            out.push(entry.index, entry.value);
        }
    }
    for &(index, value) in writes {
        out.push(index, value);
    }
    *msrs = out;
}

fn sint_msr(sint: usize) -> u32 {
    // `sint` is below 16.
    msr::HV_SINT0 + u32::try_from(sint).unwrap_or_default()
}

fn timer_msr(timer: usize) -> (u32, u32) {
    let config = msr::HV_STIMER0_CONFIG + 2 * u32::try_from(timer).unwrap_or_default();
    (config, config + 1)
}

impl SynicState {
    /// The registers found in `msrs`; an absent one keeps its reset value. The pages are not MSRs.
    #[must_use]
    pub fn from_msrs(msrs: &MsrSet) -> Self {
        let mut out = Self::default();
        let get = |index, reset| msrs.get(index).unwrap_or(reset);
        out.scontrol = Scontrol(get(msr::HV_SCONTROL, 0));
        out.sversion = get(msr::HV_SVERSION, SYNIC_VERSION);
        out.siefp = PageRegister(get(msr::HV_SIEFP, 0));
        out.simp = PageRegister(get(msr::HV_SIMP, 0));
        for (i, sint) in out.sints.iter_mut().enumerate() {
            *sint = Sint(get(sint_msr(i), SINT_MASKED));
        }
        for (i, timer) in out.timers.iter_mut().enumerate() {
            let (config, count) = timer_msr(i);
            timer.config = TimerConfig(get(config, 0));
            timer.count = get(count, 0);
        }
        out
    }

    /// Write every register a destination has to be given. `SVERSION` and `EOM` are not among them.
    ///
    /// The registers end up last in `msrs`, in the order to apply them to timers at their reset value. Each
    /// count comes before its configuration (`msdocs:tlfs-timers` §synthetic-timer-configuration-register): the
    /// other way round, `AutoEnable` makes the count write enable a one-shot timer that had already expired.
    pub fn store_msrs(&self, msrs: &mut MsrSet) {
        let mut writes = vec![
            (msr::HV_SCONTROL, self.scontrol.0),
            (msr::HV_SIEFP, self.siefp.0),
            (msr::HV_SIMP, self.simp.0),
        ];
        for (i, sint) in self.sints.iter().enumerate() {
            writes.push((sint_msr(i), sint.0));
        }
        for (i, timer) in self.timers.iter().enumerate() {
            let (config, count) = timer_msr(i);
            writes.push((count, timer.count));
            writes.push((config, timer.config.0));
        }
        store_in_order(msrs, &writes);
    }

    /// Every inconsistency found.
    #[must_use]
    pub fn problems(&self) -> Vec<SynicProblem> {
        let mut out = Vec::new();
        for (i, sint) in self.sints.iter().enumerate() {
            if !sint.masked() && !sint.polling() && sint.vector() < 16 {
                out.push(SynicProblem::BadVector { sint: i });
            }
        }
        for (i, timer) in self.timers.iter().enumerate() {
            let config = timer.config;
            if config.enabled() && !config.direct() && config.sint() == 0 {
                out.push(SynicProblem::TimerWithoutSint { timer: i });
            }
        }
        if self.siefp.enabled() && self.simp.enabled() && self.siefp.gpa() == self.simp.gpa() {
            out.push(SynicProblem::PagesOverlap);
        }
        out
    }
}
