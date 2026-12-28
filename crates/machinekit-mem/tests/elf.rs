//! ELF core files built by hand from the gABI field order, including malformed ones. No producer's file is used.
//!
//! [`open`] makes both readers of each file and requires the same answer of them.

use std::cell::Cell;
use std::io;

use machinekit_core::{Error, Limits};
use machinekit_mem::{ElfCoreMemory, ElfCoreSource, ElfSourceError, GuestMemory, Hole, ReadAt};

/// One program header and the file bytes it points to.
#[derive(Clone, Copy)]
struct Seg {
    kind: u32,
    paddr: u64,
    data: &'static [u8],
    memsz: u64,
}

const fn load(paddr: u64, data: &'static [u8], memsz: u64) -> Seg {
    Seg {
        kind: 1,
        paddr,
        data,
        memsz,
    }
}

#[derive(Clone, Copy)]
struct Form {
    wide: bool,
    big: bool,
}

const FORMS: [Form; 4] = [
    Form {
        wide: true,
        big: false,
    },
    Form {
        wide: true,
        big: true,
    },
    Form {
        wide: false,
        big: false,
    },
    Form {
        wide: false,
        big: true,
    },
];
const LE64: Form = FORMS[0];

impl Form {
    fn put(self, out: &mut Vec<u8>, value: u64, width: usize) {
        if self.big {
            out.extend_from_slice(&value.to_be_bytes()[8 - width..]);
        } else {
            out.extend_from_slice(&value.to_le_bytes()[..width]);
        }
    }

    fn word(self) -> usize {
        if self.wide { 8 } else { 4 }
    }

    fn ehsize(self) -> usize {
        if self.wide { 64 } else { 52 }
    }

    fn phsize(self) -> usize {
        if self.wide { 56 } else { 32 }
    }

    /// Header, program headers, then each segment's bytes in order.
    fn core(self, segments: &[Seg]) -> Vec<u8> {
        let w = self.word();
        let mut out = b"\x7fELF".to_vec();
        out.extend([
            if self.wide { 2 } else { 1 },
            if self.big { 2 } else { 1 },
            1,
        ]);
        out.resize(16, 0);
        self.put(&mut out, 4, 2); // e_type
        self.put(&mut out, 62, 2); // e_machine
        self.put(&mut out, 1, 4); // e_version
        self.put(&mut out, 0, w); // e_entry
        self.put(&mut out, self.ehsize() as u64, w); // e_phoff
        self.put(&mut out, 0, w); // e_shoff
        self.put(&mut out, 0, 4); // e_flags
        self.put(&mut out, self.ehsize() as u64, 2);
        self.put(&mut out, self.phsize() as u64, 2);
        self.put(&mut out, segments.len() as u64, 2);
        self.put(&mut out, 0, 6); // e_shentsize, e_shnum, e_shstrndx
        assert_eq!(out.len(), self.ehsize());
        let mut offset = self.ehsize() + segments.len() * self.phsize();
        for s in segments {
            self.put(&mut out, u64::from(s.kind), 4);
            if self.wide {
                self.put(&mut out, 6, 4); // p_flags
            }
            self.put(&mut out, offset as u64, w);
            self.put(&mut out, 0xDEAD_0000, w); // p_vaddr, which must not be used
            self.put(&mut out, s.paddr, w);
            self.put(&mut out, s.data.len() as u64, w);
            self.put(&mut out, s.memsz, w);
            if !self.wide {
                self.put(&mut out, 6, 4); // p_flags
            }
            self.put(&mut out, 0, w); // p_align
            offset += s.data.len();
        }
        for s in segments {
            out.extend_from_slice(s.data);
        }
        out
    }
}

/// Where the fields of the first program header of a class 64 file are.
const PH: usize = 64;
const P_OFFSET: usize = PH + 8;
const P_PADDR: usize = PH + 24;
const P_FILESZ: usize = PH + 32;
const P_MEMSZ: usize = PH + 40;

fn patch(bytes: &mut [u8], at: usize, value: u64, width: usize) {
    bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
}

/// The reader over the bytes, after checking that the reader over a source agrees with it: the same refusal, or
/// the same bytes and holes at every probed address.
fn open<'a>(bytes: &'a [u8], limits: &Limits) -> Result<ElfCoreMemory<'a>, Error> {
    let whole = ElfCoreMemory::new(bytes, limits);
    let lazy = match ElfCoreSource::new(bytes, limits) {
        Ok(lazy) => Ok(lazy),
        Err(ElfSourceError::Format(error)) => Err(error),
        Err(ElfSourceError::Io(error)) => panic!("{error}"),
    };
    match (&whole, &lazy) {
        (Ok(whole), Ok(lazy)) => {
            for gpa in [0, 1, 0x10, 0xFFE, 0x1000, 0x1004, 0x2000, u64::MAX - 32] {
                let (mut a, mut b) = ([0xAA; 32], [0x55; 32]);
                assert_eq!(whole.read(gpa, &mut a), lazy.read(gpa, &mut b), "{gpa:#x}");
                assert_eq!(a, b, "{gpa:#x}");
            }
        }
        (Err(a), Err(b)) => assert_eq!(a, b),
        _ => panic!(
            "the readers disagree: {:?} and {:?}",
            whole.as_ref().err(),
            lazy.as_ref().err()
        ),
    }
    whole
}

fn parse(bytes: &[u8]) -> Result<(), Error> {
    open(bytes, &Limits::default()).map(|_| ())
}

fn field(bytes: &[u8]) -> &'static str {
    match parse(bytes) {
        Err(Error::Invalid { field, .. } | Error::Truncated { field, .. }) => field,
        other => panic!("{other:?}"),
    }
}

#[test]
fn reads_segments_by_physical_address_and_reports_holes() {
    let note = Seg {
        kind: 4,
        paddr: 0x1000,
        data: &[0xEE; 3],
        memsz: 3,
    };
    for form in FORMS {
        // Out of address order; a tail without file bytes; a segment with none at all.
        let file = form.core(&[
            load(0x1008, &[5, 6], 2),
            note,
            load(0x1000, &[1, 2], 4),
            load(0x100A, &[], 2),
            load(0x1004, &[3, 4], 2),
        ]);
        let memory = open(&file, &Limits::default()).unwrap();
        let mut buf = [0xAA; 16];
        let holes = memory.read(0xFFE, &mut buf).unwrap();
        assert_eq!(buf, [0, 0, 1, 2, 0, 0, 3, 4, 0, 0, 5, 6, 0, 0, 0, 0]);
        assert_eq!(
            holes,
            [
                Hole { gpa: 0xFFE, len: 2 },
                Hole {
                    gpa: 0x1002,
                    len: 2
                },
                Hole {
                    gpa: 0x1006,
                    len: 2
                },
                Hole {
                    gpa: 0x100A,
                    len: 4
                },
            ]
        );
    }
}

#[test]
fn no_load_segment_is_all_hole() {
    let file = LE64.core(&[]);
    let memory = open(&file, &Limits::default()).unwrap();
    let mut buf = [1; 4];
    assert_eq!(memory.read(0, &mut buf).unwrap(), [Hole { gpa: 0, len: 4 }]);
    assert_eq!(buf, [0; 4]);
}

#[test]
fn every_truncation_is_refused() {
    for form in FORMS {
        let file = form.core(&[load(0, &[1, 2], 2), load(0x10, &[3], 8)]);
        parse(&file).unwrap();
        for n in 0..file.len() {
            assert!(
                matches!(parse(&file[..n]), Err(Error::Truncated { .. })),
                "{n}"
            );
        }
    }
}

#[test]
fn every_bit_flip_is_answered() {
    for form in FORMS {
        let file = form.core(&[load(0, &[1, 2], 2), load(0x10, &[3], 8)]);
        for bit in 0..file.len() * 8 {
            let mut bad = file.clone();
            bad[bit / 8] ^= 1 << (bit % 8);
            if let Ok(memory) = open(&bad, &Limits::default()) {
                memory.read(0, &mut [0; 32]).unwrap();
            }
        }
    }
}

#[test]
fn refuses_what_is_not_a_core_file() {
    let good = LE64.core(&[load(0, &[1], 1)]);
    for (at, value, name) in [
        (0, 0, "e_ident magic"),
        (4, 3, "EI_CLASS"),
        (5, 0, "EI_DATA"),
        (6, 2, "EI_VERSION"),
        (16, 2, "e_type"),
        (20, 0, "e_version"),
        (32, 8, "e_phoff"),
        (54, 55, "e_phentsize"),
    ] {
        let mut bad = good.clone();
        bad[at] = value;
        assert_eq!(field(&bad), name);
    }
}

fn overlap_reason(segments: &[Seg]) -> &'static str {
    match parse(&LE64.core(segments)) {
        Err(Error::Invalid {
            field: "p_paddr",
            reason,
            ..
        }) => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn accepts_overlap_that_agrees() {
    for form in FORMS {
        let file = form.core(&[
            load(0x1000, &[1, 2, 3, 4], 4),
            // Inside the first, then across its end, then the same again.
            load(0x1001, &[2, 3], 2),
            load(0x1002, &[3, 4, 5], 3),
            load(0x1002, &[3, 4, 5], 3),
            // Across two pieces of what is already there.
            load(0x1003, &[4, 5, 6], 3),
            // Neither holds a byte at any shared address.
            load(0x2000, &[7], 4),
            load(0x2002, &[], 4),
        ]);
        let memory = open(&file, &Limits::default()).unwrap();
        let mut buf = [0xAA; 8];
        let holes = memory.read(0x1000, &mut buf).unwrap();
        assert_eq!(buf, [1, 2, 3, 4, 5, 6, 0, 0]);
        assert_eq!(
            holes,
            [Hole {
                gpa: 0x1006,
                len: 2
            }]
        );
        assert_eq!(
            memory.read(0x2000, &mut buf).unwrap(),
            [Hole {
                gpa: 0x2001,
                len: 7
            }]
        );
    }
}

#[test]
fn refuses_overlap_that_disagrees() {
    let bytes = "segment overlaps another segment with different bytes";
    let held = "segment overlaps another segment that holds other addresses";
    let base = load(0, &[1, 2], 4);
    for second in [load(1, &[9], 1), load(0, &[1, 9], 4)] {
        assert_eq!(overlap_reason(&[base, second]), bytes, "{}", second.paddr);
    }
    // One holds a byte where the other holds none, in either order of the program headers.
    for second in [
        load(0, &[], 1),
        load(0, &[1], 4),
        load(2, &[3], 1),
        load(0, &[1, 2, 3], 4),
    ] {
        assert_eq!(overlap_reason(&[base, second]), held, "{}", second.paddr);
        assert_eq!(overlap_reason(&[second, base]), held, "{}", second.paddr);
    }
    // A difference in the second of two pieces already there.
    let segments = [
        load(0, &[1, 2], 2),
        load(1, &[2, 3], 2),
        load(0, &[1, 2, 9], 3),
    ];
    assert_eq!(overlap_reason(&segments), bytes);
}

#[test]
fn overlaps_that_reuse_file_bytes_are_bounded() {
    // Segments at successive addresses that all point at the same run of zeros in the file.
    let shared = |count: u64| {
        let mut segments = vec![load(0, &[0; 200], 200)];
        segments.extend((1..count).map(|i| load(i, &[], 200)));
        let mut file = LE64.core(&segments);
        let data = file.len() as u64 - 200;
        for i in 1..usize::try_from(count).unwrap() {
            patch(&mut file, P_OFFSET + i * 56, data, 8);
            patch(&mut file, P_FILESZ + i * 56, 200, 8);
        }
        file
    };
    parse(&shared(3)).unwrap();
    assert!(matches!(
        parse(&shared(50)),
        Err(Error::Invalid {
            reason: "overlapping segments take too long to compare",
            ..
        })
    ));
}

#[test]
fn refuses_overflow_and_accepts_touching() {
    // Touching is not overlapping, and an empty segment occupies nothing.
    parse(&LE64.core(&[load(0, &[1], 4), load(4, &[2], 1), load(2, &[], 0)])).unwrap();

    let good = LE64.core(&[load(0, &[1, 2], 2)]);
    for (at, value, name) in [
        (P_PADDR, u64::MAX, "p_paddr"),
        (P_MEMSZ, 1, "p_filesz"),
        (P_OFFSET, u64::MAX, "segment data"),
        (P_FILESZ, 3, "p_filesz"),
    ] {
        let mut bad = good.clone();
        patch(&mut bad, at, value, 8);
        assert_eq!(field(&bad), name);
    }
    let mut bad = good.clone();
    patch(&mut bad, 32, u64::MAX, 8);
    assert_eq!(field(&bad), "program header table");

    // The last byte of the address space cannot be a segment's: the exclusive end must fit.
    parse(&LE64.core(&[load(u64::MAX - 1, &[1], 1)])).unwrap();
    assert_eq!(field(&LE64.core(&[load(u64::MAX, &[1], 1)])), "p_paddr");
}

/// A class 64 file with `e_phnum` `PN_XNUM` and a section header 0 that says `count`.
fn extended(count: u64) -> Vec<u8> {
    let mut file = LE64.core(&[]);
    let shoff = file.len();
    file.resize(shoff + 64, 0);
    patch(&mut file, shoff + 44, count, 4);
    patch(&mut file, 40, shoff as u64, 8);
    patch(&mut file, 56, 0xFFFF, 2);
    patch(&mut file, 58, 64, 2);
    let phoff = file.len();
    patch(&mut file, 32, phoff as u64, 8);
    file
}

#[test]
fn extended_program_header_count() {
    let count = 0x1_0000_u64;
    let mut file = extended(count);
    let table = file.len();
    file.resize(table + usize::try_from(count).unwrap() * 56, 0);
    // One load segment, last in the table: one byte of memory and none of it in the file.
    let last = file.len() - 56;
    patch(&mut file, last, 1, 4);
    patch(&mut file, last + 40, 1, 8);
    parse(&file).unwrap();
    // It was read: give it more file bytes than memory.
    patch(&mut file, last + 32, 2, 8);
    assert_eq!(field(&file), "p_filesz");

    assert_eq!(field(&extended(0xFFFE)), "sh_info");
    let mut no_section = extended(count);
    patch(&mut no_section, 40, 0, 8);
    assert_eq!(field(&no_section), "e_shoff");
    // A count far past the input is refused before anything is allocated for it.
    assert_eq!(field(&extended(0x10_0000)), "program header table");
    assert!(matches!(
        parse(&extended(u64::from(u32::MAX))),
        Err(Error::Limit {
            limit: "max_count",
            ..
        })
    ));
}

#[test]
fn limits_are_applied() {
    let file = LE64.core(&[load(0, &[1], 1), load(8, &[2], 1)]);
    let base = Limits::default();
    for (name, limits) in [
        (
            "max_input",
            Limits {
                max_input: file.len() as u64 - 1,
                ..base
            },
        ),
        (
            "max_count",
            Limits {
                max_count: 1,
                ..base
            },
        ),
        (
            "max_alloc",
            Limits {
                max_alloc: 8,
                ..base
            },
        ),
        (
            "max_total_alloc",
            Limits {
                // Room for the segment list and not also for the range list.
                max_total_alloc: 100,
                ..base
            },
        ),
    ] {
        let error = open(&file, &limits).unwrap_err();
        assert!(
            matches!(error, Error::Limit { limit, .. } if limit == name),
            "{name}: {error}"
        );
    }
}

/// A file of any length that is not held in memory: `head`, then bytes that repeat every 251. It counts what is
/// read from it.
struct Synthetic {
    head: Vec<u8>,
    size: u64,
    /// One byte that is not what the pattern says.
    flipped: Option<u64>,
    /// Reads that reach this offset fail.
    broken: Cell<u64>,
    read: Cell<u64>,
}

impl Synthetic {
    /// `segments` as `(p_paddr, p_offset, length)`, each as long in memory as in the file.
    fn new(size: u64, segments: &[(u64, u64, u64)]) -> Self {
        let headers: Vec<Seg> = segments.iter().map(|s| load(s.0, &[], 0)).collect();
        let mut head = LE64.core(&headers);
        for (i, &(_, offset, len)) in segments.iter().enumerate() {
            patch(&mut head, P_OFFSET + i * 56, offset, 8);
            patch(&mut head, P_FILESZ + i * 56, len, 8);
            patch(&mut head, P_MEMSZ + i * 56, len, 8);
        }
        Self {
            head,
            size,
            flipped: None,
            broken: Cell::new(u64::MAX),
            read: Cell::new(0),
        }
    }

    fn byte(&self, at: u64) -> u8 {
        let index = usize::try_from(at).unwrap_or(usize::MAX);
        let byte = self
            .head
            .get(index)
            .copied()
            .unwrap_or_else(|| u8::try_from(at % 251).unwrap());
        byte ^ u8::from(self.flipped == Some(at))
    }
}

impl ReadAt for Synthetic {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let end = offset + buf.len() as u64;
        if end > self.size || end > self.broken.get() {
            return Err(io::Error::other("broken"));
        }
        for (i, byte) in buf.iter_mut().enumerate() {
            *byte = self.byte(offset + i as u64);
        }
        self.read.set(self.read.get() + buf.len() as u64);
        Ok(())
    }
}

/// The ELF header and `count` program headers.
const fn headers(count: u64) -> u64 {
    64 + 56 * count
}

#[test]
fn a_large_file_is_not_read_whole() {
    const GIB: u64 = 1 << 30;
    let file = Synthetic::new(9 * GIB, &[(0, 4096, 4 * GIB), (8 * GIB, 5 * GIB, 4 * GIB)]);
    // Nothing here grows with the file.
    let limits = Limits {
        max_alloc: 4096,
        max_total_alloc: 4096,
        ..Limits::default()
    };
    let memory = ElfCoreSource::new(&file, &limits).unwrap();
    assert_eq!(file.read.get(), headers(2));

    let mut buf = [0; 16];
    assert_eq!(memory.read(8 * GIB + 3 * GIB, &mut buf).unwrap(), []);
    let expected: Vec<u8> = (0..16).map(|i| file.byte(8 * GIB + i)).collect();
    assert_eq!(buf, expected[..]);
    assert_eq!(file.read.get(), headers(2) + 16);
    // Across the end of a segment: only the bytes it holds are read.
    assert_eq!(
        memory.read(4 * GIB - 8, &mut buf).unwrap(),
        [Hole {
            gpa: 4 * GIB,
            len: 8
        }]
    );
    assert_eq!(file.read.get(), headers(2) + 24);
    assert!(memory.failure().is_none());

    // The size is checked before anything is read.
    let small = Limits {
        max_input: 9 * GIB - 1,
        ..limits
    };
    file.read.set(0);
    assert!(matches!(
        ElfCoreSource::new(&file, &small),
        Err(ElfSourceError::Format(Error::Limit {
            limit: "max_input",
            ..
        }))
    ));
    assert_eq!(file.read.get(), 0);
}

#[test]
fn a_source_compares_overlaps_in_pieces() {
    // Long enough to take several pieces; the places are a whole number of periods apart, so they agree.
    let (len, first) = (100_000, 1000);
    let second = first + 251 * 1000;
    let segments = [(0, first, len), (0, second, len)];
    let mut file = Synthetic::new(1 << 20, &segments);
    ElfCoreSource::new(&file, &Limits::default()).unwrap();
    assert_eq!(file.read.get(), headers(2) + 2 * len);
    // The last byte of the overlap counts.
    file.flipped = Some(second + len - 1);
    assert!(matches!(
        ElfCoreSource::new(&file, &Limits::default()),
        Err(ElfSourceError::Format(Error::Invalid {
            field: "p_paddr",
            reason: "segment overlaps another segment with different bytes",
            ..
        }))
    ));
    // The very same place in the file is not read to be compared.
    let same = Synthetic::new(1 << 20, &[(0, first, len), (0, first, len)]);
    ElfCoreSource::new(&same, &Limits::default()).unwrap();
    assert_eq!(same.read.get(), headers(2));
}

#[test]
fn a_source_that_fails_is_reported() {
    let segments = [(0, 1000, 64), (0, 1000 + 251, 64)];
    let file = Synthetic::new(4096, &segments);
    // In the ELF header, in the program headers and in the comparison of the overlap.
    for broken in [0, 64, 1100] {
        file.broken.set(broken);
        assert!(
            matches!(
                ElfCoreSource::new(&file, &Limits::default()),
                Err(ElfSourceError::Io(_))
            ),
            "{broken}"
        );
    }

    file.broken.set(u64::MAX);
    let memory = ElfCoreSource::new(&file, &Limits::default()).unwrap();
    file.broken.set(1032);
    let mut buf = [0xAA; 16];
    memory.read(0, &mut buf).unwrap();
    assert!(memory.failure().is_none());
    buf.fill(0xAA);
    assert_eq!(
        memory.read(24, &mut buf),
        Err(Error::Invalid {
            field: "source",
            offset: 1024,
            reason: "could not be read"
        })
    );
    assert_eq!(buf, [0; 16]);
    assert_eq!(memory.failure().unwrap().to_string(), "broken");
}
