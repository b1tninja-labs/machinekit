//! ROADMAP M1: `VMBus` state.

use machinekit_core::{Error, Limits};
use machinekit_model::vmbus::{
    Channel, GpaRange, Gpadl, Guid, MonitorPage, MonitorParameter, OpenChannel, ProtocolVersion,
    VmbusProblem, VmbusState,
};

fn channel(relid: u32, instance: u8, subchannel_index: u16) -> Channel {
    Channel {
        relid,
        interface_type: Guid([1; 16]),
        instance: Guid([instance; 16]),
        subchannel_index,
        flags: 0,
        mmio_megabytes: 0,
        monitor_id: None,
        connection_id: 0x2001,
        open: None,
    }
}

fn gpadl(id: u32, relid: u32, pages: u64) -> Gpadl {
    Gpadl {
        id,
        relid,
        ranges: vec![GpaRange {
            byte_count: u32::try_from(pages * 4096).unwrap(),
            byte_offset: 0,
            pfns: (0..pages).collect(),
        }],
    }
}

fn open(ring_gpadl: u32, downstream_page_offset: u32) -> OpenChannel {
    OpenChannel {
        open_id: 1,
        ring_gpadl,
        downstream_page_offset,
        target_vp: 0,
    }
}

fn good() -> VmbusState {
    let mut first = channel(1, 2, 0);
    first.monitor_id = Some(0);
    first.open = Some(open(10, 2));
    VmbusState {
        version: Some(ProtocolVersion::new(5, 3)),
        monitor_pages: Some([0x1000, 0x2000]),
        channels: vec![first, channel(2, 2, 1)],
        gpadls: vec![gpadl(10, 1, 4)],
    }
}

#[test]
fn state() {
    let state = good();
    assert_eq!(state.problems(), []);
    assert_eq!(state.channel(2).unwrap().subchannel_index, 1);
    assert_eq!(state.gpadl(10).unwrap().page_count(), 4);
    let version = state.version.unwrap();
    assert_eq!(
        (version.0, version.major(), version.minor()),
        (0x0005_0003, 5, 3)
    );
    assert!(ProtocolVersion::KNOWN.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(VmbusState::default().problems(), []);
}

#[test]
fn every_problem_is_named() {
    use VmbusProblem as P;
    let mut state = good();
    state.version = None;
    state.monitor_pages = Some([0x1000, 0x2001]);
    let mut duplicate = channel(1, 2, 0);
    duplicate.monitor_id = Some(0);
    let mut orphan = channel(3, 4, 1);
    orphan.monitor_id = Some(128);
    let mut missing = channel(4, 5, 0);
    missing.open = Some(open(99, 1));
    let mut other = channel(5, 6, 0);
    other.open = Some(open(10, 1));
    let mut outside = channel(6, 7, 0);
    outside.open = Some(open(11, 2));
    state
        .channels
        .extend([duplicate, orphan, missing, other, outside]);
    state
        .gpadls
        .extend([gpadl(11, 6, 2), gpadl(12, 50, 1), gpadl(12, 1, 1)]);
    assert_eq!(
        state.problems(),
        [
            P::DuplicateRelid(1),
            P::DuplicateChannel(1),
            P::DuplicateMonitorId(1),
            P::SubchannelWithoutPrimary(3),
            P::MonitorIdOutOfRange(3),
            P::GpadlWithoutChannel(12),
            P::DuplicateGpadl(12),
            P::RingGpadlMissing(4),
            P::RingGpadlOfOtherChannel(5),
            P::RingOffsetOutside(6),
            P::MonitorPageUnaligned(0x2001),
            P::NotConnected,
        ]
    );
}

/// `linuxhv:vmbus§1`: each of the two rings is a header page followed by the ring's own memory.
#[test]
fn each_ring_needs_its_header_and_a_data_page() {
    for (offset, fits) in [(0, false), (1, false), (2, true), (3, false), (4, false)] {
        let mut state = good();
        state.channels[0].open = Some(open(10, offset));
        let want: &[VmbusProblem] = if fits {
            &[]
        } else {
            &[VmbusProblem::RingOffsetOutside(1)]
        };
        assert_eq!(state.problems(), want, "offset {offset} of 4 pages");
    }
}

/// `linuxsrc:include/linux/hyperv.h@ffc253263a13§block_VERSION_WS2008`.
#[test]
fn known_versions() {
    assert_eq!(
        ProtocolVersion::KNOWN.map(|v| v.0),
        [
            0x0000_000D,
            0x0001_0001,
            0x0002_0004,
            0x0003_0000,
            0x0004_0000,
            0x0004_0001,
            0x0005_0000,
            0x0005_0001,
            0x0005_0002,
            0x0005_0003,
        ]
    );
}

fn range_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    // 8192 bytes starting 16 bytes into a page touch three pages.
    for word in [8192_u32, 16] {
        out.extend(word.to_le_bytes());
    }
    for pfn in [7_u64, 8, 9] {
        out.extend(pfn.to_le_bytes());
    }
    for word in [4096_u32, 0] {
        out.extend(word.to_le_bytes());
    }
    out.extend(20_u64.to_le_bytes());
    out
}

#[test]
fn range_list() {
    let limits = Limits::default();
    let bytes = range_bytes();
    let ranges = GpaRange::parse_list(&bytes, 2, &limits).unwrap();
    assert_eq!(ranges[0].pfns, [7, 8, 9]);
    assert_eq!((ranges[0].byte_count, ranges[0].byte_offset), (8192, 16));
    assert_eq!(ranges[1].pfns, [20]);
    for len in 0..bytes.len() {
        assert!(
            matches!(
                GpaRange::parse_list(&bytes[..len], 2, &limits),
                Err(Error::Truncated { .. })
            ),
            "{len}"
        );
    }
    // Trailing bytes, an empty range, an offset of a whole page.
    let invalid = |bytes: &[u8], count| {
        matches!(
            GpaRange::parse_list(bytes, count, &limits),
            Err(Error::Invalid { .. })
        )
    };
    assert!(invalid(&bytes, 1));
    assert!(invalid(&[0; 8], 1));
    let mut far = bytes.clone();
    far[4..8].copy_from_slice(&4096_u32.to_le_bytes());
    assert!(invalid(&far, 2));
}

#[test]
fn range_list_limits() {
    let bytes = range_bytes();
    let base = Limits::default();
    for limits in [
        Limits {
            max_count: 1,
            ..base
        },
        Limits {
            max_count: 2,
            ..base
        },
        Limits {
            max_input: 8,
            ..base
        },
        Limits {
            max_total_alloc: 8,
            ..base
        },
    ] {
        assert!(matches!(
            GpaRange::parse_list(&bytes, 2, &limits),
            Err(Error::Limit { .. })
        ));
    }
    // A length of 4 GiB in eight bytes of input is refused before anything is allocated for it.
    let mut huge = u32::MAX.to_le_bytes().to_vec();
    huge.extend(0_u32.to_le_bytes());
    assert!(matches!(
        GpaRange::parse_list(&huge, 1, &base),
        Err(Error::Limit { .. } | Error::Truncated { .. })
    ));
}

#[test]
fn monitor_page() {
    let limits = Limits::default();
    let mut bytes = vec![0; 4097];
    bytes[0] = 0xF5;
    bytes[16..20].copy_from_slice(&0xAA_u32.to_le_bytes());
    bytes[20..24].copy_from_slice(&0xBB_u32.to_le_bytes());
    // Monitor id 33: group 1, bit 1.
    bytes[576 + 66..576 + 68].copy_from_slice(&500_u16.to_le_bytes());
    bytes[1088 + 264..1088 + 268].copy_from_slice(&0x2002_u32.to_le_bytes());
    bytes[1088 + 268..1088 + 270].copy_from_slice(&9_u16.to_le_bytes());
    let page = MonitorPage::from_bytes(&bytes[..4096], &limits).unwrap();
    assert_eq!(page.group_enable(), 5);
    assert_eq!((page.pending(1), page.armed(1)), (Some(0xAA), Some(0xBB)));
    assert_eq!(page.pending(4), None);
    assert_eq!(page.latency(33), Some(500));
    assert_eq!(
        page.parameter(33),
        Some(MonitorParameter {
            connection_id: 0x2002,
            flag_number: 9
        })
    );
    assert_eq!(page.parameter(128), None);
    assert_eq!(page.as_bytes().as_slice(), &bytes[..4096]);
    for len in 0..4096 {
        assert!(matches!(
            MonitorPage::from_bytes(&bytes[..len], &limits),
            Err(Error::Truncated { .. })
        ));
    }
    assert!(MonitorPage::from_bytes(&bytes, &limits).is_err());
}
