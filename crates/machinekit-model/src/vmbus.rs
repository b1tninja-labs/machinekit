//! `VMBus` state: the offered channels, their open state, the GPADL table, monitor pages and connection version.
//!
//! This is the guest's side of the protocol, as one guest implementation and Microsoft's documents describe it. How
//! Hyper-V's host side holds the state is unknown. Sources, read through `primarysource`; `hyperv.h` is
//! `linuxsrc:include/linux/hyperv.h@ffc253263a13` (Linux v6.6, as are the other `linuxsrc` files; cite only, no
//! source text is copied):
//!
//! - Versions, `major << 16 | minor`: `hyperv.h` §`block_VERSION_WS2008`. Linux v6.6 offers 2.4 and later
//!   (`drivers/hv/connection.c` §`vmbus_versions`).
//! - Offers: `hyperv.h` §`struct vmbus_channel_offer` and §`struct vmbus_channel_offer_channel`.
//! - Open: `hyperv.h` §`struct vmbus_channel_open_channel`. The host-to-guest ring follows the guest-to-host ring in
//!   one GPADL, and the offset counts 4 KiB pages (`drivers/hv/channel.c` §`__vmbus_open`). Each ring is a header
//!   page and then its data (`linuxhv:vmbus§1`).
//! - GPADLs: `hyperv.h` §`struct gpa_range` and §`struct vmbus_channel_gpadl_header`, which says the frame count is
//!   the number of pages that the byte count and offset span. `drivers/hv/channel.c` §`create_gpadl_header` splits
//!   the frames over a header and body messages; [`GpaRange::parse_list`] takes them joined.
//! - Class and instance GUIDs: `linuxhv:vmbus§5`. A sub-channel has its primary's two GUIDs and a non-zero index:
//!   `hyperv.h` §`struct vmbus_channel`, `drivers/hv/channel_mgmt.c` §`vmbus_process_offer`.
//! - Monitor pages: two, host to guest then guest to host (`drivers/hv/hyperv_vmbus.h`
//!   §`struct vmbus_connection`), their addresses given when the guest connects (`drivers/hv/connection.c`
//!   §`vmbus_negotiate_version`). Monitor id `n` is bit `n % 32` of trigger group `n / 32`
//!   (`drivers/hv/channel_mgmt.c` §`vmbus_setup_channel_state`, `drivers/hv/channel.c` §`vmbus_setevent`).
//! - The monitor page layout: `tlfs-6.0b§11.10`, and the same offsets in `drivers/hv/hyperv_vmbus.h`
//!   §`struct hv_monitor_page`.
//!
//! **Assumed, not read:** several ranges in one GPADL lie back to back (Linux sends one); an empty range, or an
//! offset of a page or more, is refused; two channels never share a monitor id.
//!
//! **Not held:** an offer's user-defined bytes (120, with the pipe mode) and dedicated-interrupt bit, the bytes an
//! open passes to the host, and the connection's interrupt page, message connection id and message target processor.

use machinekit_core::{Budget, Cursor, Error, Limits, Result};

use crate::synic::{self, PAGE_LEN};

/// Monitor ids in one monitor page: four groups of 32.
pub const MONITOR_IDS: u8 = 128;

/// A protocol version, `major << 16 | minor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProtocolVersion(pub u32);

impl ProtocolVersion {
    /// The versions Linux v6.6 names, oldest first.
    pub const KNOWN: [Self; 10] = [
        Self::new(0, 13),
        Self::new(1, 1),
        Self::new(2, 4),
        Self::new(3, 0),
        Self::new(4, 0),
        Self::new(4, 1),
        Self::new(5, 0),
        Self::new(5, 1),
        Self::new(5, 2),
        Self::new(5, 3),
    ];

    /// From its two halves.
    #[must_use]
    pub const fn new(major: u16, minor: u16) -> Self {
        Self(((major as u32) << 16) | minor as u32)
    }

    /// Bits 31:16.
    #[must_use]
    pub const fn major(self) -> u16 {
        (self.0 >> 16) as u16
    }

    /// Bits 15:0.
    #[must_use]
    pub const fn minor(self) -> u16 {
        (self.0 & 0xFFFF) as u16
    }
}

/// A GUID as its 16 bytes in the order they cross the channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct Guid(pub [u8; 16]);

/// What the guest gave when it opened a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenChannel {
    /// The guest's identifier for this open.
    pub open_id: u32,
    /// The GPADL holding both ring buffers.
    pub ring_gpadl: u32,
    /// Page of that GPADL at which the host-to-guest ring starts.
    pub downstream_page_offset: u32,
    /// The virtual processor to interrupt.
    pub target_vp: u32,
}

/// One offered channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    /// The channel's number on this connection. It may differ after every boot.
    pub relid: u32,
    /// The interface type (class) GUID.
    pub interface_type: Guid,
    /// The instance GUID.
    pub instance: Guid,
    /// 0 for a primary channel.
    pub subchannel_index: u16,
    /// The offer's channel flags.
    pub flags: u16,
    /// MMIO the offer asks for, in MiB.
    pub mmio_megabytes: u16,
    /// The monitor id, if one is allocated.
    pub monitor_id: Option<u8>,
    /// The connection id used to signal the host.
    pub connection_id: u32,
    /// `None` while closed.
    pub open: Option<OpenChannel>,
}

/// A range of guest memory: a byte offset into the first page, a length, and the page frame numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpaRange {
    /// Length in bytes.
    pub byte_count: u32,
    /// Offset into the first page.
    pub byte_offset: u32,
    /// The page frames, in order.
    pub pfns: Vec<u64>,
}

fn pages_touched(byte_offset: u32, byte_count: u32) -> u64 {
    (u64::from(byte_offset) + u64::from(byte_count)).div_ceil(PAGE_LEN as u64)
}

impl GpaRange {
    /// Parse the range buffer of a GPADL: `range_count` ranges, each `u32` byte count, `u32` byte offset and one
    /// `u64` frame number for every page touched. The buffer must hold exactly those.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`], [`Error::Invalid`] (empty range, offset past the first page, trailing bytes) or
    /// [`Error::Limit`].
    pub fn parse_list(bytes: &[u8], range_count: u16, limits: &Limits) -> Result<Vec<Self>> {
        within("max_input", bytes.len() as u64, limits.max_input)?;
        within("max_count", u64::from(range_count), limits.max_count)?;
        let mut budget = Budget::new(limits);
        let mut cursor = Cursor::new(bytes, 0);
        let mut out = budget.vec::<Self>(u64::from(range_count))?;
        for _ in 0..range_count {
            let byte_count = cursor.u32("range byte count")?;
            let at = cursor.offset();
            let byte_offset = cursor.u32("range byte offset")?;
            let invalid = |reason| Error::Invalid {
                field: "gpa range",
                offset: at,
                reason,
            };
            if byte_count == 0 {
                return Err(invalid("empty"));
            }
            if byte_offset as usize >= PAGE_LEN {
                return Err(invalid("byte offset past the first page"));
            }
            let pages = pages_touched(byte_offset, byte_count);
            within("max_count", pages, limits.max_count)?;
            // Check the input holds the frames before allocating room for them.
            let len = usize::try_from(pages.saturating_mul(8)).unwrap_or(usize::MAX);
            let mut frames = Cursor::new(cursor.take("range frames", len)?, at + 4);
            let mut pfns = budget.vec::<u64>(pages)?;
            for _ in 0..pages {
                pfns.push(frames.u64("range frame")?);
            }
            out.push(Self {
                byte_count,
                byte_offset,
                pfns,
            });
        }
        if cursor.remaining() != 0 {
            return Err(Error::Invalid {
                field: "gpa range list",
                offset: cursor.offset(),
                reason: "trailing bytes",
            });
        }
        Ok(out)
    }
}

fn within(limit: &'static str, value: u64, max: u64) -> Result<()> {
    if value > max {
        return Err(Error::Limit { limit, value, max });
    }
    Ok(())
}

/// One GPA descriptor list the guest has established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpadl {
    /// The handle.
    pub id: u32,
    /// The channel it was established for.
    pub relid: u32,
    /// The guest memory it names.
    pub ranges: Vec<GpaRange>,
}

impl Gpadl {
    /// Page frames over all ranges.
    #[must_use]
    pub fn page_count(&self) -> u64 {
        self.ranges.iter().map(|r| r.pfns.len() as u64).sum()
    }
}

/// The parameters of one monitored notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorParameter {
    /// Connection to signal.
    pub connection_id: u32,
    /// Event flag to set.
    pub flag_number: u16,
}

/// A monitored notification page (`HV_MONITOR_PAGE`), held as bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorPage(Box<[u8; PAGE_LEN]>);

impl MonitorPage {
    /// Take exactly one page.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`], [`Error::Invalid`] if long, or [`Error::Limit`].
    pub fn from_bytes(bytes: &[u8], limits: &Limits) -> Result<Self> {
        synic::page(bytes, limits, "monitor page").map(Self)
    }

    /// The page.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; PAGE_LEN] {
        &self.0
    }

    /// The four group-enable bits.
    #[must_use]
    pub fn group_enable(&self) -> u8 {
        self.0[0] & 0xF
    }

    fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes(synic::le(&self.0, at))
    }

    /// The pending bits of a group, 0 to 3.
    #[must_use]
    pub fn pending(&self, group: usize) -> Option<u32> {
        (group < 4).then(|| self.word(8 + 8 * group))
    }

    /// The armed bits of a group, 0 to 3.
    #[must_use]
    pub fn armed(&self, group: usize) -> Option<u32> {
        (group < 4).then(|| self.word(12 + 8 * group))
    }

    /// The latency hint of a monitor id, in 100 ns units.
    #[must_use]
    pub fn latency(&self, id: u8) -> Option<u16> {
        (id < MONITOR_IDS)
            .then(|| u16::from_le_bytes(synic::le(&self.0, 576 + 2 * usize::from(id))))
    }

    /// The parameters of a monitor id.
    #[must_use]
    pub fn parameter(&self, id: u8) -> Option<MonitorParameter> {
        (id < MONITOR_IDS).then(|| {
            let at = 1088 + 8 * usize::from(id);
            MonitorParameter {
                connection_id: self.word(at),
                flag_number: u16::from_le_bytes(synic::le(&self.0, at + 4)),
            }
        })
    }
}

/// Something in a [`VmbusState`] that does not hang together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmbusProblem {
    /// Two channels share a relid.
    DuplicateRelid(u32),
    /// Two channels share class, instance and sub-channel index; the relid of the later one.
    DuplicateChannel(u32),
    /// A sub-channel whose primary channel is not offered.
    SubchannelWithoutPrimary(u32),
    /// Two GPADLs share a handle.
    DuplicateGpadl(u32),
    /// A GPADL names a relid that is not offered.
    GpadlWithoutChannel(u32),
    /// An open channel's ring GPADL is not in the table; the relid.
    RingGpadlMissing(u32),
    /// An open channel's ring GPADL belongs to another channel; the relid.
    RingGpadlOfOtherChannel(u32),
    /// The downstream offset leaves one ring of the ring GPADL without a header page and a data page; the relid.
    RingOffsetOutside(u32),
    /// A monitor id of 128 or more; the relid.
    MonitorIdOutOfRange(u32),
    /// Two channels share a monitor id; the relid of the later one.
    DuplicateMonitorId(u32),
    /// A monitor page address that is not page aligned.
    MonitorPageUnaligned(u64),
    /// Channels or GPADLs exist although no version was negotiated.
    NotConnected,
}

/// The `VMBus` state of a partition.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VmbusState {
    /// The negotiated version; `None` if the guest is not connected.
    pub version: Option<ProtocolVersion>,
    /// Guest-physical addresses of the monitor pages: host to guest, then guest to host.
    pub monitor_pages: Option<[u64; 2]>,
    /// The offered channels.
    pub channels: Vec<Channel>,
    /// The GPADL table.
    pub gpadls: Vec<Gpadl>,
}

impl VmbusState {
    /// The first channel with a relid.
    #[must_use]
    pub fn channel(&self, relid: u32) -> Option<&Channel> {
        self.channels.iter().find(|c| c.relid == relid)
    }

    /// The first GPADL with a handle.
    #[must_use]
    pub fn gpadl(&self, id: u32) -> Option<&Gpadl> {
        self.gpadls.iter().find(|g| g.id == id)
    }

    /// Every inconsistency found, channels first.
    #[must_use]
    pub fn problems(&self) -> Vec<VmbusProblem> {
        use std::collections::BTreeSet;

        let mut out = Vec::new();
        let (mut relids, mut keys, mut monitors) =
            (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        let primaries: BTreeSet<_> = self
            .channels
            .iter()
            .filter(|c| c.subchannel_index == 0)
            .map(|c| (c.interface_type, c.instance))
            .collect();
        for c in &self.channels {
            if !relids.insert(c.relid) {
                out.push(VmbusProblem::DuplicateRelid(c.relid));
            }
            if !keys.insert((c.interface_type, c.instance, c.subchannel_index)) {
                out.push(VmbusProblem::DuplicateChannel(c.relid));
            }
            if c.subchannel_index != 0 && !primaries.contains(&(c.interface_type, c.instance)) {
                out.push(VmbusProblem::SubchannelWithoutPrimary(c.relid));
            }
            if let Some(id) = c.monitor_id {
                if id >= MONITOR_IDS {
                    out.push(VmbusProblem::MonitorIdOutOfRange(c.relid));
                } else if !monitors.insert(id) {
                    out.push(VmbusProblem::DuplicateMonitorId(c.relid));
                }
            }
        }
        let mut gpadls = std::collections::BTreeMap::new();
        for g in &self.gpadls {
            if gpadls.insert(g.id, g).is_some() {
                out.push(VmbusProblem::DuplicateGpadl(g.id));
            }
            if !relids.contains(&g.relid) {
                out.push(VmbusProblem::GpadlWithoutChannel(g.id));
            }
        }
        for c in &self.channels {
            let Some(open) = c.open else { continue };
            match gpadls.get(&open.ring_gpadl) {
                None => out.push(VmbusProblem::RingGpadlMissing(c.relid)),
                Some(g) if g.relid != c.relid => {
                    out.push(VmbusProblem::RingGpadlOfOtherChannel(c.relid));
                }
                Some(g) => {
                    let offset = u64::from(open.downstream_page_offset);
                    if offset < 2 || g.page_count().saturating_sub(offset) < 2 {
                        out.push(VmbusProblem::RingOffsetOutside(c.relid));
                    }
                }
            }
        }
        for gpa in self.monitor_pages.into_iter().flatten() {
            if gpa % PAGE_LEN as u64 != 0 {
                out.push(VmbusProblem::MonitorPageUnaligned(gpa));
            }
        }
        if self.version.is_none() && !(self.channels.is_empty() && self.gpadls.is_empty()) {
            out.push(VmbusProblem::NotConnected);
        }
        out
    }
}
