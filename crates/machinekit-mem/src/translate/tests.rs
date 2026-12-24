//! Hand-built tables. Table `n` is the page at `n * 0x1000`.

use super::*;
use crate::FlatMemory;

const P: u64 = PRESENT;
const RWU: u64 = PRESENT | WRITE | USER;
const READ: Access = Access {
    write: false,
    user: false,
    execute: false,
};

struct Image(Vec<u8>);

impl Image {
    fn new() -> Self {
        Self(vec![0; 0x6000])
    }

    fn q(&mut self, table: u64, index: u64, value: u64) {
        let at = usize::try_from(table * 0x1000 + index * 8).unwrap();
        self.0[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn d(&mut self, table: u64, index: u64, value: u32) {
        let at = usize::try_from(table * 0x1000 + index * 4).unwrap();
        self.0[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn walk(&self, paging: &Paging, gva: u64, access: Access) -> Result<Mapping, TranslateError> {
        let mem = FlatMemory::new(0, &self.0, &Limits::default()).unwrap();
        translate(&mem, paging, gva, access, &Limits::default())
    }
}

fn paging(mode: PagingMode) -> Paging {
    Paging {
        mode,
        cr3: 0x1000,
        max_phys_bits: 40,
        nxe: true,
        wp: true,
        gbyte_pages: true,
        vendor: Vendor::Intel,
    }
}

fn index(level4: u64, pdpt: u64, pd: u64, pt: u64, offset: u64) -> u64 {
    level4 << 39 | pdpt << 30 | pd << 21 | pt << 12 | offset
}

/// PML4 (table 1) -> PDPT (2) -> PD (3) -> PT (4) -> 0x12345000.
fn long4() -> (Image, u64) {
    let mut i = Image::new();
    i.q(1, 1, 0x2000 | RWU);
    i.q(2, 2, 0x3000 | RWU);
    i.q(3, 3, 0x4000 | RWU);
    i.q(4, 4, 0x1234_5000 | RWU);
    (i, index(1, 2, 3, 4, 0x56))
}

fn fault(level: Level, reason: FaultReason) -> Result<Mapping, TranslateError> {
    Err(TranslateError::Fault(PageFault { level, reason }))
}

#[test]
fn four_level_small_and_large_pages() {
    let (mut i, va) = long4();
    let p = paging(PagingMode::Long4);
    let m = i.walk(&p, va, READ).unwrap();
    assert_eq!((m.gpa, m.page_size), (0x1234_5056, 0x1000));
    assert_eq!((m.writable, m.user, m.executable), (true, true, true));
    assert_eq!(m.steps.len(), 4);

    // PAT (bit 12) is not part of a large page's address.
    i.q(3, 3, 0x4020_0000 | 1 << 12 | RWU | LARGE);
    let m = i.walk(&p, va, READ).unwrap();
    assert_eq!((m.gpa, m.page_size), (0x4020_4056, 0x20_0000));

    i.q(2, 2, 0x1_4000_0000 | RWU | LARGE);
    let m = i.walk(&p, va, READ).unwrap();
    assert_eq!((m.gpa, m.page_size), (0x1_4060_4056, 0x4000_0000));
}

#[test]
fn five_level_and_canonical_addresses() {
    let (mut i, va) = long4();
    i.q(5, 2, 0x1000 | RWU);
    let mut p = paging(PagingMode::Long5);
    p.cr3 = 0x5000;
    let m = i.walk(&p, va | 2 << 48, READ).unwrap();
    assert_eq!(m.gpa, 0x1234_5056);
    assert_eq!(m.steps[0].level, Level::Pml5);
    assert_eq!(
        i.walk(&p, 1 << 56, READ),
        Err(TranslateError::BadAddress(1 << 56))
    );
    let p4 = paging(PagingMode::Long4);
    assert_eq!(
        i.walk(&p4, 1 << 47, READ),
        Err(TranslateError::BadAddress(1 << 47))
    );
    assert_eq!(
        i.walk(&p4, 0xFFFF_8000_0000_0000, READ),
        fault(Level::Pml4, FaultReason::NotPresent)
    );
}

#[test]
fn not_present_names_each_level() {
    let p = paging(PagingMode::Long4);
    for (table, slot, level) in [
        (1, 1, Level::Pml4),
        (2, 2, Level::Pdpt),
        (3, 3, Level::Pd),
        (4, 4, Level::Pt),
    ] {
        let (mut i, va) = long4();
        i.q(table, slot, 0);
        assert_eq!(i.walk(&p, va, READ), fault(level, FaultReason::NotPresent));
    }
}

#[test]
fn permissions_accumulate_down_the_walk() {
    let p = paging(PagingMode::Long4);
    let user = Access { user: true, ..READ };
    let write = Access {
        write: true,
        ..READ
    };
    let fetch = Access {
        execute: true,
        ..READ
    };

    let (mut i, va) = long4();
    i.q(2, 2, 0x3000 | P | WRITE);
    assert_eq!(
        i.walk(&p, va, user),
        fault(Level::Pdpt, FaultReason::Supervisor)
    );
    assert!(!i.walk(&p, va, READ).unwrap().user);

    let (mut i, va) = long4();
    i.q(3, 3, 0x4000 | P | USER);
    assert_eq!(
        i.walk(&p, va, write),
        fault(Level::Pd, FaultReason::ReadOnly)
    );
    let relaxed = Paging { wp: false, ..p };
    assert!(!i.walk(&relaxed, va, write).unwrap().writable);
    let user_write = Access {
        user: true,
        ..write
    };
    assert_eq!(
        i.walk(&relaxed, va, user_write),
        fault(Level::Pd, FaultReason::ReadOnly)
    );

    let (mut i, va) = long4();
    i.q(1, 1, 0x2000 | RWU | NX);
    assert_eq!(
        i.walk(&p, va, fetch),
        fault(Level::Pml4, FaultReason::NoExecute)
    );
    assert!(!i.walk(&p, va, READ).unwrap().executable);
    // A missing lower entry is reported before an upper permission.
    i.q(4, 4, 0);
    assert_eq!(
        i.walk(&p, va, fetch),
        fault(Level::Pt, FaultReason::NotPresent)
    );
}

#[test]
fn reserved_bits_fault() {
    let p = paging(PagingMode::Long4);
    for (table, slot, value, level) in [
        (1, 1, 0x2000 | RWU | LARGE, Level::Pml4),
        (2, 2, 0x3000 | RWU | 1 << 40, Level::Pdpt),
        (3, 3, 0x20_2000 | RWU | LARGE, Level::Pd),
    ] {
        let (mut i, va) = long4();
        i.q(table, slot, value);
        assert_eq!(i.walk(&p, va, READ), fault(level, FaultReason::ReservedBit));
    }
    let (mut i, va) = long4();
    i.q(4, 4, 0x1000 | RWU | NX);
    assert_eq!(
        i.walk(&Paging { nxe: false, ..p }, va, READ),
        fault(Level::Pt, FaultReason::ReservedBit)
    );
}

#[test]
fn pae() {
    let mut i = Image::new();
    let mut p = paging(PagingMode::Pae);
    // CR3 is 32-byte aligned, not page aligned.
    p.cr3 = 0x1020;
    i.q(1, 4 + 1, 0x2000 | P);
    i.q(2, 2, 0x3000 | RWU);
    i.q(3, 3, 0x1234_5000 | RWU);
    let va = 1 << 30 | 2 << 21 | 3 << 12 | 0x56;
    let user_write = Access {
        write: true,
        user: true,
        execute: true,
    };
    assert_eq!(i.walk(&p, va, user_write).unwrap().gpa, 0x1234_5056);
    i.q(2, 2, 0x40_0000 | RWU | LARGE);
    let m = i.walk(&p, va, READ).unwrap();
    assert_eq!((m.gpa, m.page_size), (0x40_3056, 0x20_0000));
    i.q(1, 4 + 1, 0x2000 | P | WRITE);
    assert_eq!(
        i.walk(&p, va, READ),
        Err(TranslateError::BadPdpte {
            index: 1,
            entry: 0x2003
        })
    );
    assert_eq!(
        i.walk(&p, 1 << 32, READ),
        Err(TranslateError::BadAddress(1 << 32))
    );
}

#[test]
fn thirty_two_bit_and_pse36() {
    let mut i = Image::new();
    let p = paging(PagingMode::Bits32 { pse: true });
    i.d(1, 1, 0x2007);
    i.d(2, 2, 0x1234_5007);
    let va = 1 << 22 | 2 << 12 | 0x56;
    assert_eq!(i.walk(&p, va, READ).unwrap().gpa, 0x1234_5056);

    // Base 0x0080_0000, address bits 32..40 = 0x5A.
    i.d(1, 1, 0x0080_0000 | 0x5A << 13 | 0x87);
    let m = i.walk(&p, va, READ).unwrap();
    assert_eq!((m.gpa, m.page_size), (0x5A_0080_2056, 0x40_0000));
    let small = Paging {
        max_phys_bits: 36,
        ..p
    };
    assert_eq!(
        i.walk(&small, va, READ),
        fault(Level::Pd, FaultReason::ReservedBit)
    );

    // Without CR4.PSE the PS bit is ignored and the entry names a page table.
    i.d(1, 1, 0x2087);
    let off = paging(PagingMode::Bits32 { pse: false });
    assert_eq!(i.walk(&off, va, READ).unwrap().page_size, 0x1000);
}

#[test]
fn a_recursive_map_terminates() {
    let mut i = Image::new();
    i.q(1, 0x1ED, 0x1000 | P | WRITE);
    let va = 0xFFFF_0000_0000_0000 | index(0x1ED, 0x1ED, 0x1ED, 0x1ED, 0);
    let m = i.walk(&paging(PagingMode::Long4), va, READ).unwrap();
    assert_eq!(m.gpa, 0x1000);
    assert_eq!(m.steps.len(), 4);
    assert!(m.steps.iter().all(|s| s.entry_gpa == 0x1000 + 0x1ED * 8));
}

#[test]
fn truncation_at_every_prefix_is_an_unreadable_table() {
    let (i, va) = long4();
    let p = paging(PagingMode::Long4);
    // The walk needs entries ending at these offsets.
    let ends = [0x1010, 0x2018, 0x3020, 0x4028];
    let levels = [Level::Pml4, Level::Pdpt, Level::Pd, Level::Pt];
    for n in 0..=i.0.len() {
        let got = Image(i.0[..n].to_vec()).walk(&p, va, READ);
        match ends.iter().position(|&end| n < end) {
            Some(k) => assert!(matches!(
                got,
                Err(TranslateError::TableUnreadable { level, .. }) if level == levels[k]
            )),
            None => assert_eq!(got.unwrap().gpa, 0x1234_5056),
        }
    }
}

#[test]
fn a_flipped_bit_in_any_entry_byte_does_not_panic() {
    let (i, va) = long4();
    let p = paging(PagingMode::Long4);
    for (table, slot) in [(1, 1), (2, 2), (3, 3), (4, 4)] {
        for bit in 0..64 {
            let mut broken = Image(i.0.clone());
            let at = table * 0x1000 + slot * 8 + bit / 8;
            broken.0[at] ^= 1 << (bit % 8);
            let _ = broken.walk(&p, va, READ);
        }
    }
}

#[test]
fn refuses_bad_state_and_a_shallow_depth_limit() {
    let (i, va) = long4();
    let mut p = paging(PagingMode::Long4);
    let mem = FlatMemory::new(0, &i.0, &Limits::default()).unwrap();
    let limits = Limits {
        max_depth: 3,
        ..Limits::default()
    };
    assert!(matches!(
        translate(&mem, &p, va, READ, &limits),
        Err(TranslateError::Input(Error::Limit {
            limit: "max_depth",
            ..
        }))
    ));
    p.max_phys_bits = 53;
    assert!(matches!(
        i.walk(&p, va, READ),
        Err(TranslateError::Input(Error::Invalid { .. }))
    ));
}

// `sdm` §5.4.1: Intel loads all four PDPTEs, so a bad one the address does not use still counts, while `apm-2`
// §5.5.3 checks only the entry in use, as a page fault.
#[test]
fn pae_pdpte_reserved_bits_differ_by_vendor() {
    let mut i = Image::new();
    i.q(1, 0, 0x2000 | P);
    i.q(2, 0, 0x3000 | RWU);
    i.q(3, 0, 0x4000 | RWU);
    i.q(1, 3, 0x2000 | P | 1 << 5);
    let intel = paging(PagingMode::Pae);
    let amd = Paging {
        vendor: Vendor::Amd,
        ..intel
    };
    assert_eq!(
        i.walk(&intel, 0, READ),
        Err(TranslateError::BadPdpte {
            index: 3,
            entry: 0x2021
        })
    );
    assert_eq!(i.walk(&amd, 0, READ).unwrap().gpa, 0x4000);
    assert_eq!(
        i.walk(&amd, 3 << 30, READ),
        fault(Level::Pdpt, FaultReason::ReservedBit)
    );
    // A clear P bit hides the rest of the entry.
    i.q(1, 3, 1 << 5);
    assert_eq!(i.walk(&intel, 0, READ).unwrap().gpa, 0x4000);
}

// `apm-2` §5.3.3 figures 5-19 and 5-20 against `sdm` §5.5.4 tables 5-14 and 5-15.
#[test]
fn bit_8_of_a_top_level_entry_is_reserved_on_amd_only() {
    for (mode, table, slot, level) in [
        (PagingMode::Long4, 1, 1, Level::Pml4),
        (PagingMode::Long5, 5, 0, Level::Pml5),
    ] {
        let (mut i, va) = long4();
        i.q(5, 0, 0x1000 | RWU);
        let value = if table == 1 { 0x2000 } else { 0x1000 };
        i.q(table, slot, value | RWU | 1 << 8);
        let mut p = paging(mode);
        p.cr3 = if mode == PagingMode::Long5 {
            0x5000
        } else {
            0x1000
        };
        assert_eq!(i.walk(&p, va, READ).unwrap().gpa, 0x1234_5056);
        p.vendor = Vendor::Amd;
        assert_eq!(i.walk(&p, va, READ), fault(level, FaultReason::ReservedBit));
    }
    // Below the top levels bit 8 is G or ignored on both.
    let (mut i, va) = long4();
    i.q(2, 2, 0x3000 | RWU | 1 << 8);
    let amd = Paging {
        vendor: Vendor::Amd,
        ..paging(PagingMode::Long4)
    };
    assert_eq!(i.walk(&amd, va, READ).unwrap().gpa, 0x1234_5056);
}

// `sdm` §5.5.4: without 1 GiB page support, PS is reserved in a PDPTE.
#[test]
fn a_gbyte_page_without_cpuid_support_is_reserved() {
    let (mut i, va) = long4();
    i.q(2, 2, 0x4000_0000 | RWU | LARGE);
    let p = Paging {
        gbyte_pages: false,
        ..paging(PagingMode::Long4)
    };
    assert_eq!(
        i.walk(&p, va, READ),
        fault(Level::Pdpt, FaultReason::ReservedBit)
    );
    assert_eq!(
        i.walk(&paging(PagingMode::Long4), va, READ)
            .unwrap()
            .page_size,
        1 << 30
    );
}

// `sdm` tables 5-9 to 5-11 and §5.4.2: PAE PDEs and PTEs reserve bits 62:M (not 51:M as long mode does), bits 20:13
// of a 2 MiB PDE, and bit 63 without EFER.NXE.
#[test]
fn pae_reserved_bits_reach_bit_62() {
    let p = paging(PagingMode::Pae);
    let base = || {
        let mut i = Image::new();
        i.q(1, 0, 0x2000 | P);
        i.q(2, 0, 0x3000 | RWU);
        i.q(3, 0, 0x4000 | RWU);
        i
    };
    for (table, value, level) in [
        (2, 0x3000 | RWU | 1 << 62, Level::Pd),
        (3, 0x4000 | RWU | 1 << 52, Level::Pt),
        (2, 0x20_2000 | RWU | LARGE, Level::Pd),
    ] {
        let mut i = base();
        i.q(table, 0, value);
        assert_eq!(i.walk(&p, 0, READ), fault(level, FaultReason::ReservedBit));
    }
    let mut i = base();
    i.q(3, 0, 0x4000 | RWU | NX);
    assert!(!i.walk(&p, 0, READ).unwrap().executable);
    assert_eq!(
        i.walk(&Paging { nxe: false, ..p }, 0, READ),
        fault(Level::Pt, FaultReason::ReservedBit)
    );
    // Long mode ignores bits 62:52 (`sdm` tables 5-15 to 5-20).
    let (mut i, va) = long4();
    i.q(4, 4, 0x1234_5000 | RWU | 1 << 52 | 1 << 62);
    assert_eq!(
        i.walk(&paging(PagingMode::Long4), va, READ).unwrap().gpa,
        0x1234_5056
    );
}
