//! `ROADMAP.md` M4: the chain check on small images synthesised with `vhdkit`'s writer, in memory.
//!
//! `mod support` is shared with `crates/machinekit/tests/chain.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use machinekit_chain::vhdx::{
    ByteSource, ChainFile, Guid, Note, OpenError, Problem, Report, VhdxError, check, open,
};
use machinekit_core::{Error, Limits};
use vhdkit::write::{Session, SessionIdentity, SessionOptions};

mod support;
use support::{Mem, base, base_with_sectors, child, guid, patch_data_write, patch_file_write};

fn files(list: &[(&str, &Vec<u8>)]) -> Vec<ChainFile<Mem>> {
    list.iter()
        .map(|(name, bytes)| ChainFile {
            name: (*name).to_owned(),
            source: Mem((*bytes).clone()),
        })
        .collect()
}

fn checked(list: &[(&str, &Vec<u8>)]) -> Report {
    check(&files(list), &Limits::default()).unwrap()
}

/// base (data 1), mid (data 2), leaf (data 3), each child naming the file before it.
fn three() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let base = base(1, 11);
    let mid = child(&base, 1, 2, 12, ".\\base.vhdx");
    let leaf = child(&base, 2, 3, 13, ".\\mid.avhdx");
    (base, mid, leaf)
}

#[test]
fn guids() {
    let (base, mid, leaf) = three();
    let list = [
        ("d\\leaf.avhdx", &leaf),
        ("d\\mid.avhdx", &mid),
        ("d\\base.vhdx", &base),
    ];
    let report = checked(&list);
    assert_eq!(report.problems, []);
    assert_eq!(report.notes, []);
    assert_eq!(report.linked, [true, true, false]);

    // Opened through `vhdkit`, the chain reads the base's bytes through both children.
    let image = open(files(&list), &Limits::default()).unwrap();
    let mut got = [0u8; 512];
    image.read_at(1 << 20, &mut got).unwrap();
    assert_eq!(got, [0xAB; 512]);

    // A parent written to after the child was made no longer matches.
    let mut changed = base.clone();
    patch_data_write(&mut changed, guid(9));
    let list = [("leaf.avhdx", &mid), ("base.vhdx", &changed)];
    assert_eq!(
        checked(&list).problems,
        [Problem::Mismatch {
            child: 0,
            parent: 1
        }]
    );
    assert!(matches!(
        open(files(&list), &Limits::default()),
        Err(OpenError::Broken(_))
    ));
}

/// Files that share one `DataWriteGuid`, as `vhdkit` saw of children Windows wrote.
#[test]
fn shared_guids() {
    let base = base(1, 11);
    let mid = child(&base, 1, 2, 12, ".\\base.vhdx");
    let mut mid = mid;
    patch_data_write(&mut mid, guid(1));
    let mut leaf = child(&base, 1, 3, 13, ".\\mid.avhdx");
    patch_data_write(&mut leaf, guid(1));

    let report = checked(&[
        ("leaf.avhdx", &leaf),
        ("MID.avhdx", &mid),
        ("base.vhdx", &base),
    ]);
    assert_eq!(report.problems, []);
    assert_eq!(report.notes, []);

    // Swapped parents: only the recorded names tell them apart.
    let report = checked(&[
        ("leaf.avhdx", &leaf),
        ("base.vhdx", &base),
        ("mid.avhdx", &mid),
    ]);
    assert_eq!(
        report.problems,
        [
            Problem::Reordered { child: 0, found: 2 },
            Problem::Reordered { child: 2, found: 1 },
        ]
    );

    // A missing base is not a loop, although the descendants match its linkage.
    let report = checked(&[("leaf.avhdx", &leaf), ("mid.avhdx", &mid)]);
    assert_eq!(report.problems, [Problem::Missing { child: 1 }]);

    // With other names nothing decides, which is said.
    let report = checked(&[("a", &leaf), ("b", &mid), ("c", &base)]);
    assert_eq!(report.problems, []);
    assert!(report.notes.contains(&Note::Ambiguous {
        child: 0,
        parent: 1
    }));
    assert!(report.notes.contains(&Note::NameDiffers {
        child: 0,
        parent: 1
    }));
}

#[test]
fn broken() {
    let (base_, mid, leaf) = three();

    let report = checked(&[("leaf.avhdx", &leaf)]);
    assert_eq!(report.problems, [Problem::Missing { child: 0 }]);
    let text = report.describe(&report.problems[0]);
    for part in ["leaf.avhdx", "relative_path \".\\mid.avhdx\"", "0202"] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }

    let report = checked(&[("leaf.avhdx", &leaf), ("mid.avhdx", &mid)]);
    assert_eq!(report.problems, [Problem::Missing { child: 1 }]);

    let report = checked(&[
        ("leaf.avhdx", &leaf),
        ("base.vhdx", &base_),
        ("mid.avhdx", &mid),
    ]);
    assert_eq!(
        report.problems,
        [
            Problem::Reordered { child: 0, found: 2 },
            Problem::Reordered { child: 2, found: 1 },
        ]
    );
    assert!(report.describe(&report.problems[0]).contains("mid.avhdx"));

    // A parent found after the file with no parent leads on to its own parents, which are not strays.
    let m1 = child(&base_, 1, 2, 31, ".\\base.vhdx");
    let m2 = child(&base_, 2, 3, 32, ".\\m1.avhdx");
    let top = child(&base_, 3, 4, 33, ".\\m2.avhdx");
    let report = checked(&[
        ("top.avhdx", &top),
        ("base.vhdx", &base_),
        ("m2.avhdx", &m2),
        ("m1.avhdx", &m1),
    ]);
    assert_eq!(
        report.problems,
        [
            Problem::Reordered { child: 0, found: 2 },
            Problem::Reordered { child: 3, found: 1 },
        ]
    );

    let other = base(7, 17);
    let extra = base(8, 18);
    let report = checked(&[("leaf.avhdx", &leaf), ("other.vhdx", &other)]);
    assert_eq!(
        report.problems,
        [Problem::Mismatch {
            child: 0,
            parent: 1
        }]
    );
    assert!(report.describe(&report.problems[0]).contains("other.vhdx"));

    // Every problem is reported, not the first.
    let report = checked(&[
        ("leaf.avhdx", &leaf),
        ("mid.avhdx", &mid),
        ("base.vhdx", &base_),
        ("extra.vhdx", &extra),
        ("base-again.vhdx", &base_),
    ]);
    assert_eq!(
        report.problems,
        [
            Problem::SameFile {
                first: 2,
                second: 4
            },
            Problem::NotInChain { file: 3 },
            Problem::NotInChain { file: 4 },
        ]
    );

    let mut wide = base_with_sectors(1, 21, 4096);
    patch_file_write(&mut wide, guid(22));
    let report = checked(&[("mid.avhdx", &mid), ("base.vhdx", &wide)]);
    assert_eq!(
        report.problems,
        [Problem::SectorSize {
            child: 0,
            parent: 1
        }]
    );

    let junk = vec![0x5A; 1 << 20];
    let report = checked(&[("leaf.avhdx", &leaf), ("junk.vhdx", &junk)]);
    assert!(matches!(
        report.problems[..],
        [Problem::Unreadable { file: 1, .. }]
    ));
    assert!(report.describe(&report.problems[0]).contains("junk.vhdx"));
}

#[test]
fn loops() {
    let base = base(1, 11);
    let a = child(&base, 2, 1, 12, ".\\b.avhdx");
    let b = child(&base, 1, 2, 13, ".\\a.avhdx");
    let report = checked(&[("a.avhdx", &a), ("b.avhdx", &b)]);
    assert_eq!(
        report.problems,
        [Problem::Loop {
            child: 1,
            back_to: 0
        }]
    );

    // The same file over and over ends: each copy is named.
    let report = checked(&[("a.avhdx", &a), ("b.avhdx", &b), ("a.avhdx", &a)]);
    assert!(report.problems.contains(&Problem::SameFile {
        first: 0,
        second: 2
    }));
}

#[test]
fn limits() {
    let (base, _, leaf) = three();
    assert!(matches!(
        check::<Mem>(&[], &Limits::default()),
        Err(Error::Invalid { .. })
    ));
    let two = files(&[("leaf", &leaf), ("base", &base)]);
    let shallow = Limits {
        max_depth: 1,
        ..Limits::default()
    };
    assert!(matches!(
        check(&two, &shallow),
        Err(Error::Limit {
            value: 2,
            max: 1,
            ..
        })
    ));
    assert!(matches!(open(two, &shallow), Err(OpenError::Refused(_))));

    let tight = Limits {
        max_input: 4096,
        ..Limits::default()
    };
    let report = check(&files(&[("leaf", &leaf)]), &tight).unwrap();
    assert_eq!(
        report.problems,
        [Problem::Unreadable {
            file: 0,
            error: VhdxError::Limit("bytes read")
        }]
    );
}

fn find(bytes: &[u8], needle: &[u8]) -> Vec<usize> {
    bytes
        .windows(needle.len())
        .enumerate()
        .filter(|(_, w)| *w == needle)
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn hostile_locators() {
    let base = base(1, 11);
    // A very long recorded path with a terminal escape in it.
    let long = format!(".\\\u{1b}[31m{}.vhdx", "x".repeat(30_000));
    let leaf = child(&base, 7, 3, 13, &long);
    let report = checked(&[("leaf", &leaf)]);
    assert_eq!(report.problems, [Problem::Missing { child: 0 }]);
    let text = report.describe(&report.problems[0]);
    assert!(text.len() < 1000, "{}", text.len());
    assert!(!text.contains('\u{1b}'));

    // The locator item: its type GUID is in the item only.
    let item = find(&leaf, Guid::LOCATOR_TYPE_VHDX.as_bytes());
    assert_eq!(item.len(), 1);
    let mut huge = leaf.clone();
    huge[item[0] + 18..item[0] + 20].copy_from_slice(&u16::MAX.to_le_bytes());
    let report = checked(&[("leaf", &huge)]);
    assert!(matches!(
        report.problems[..],
        [Problem::Unreadable { file: 0, .. }]
    ));

    // The length of the item in the metadata table.
    let entry = find(&leaf, Guid::ITEM_PARENT_LOCATOR.as_bytes());
    assert_eq!(entry.len(), 1);
    let mut huge = leaf.clone();
    huge[entry[0] + 20..entry[0] + 24].copy_from_slice(&u32::MAX.to_le_bytes());
    let report = checked(&[("leaf", &huge)]);
    assert!(matches!(
        report.problems[..],
        [Problem::Unreadable { file: 0, .. }]
    ));
}

#[test]
fn truncated_and_flipped() {
    let (base, mid, _) = three();
    // The BAT region ends the file, so every shorter file is refused. Every prefix of a file of megabytes is too
    // many: the cuts step by a prime, and each structure boundary is added with its neighbours.
    let mut cuts: Vec<usize> = (0..mid.len()).step_by(4093).collect();
    for at in [520, 64 << 10, 68 << 10, 128 << 10, 192 << 10, 256 << 10] {
        cuts.extend([at - 1, at, at + 1]);
    }
    cuts.extend((1..mid.len() >> 20).flat_map(|m| [(m << 20) - 1, m << 20, (m << 20) + 1]));
    cuts.push(mid.len() - 1);
    for cut in cuts {
        let short = mid[..cut].to_vec();
        let report = checked(&[("mid", &short), ("base", &base)]);
        assert!(
            matches!(
                report.problems[..],
                [Problem::Unreadable { file: 0, .. }, ..]
            ),
            "{cut}: {:?}",
            report.problems
        );
    }

    // Every byte of the locator item, one bit at a time: no panic, and a message for whatever is found.
    let item = find(&mid, Guid::LOCATOR_TYPE_VHDX.as_bytes())[0];
    for at in item..item + 256 {
        let mut bytes = mid.clone();
        bytes[at] ^= 1;
        let report = checked(&[("mid", &bytes), ("base", &base)]);
        for problem in &report.problems {
            assert_ne!(report.describe(problem), "");
        }
    }
}

/// A store that stays readable while a session holds it.
#[derive(Clone)]
struct Shared(Rc<RefCell<Vec<u8>>>);

impl ByteSource for Shared {
    fn len(&self) -> u64 {
        self.0.borrow().len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), VhdxError> {
        self.0.borrow().as_slice().read_at(offset, buf)
    }
}

impl vhdkit::ByteStore for Shared {
    fn write_at(&mut self, offset: u64, buf: &[u8]) -> Result<(), VhdxError> {
        let mut store = Mem(std::mem::take(&mut *self.0.borrow_mut()));
        let result = store.write_at(offset, buf);
        *self.0.borrow_mut() = store.0;
        result
    }

    fn set_len(&mut self, len: u64) -> Result<(), VhdxError> {
        let len = usize::try_from(len).map_err(|_| VhdxError::Source)?;
        self.0.borrow_mut().resize(len, 0);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), VhdxError> {
        Ok(())
    }
}

/// A file with a log to replay is read after replaying it in memory, and said to be.
#[test]
fn pending_log() {
    let store = Shared(Rc::new(RefCell::new(base(1, 11))));
    let identity = SessionIdentity {
        file_write_guid: guid(31),
        data_write_guid: guid(32),
        log_guid: guid(33),
    };
    let mut session = Session::open(store.clone(), &identity, &SessionOptions::default()).unwrap();
    session.write_at(0, &[1; 512]).unwrap();
    session.flush().unwrap();
    let unclosed = store.0.borrow().clone();
    assert!(matches!(
        vhdkit::disk::Image::open(&unclosed[..], &vhdkit::disk::OpenOptions::new()),
        Err(VhdxError::Unsupported(_))
    ));

    let report = checked(&[("unclosed", &unclosed)]);
    assert_eq!(report.problems, []);
    assert_eq!(report.notes, [Note::LogReplayed { file: 0 }]);
    assert_eq!(store.0.borrow().clone(), unclosed);
}
