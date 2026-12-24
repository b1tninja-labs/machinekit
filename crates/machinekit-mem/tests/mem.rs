//! Hand-built page tables with answers worked out by hand from the manuals' entry formats (`sdm` §5.3 to §5.5;
//! `apm-2` §5.2 and §5.3), through the public API. No platform call is involved.

use machinekit_core::Limits;
use machinekit_mem::{
    Access, FaultReason, Level, PageFault, Paging, PagingMode, SparseMemory, TranslateError,
    Vendor, translate,
};

fn page(entries: &[(usize, u64)], width: usize) -> Vec<u8> {
    let mut bytes = vec![0; 0x1000];
    for &(index, value) in entries {
        let at = index * width;
        bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
    }
    bytes
}

/// What a walk must say.
#[derive(Debug)]
enum Answer {
    Maps(u64, u64),
    Faults(Level, FaultReason),
}
use Answer::{Faults, Maps};

fn check(pages: &[(u64, Vec<u8>)], paging: Paging, cases: &[(u64, Access, Answer)]) {
    let limits = Limits::default();
    let memory = SparseMemory::new(pages.iter().map(|(at, b)| (*at, &b[..])), &limits).unwrap();
    for (gva, access, answer) in cases {
        let got = translate(&memory, &paging, *gva, *access, &limits);
        match *answer {
            Maps(gpa, size) => {
                let map = got.unwrap();
                assert_eq!((map.gpa, map.page_size), (gpa, size), "{gva:#x}");
            }
            Faults(level, reason) => assert_eq!(
                got,
                Err(TranslateError::Fault(PageFault { level, reason })),
                "{gva:#x} {answer:?}"
            ),
        }
    }
}

const READ: Access = access(false, false, false);
const WRITE: Access = access(true, false, false);
const USER: Access = access(false, true, false);
const FETCH: Access = access(false, false, true);

const fn access(write: bool, user: bool, execute: bool) -> Access {
    Access {
        write,
        user,
        execute,
    }
}

const fn state(mode: PagingMode, cr3: u64) -> Paging {
    Paging {
        mode,
        cr3,
        max_phys_bits: 46,
        nxe: true,
        wp: true,
        gbyte_pages: true,
        vendor: Vendor::Intel,
    }
}

#[test]
fn translate_oracle() {
    long_mode();
    legacy_modes();
}

fn long_mode() {
    // PML5 0x1000 -> PML4 0x2000 -> PDPT 0x3000 -> PD 0x4000 -> PT 0x5000.
    let tables = [
        (0x1000, page(&[(0, 0x2007), (0x1FF, 0x2007)], 8)),
        (0x2000, page(&[(0, 0x3007), (0x100, 0x3003)], 8)),
        (0x3000, page(&[(0, 0x4007), (1, 0x0000_0001_C000_0087)], 8)),
        (0x4000, page(&[(0, 0x5007), (1, 0x8000_0000_0AA0_0085)], 8)),
        (
            0x5000,
            page(&[(0, 0x0007_7005), (1, 0x8000_0000_0008_8003), (3, 0)], 8),
        ),
    ];
    check(
        &tables,
        state(PagingMode::Long4, 0x2000),
        &[
            (0x0000, USER, Maps(0x7_7000, 0x1000)),
            (0x0ABC, FETCH, Maps(0x7_7ABC, 0x1000)),
            (0x0000, WRITE, Faults(Level::Pt, FaultReason::ReadOnly)),
            (0x1010, WRITE, Maps(0x8_8010, 0x1000)),
            (0x1010, USER, Faults(Level::Pt, FaultReason::Supervisor)),
            (0x1010, FETCH, Faults(Level::Pt, FaultReason::NoExecute)),
            (0x3000, READ, Faults(Level::Pt, FaultReason::NotPresent)),
            (0x0020_1234, USER, Maps(0x0AA0_1234, 0x20_0000)),
            (
                0x0020_0000,
                FETCH,
                Faults(Level::Pd, FaultReason::NoExecute),
            ),
            (0x4000_0005, USER, Maps(0x1_C000_0005, 0x4000_0000)),
            (
                0x8000_0000,
                READ,
                Faults(Level::Pdpt, FaultReason::NotPresent),
            ),
            // PML4 entry 0x100 is the first of the upper half, and supervisor-only.
            (0xFFFF_8000_0000_0ABC, READ, Maps(0x7_7ABC, 0x1000)),
            (
                0xFFFF_8000_0000_0ABC,
                USER,
                Faults(Level::Pml4, FaultReason::Supervisor),
            ),
        ],
    );
    check(
        &tables,
        state(PagingMode::Long5, 0x1000),
        &[
            (0x0ABC, USER, Maps(0x7_7ABC, 0x1000)),
            (0xFFFF_0000_0000_0ABC, USER, Maps(0x7_7ABC, 0x1000)),
            (
                0x0001_0000_0000_0000,
                READ,
                Faults(Level::Pml5, FaultReason::NotPresent),
            ),
        ],
    );
}

fn legacy_modes() {
    // PAE: CR3 0x1020 -> PDPTE 3 -> PD 0x2000 -> PT 0x3000.
    let pae = [
        (0x1000, page(&[(7, 0x2001)], 8)),
        (
            0x2000,
            page(&[(0, 0x3007), (511, 0x0000_0009_0020_0087)], 8),
        ),
        (0x3000, page(&[(511, 0x0000_0003_1234_5007)], 8)),
    ];
    check(
        &pae,
        state(PagingMode::Pae, 0x1020),
        &[
            (0xC01F_F678, USER, Maps(0x3_1234_5678, 0x1000)),
            (0xFFFF_FFFF, USER, Maps(0x9_003F_FFFF, 0x20_0000)),
            (
                0x0000_0000,
                READ,
                Faults(Level::Pdpt, FaultReason::NotPresent),
            ),
        ],
    );

    // 32-bit: PD 0x1000 -> PT 0x2000, and a PSE-36 page whose address bits 39:32 (0x12) are in bits 20:13.
    let narrow = [
        (0x1000, page(&[(0, 0x2007), (1023, 0xFFC2_4087)], 4)),
        (0x2000, page(&[(1023, 0xABCD_E007)], 4)),
    ];
    check(
        &narrow,
        state(PagingMode::Bits32 { pse: true }, 0x1000),
        &[
            (0x003F_F123, USER, Maps(0xABCD_E123, 0x1000)),
            (0xFFC0_0004, USER, Maps(0x12_FFC0_0004, 0x40_0000)),
            (
                0x0040_0000,
                READ,
                Faults(Level::Pd, FaultReason::NotPresent),
            ),
        ],
    );
}
