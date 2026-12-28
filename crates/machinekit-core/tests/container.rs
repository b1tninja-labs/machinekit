//! The `mkstate` container through the public API.

use machinekit_core::container::{Container, ENTRY_LEN, HEADER_LEN, Section, crc32c};
use machinekit_core::{Error, Limits};

/// An id this version does not know.
const UNKNOWN: u32 = 0x8000_0001;

fn fixture() -> Vec<u8> {
    let container = Container {
        minor: 2,
        sections: vec![
            Section::new(1, true, b"manifest"),
            Section::new(3, true, &[0xAA; 5]),
            Section::new(UNKNOWN, false, b"later"),
            Section::new(6, false, b""),
        ],
    };
    container.to_bytes(&Limits::default()).unwrap()
}

/// Offset of a field in directory entry `index`.
fn entry(index: usize, field: usize) -> usize {
    HEADER_LEN + index * ENTRY_LEN + field
}

fn patched(at: usize, value: &[u8]) -> Vec<u8> {
    let mut bytes = fixture();
    bytes[at..at + value.len()].copy_from_slice(value);
    bytes
}

fn refusal(bytes: &[u8]) -> String {
    Container::parse(bytes, &Limits::default())
        .unwrap_err()
        .to_string()
}

#[test]
fn crc32c_known_answers() {
    // RFC 7143 appendix A.4 lists the CRC bytes in the order they are sent.
    let up: Vec<u8> = (0..32).collect();
    let down: Vec<u8> = (0..32).rev().collect();
    assert_eq!(crc32c(&[0; 32]).to_le_bytes(), [0xaa, 0x36, 0x91, 0x8a]);
    assert_eq!(crc32c(&[0xff; 32]).to_le_bytes(), [0x43, 0xab, 0xa8, 0x62]);
    assert_eq!(crc32c(&up).to_le_bytes(), [0x4e, 0x79, 0xdd, 0x46]);
    assert_eq!(crc32c(&down).to_le_bytes(), [0x5c, 0xdb, 0x3f, 0x11]);
    assert_eq!(crc32c(b""), 0);
}

#[test]
fn roundtrip() {
    let bytes = fixture();
    let parsed = Container::parse(&bytes, &Limits::default()).unwrap();
    assert_eq!(parsed.minor, 2);
    let ids: Vec<u32> = parsed.sections.iter().map(|s| s.id).collect();
    assert_eq!(ids, [1, 3, UNKNOWN, 6]);
    assert_eq!(parsed.section(1).unwrap().body, b"manifest");
    // The unknown optional section survives being read and written again.
    let unknown = parsed.section(UNKNOWN).unwrap();
    assert!(!unknown.required);
    assert_eq!(unknown.body, b"later");
    assert_eq!(parsed.to_bytes(&Limits::default()).unwrap(), bytes);

    let empty = Container::default().to_bytes(&Limits::default()).unwrap();
    assert_eq!(empty.len(), HEADER_LEN);
    let parsed = Container::parse(&empty, &Limits::default()).unwrap();
    assert_eq!(parsed.sections.len(), 0);
}

/// The bytes `docs/formats.md` §4 describes, written out by hand.
#[test]
fn layout() {
    let container = Container {
        minor: 0x0201,
        sections: vec![Section::new(3, true, b"123456789")],
    };
    let mut want = Vec::new();
    want.extend_from_slice(b"MKSTATE\0");
    want.extend_from_slice(&[1, 0, 0x01, 0x02]); // major, minor
    want.extend_from_slice(&[1, 0, 0, 0]); // section count
    want.extend_from_slice(&[65, 0, 0, 0, 0, 0, 0, 0]); // total length
    want.extend_from_slice(&[3, 0, 0, 0]); // id
    want.extend_from_slice(&[1, 0, 0, 0]); // flags: required
    want.extend_from_slice(&[56, 0, 0, 0, 0, 0, 0, 0]); // offset
    want.extend_from_slice(&[9, 0, 0, 0, 0, 0, 0, 0]); // length
    want.extend_from_slice(&[0x83, 0x92, 0x06, 0xE3]); // CRC-32C of the body
    want.extend_from_slice(&[0; 4]); // reserved
    want.extend_from_slice(b"123456789");
    assert_eq!(container.to_bytes(&Limits::default()).unwrap(), want);
    let parsed = Container::parse(&want, &Limits::default()).unwrap();
    assert_eq!(parsed.minor, 0x0201);
    assert_eq!(parsed.section(3).unwrap().body, b"123456789");
}

#[test]
fn hostile() {
    let bytes = fixture();
    for end in 0..bytes.len() {
        let result = Container::parse(&bytes[..end], &Limits::default());
        assert!(result.is_err(), "prefix of {end} bytes was accepted");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(refusal(&longer).contains("bytes follow"));

    assert!(refusal(&patched(0, b"X")).contains("not an mkstate"));
    assert!(refusal(&patched(8, &[9])).contains("major version"));
    assert!(refusal(&patched(12, &u32::MAX.to_le_bytes())).contains("max_count"));
    assert!(refusal(&patched(12, &1000_u32.to_le_bytes())).contains("section directory"));

    let first = HEADER_LEN + 4 * ENTRY_LEN;
    let second = (first as u64).to_le_bytes();
    // Both entries cover the same bytes, each with a matching CRC.
    let mut overlap = patched(entry(1, 8), &second);
    let crc = crc32c(&overlap[first..first + 5]).to_le_bytes();
    overlap[entry(1, 24)..entry(1, 28)].copy_from_slice(&crc);
    assert!(refusal(&overlap).contains("overlap"));

    let into_directory = patched(entry(0, 8), &0_u64.to_le_bytes());
    assert!(refusal(&into_directory).contains("inside the directory"));
    for offset in [bytes.len() as u64, u64::MAX] {
        let outside = patched(entry(0, 8), &offset.to_le_bytes());
        assert!(refusal(&outside).contains("outside the file"));
    }
    let too_long = patched(entry(0, 16), &(1_u64 << 20).to_le_bytes());
    assert!(refusal(&too_long).contains("outside the file"));
    let huge = patched(entry(0, 16), &u64::MAX.to_le_bytes());
    assert!(refusal(&huge).contains("max_alloc"));

    assert!(refusal(&patched(first, b"M")).contains("CRC-32C"));
    assert!(refusal(&patched(entry(2, 4), &[1])).contains("unknown required"));
    assert!(refusal(&patched(entry(1, 0), &[1])).contains("repeated"));
    assert!(refusal(&patched(entry(0, 4), &[3])).contains("flag bit"));
    assert!(refusal(&patched(entry(0, 28), &[1])).contains("reserved"));
}

#[test]
fn limits_are_enforced_by_reader_and_writer() {
    let bytes = fixture();
    let parsed = Container::parse(&bytes, &Limits::default()).unwrap();
    let base = Limits::default();
    for (name, limits) in [
        (
            "max_input",
            Limits {
                max_input: bytes.len() as u64 - 1,
                ..base
            },
        ),
        (
            "max_count",
            Limits {
                max_count: 3,
                ..base
            },
        ),
        (
            "max_alloc",
            Limits {
                max_alloc: 7,
                ..base
            },
        ),
    ] {
        for error in [
            Container::parse(&bytes, &limits).unwrap_err(),
            parsed.to_bytes(&limits).unwrap_err(),
        ] {
            assert!(
                matches!(error, Error::Limit { limit, .. } if limit == name),
                "{name}: {error}"
            );
        }
    }
}

#[test]
fn writer_refuses_what_the_reader_would() {
    for sections in [
        vec![Section::new(UNKNOWN, true, b"")],
        vec![Section::new(1, true, b""), Section::new(1, false, b"")],
    ] {
        let container = Container { minor: 0, sections };
        assert!(container.to_bytes(&Limits::default()).is_err());
    }
}

#[test]
fn every_bit_flip_is_survived() {
    let bytes = fixture();
    let bodies = HEADER_LEN + 4 * ENTRY_LEN;
    for at in 0..bytes.len() {
        for bit in 0..8 {
            let mut flipped = bytes.clone();
            flipped[at] ^= 1 << bit;
            let result = Container::parse(&flipped, &Limits::default());
            if at >= bodies {
                assert!(result.is_err(), "body flip at {at} bit {bit} was accepted");
            }
        }
    }
}

/// A container written by hand: each entry is `(id, offset, length, crc)`, then `tail` as the rest of the file.
fn by_hand(entries: &[(u32, u64, u64, u32)], tail: &[u8]) -> Vec<u8> {
    let total = HEADER_LEN + entries.len() * ENTRY_LEN + tail.len();
    let mut bytes = b"MKSTATE\0".to_vec();
    bytes.extend_from_slice(&[1, 0, 0, 0]);
    bytes.extend_from_slice(&u32::try_from(entries.len()).unwrap().to_le_bytes());
    bytes.extend_from_slice(&(total as u64).to_le_bytes());
    for &(id, offset, length, crc) in entries {
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&[0; 4]);
        bytes.extend_from_slice(&offset.to_le_bytes());
        bytes.extend_from_slice(&length.to_le_bytes());
        bytes.extend_from_slice(&crc.to_le_bytes());
        bytes.extend_from_slice(&[0; 4]);
    }
    bytes.extend_from_slice(tail);
    bytes
}

/// No CRC is computed until the whole directory has been accepted: every CRC here is wrong, and the refusal is the
/// directory's. Otherwise many entries naming one large body cost its length each.
#[test]
fn the_directory_is_checked_before_any_crc() {
    let start = (HEADER_LEN + 2 * ENTRY_LEN) as u64;
    let overlap = by_hand(&[(100, start, 4, 1), (101, start, 4, 1)], b"body");
    assert!(refusal(&overlap).contains("overlap"));
    let outside = by_hand(&[(100, start, 4, 1), (101, start, 5, 1)], b"body");
    assert!(refusal(&outside).contains("outside the file"));
    let repeated = by_hand(&[(100, start, 4, 1), (100, start + 4, 0, 0)], b"body");
    assert!(refusal(&repeated).contains("repeated"));
}

/// Neither the reader nor the writer may take time quadratic in the section count, whatever order the ids are in.
#[test]
fn descending_ids_are_not_quadratic() {
    let count = Limits::default().max_count;
    let count = u32::try_from(count).unwrap();
    let start = HEADER_LEN as u64 + u64::from(count) * ENTRY_LEN as u64;
    let entries: Vec<_> = (0..count).rev().map(|i| (100 + i, start, 0, 0)).collect();
    let bytes = by_hand(&entries, b"");
    let began = std::time::Instant::now();
    let parsed = Container::parse(&bytes, &Limits::default()).unwrap();
    assert_eq!(parsed.to_bytes(&Limits::default()).unwrap(), bytes);
    let took = began.elapsed();
    assert!(took.as_secs() < 30, "{took:?}");
}

/// Bytes after the directory that no body covers would be lost by writing the container again.
#[test]
fn uncovered_bytes_are_refused() {
    let start = (HEADER_LEN + 2 * ENTRY_LEN) as u64;
    let (ab, cd) = (crc32c(b"ab"), crc32c(b"cd"));
    for (name, entries, tail) in [
        (
            "before",
            [(100, start + 1, 2, ab), (101, start + 3, 2, cd)],
            &b"xabcd"[..],
        ),
        (
            "between",
            [(100, start, 2, ab), (101, start + 3, 2, cd)],
            b"abxcd",
        ),
        (
            "after",
            [(100, start, 2, ab), (101, start + 2, 2, cd)],
            b"abcdx",
        ),
        ("all", [(100, start, 0, 0), (101, start, 0, 0)], b"x"),
    ] {
        let reason = refusal(&by_hand(&entries, tail));
        assert!(reason.contains("belong to no section"), "{name}: {reason}");
    }
    // Bodies need not be in directory order, and an empty one may name any place in the bodies.
    let swapped = by_hand(&[(100, start + 2, 2, cd), (101, start, 2, ab)], b"abcd");
    assert!(Container::parse(&swapped, &Limits::default()).is_ok());
    let empty = by_hand(&[(100, start + 1, 0, 0), (101, start, 2, ab)], b"ab");
    assert!(Container::parse(&empty, &Limits::default()).is_ok());
}
