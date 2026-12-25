//! `xsave` obligations.

use machinekit_core::{Error, Limits};
use machinekit_model::xsave::{CpuidRegs, Format, Placed, XsaveArea, XsaveCpuid};

const fn leaf(size: u32, offset: u32, ecx: u32) -> CpuidRegs {
    CpuidRegs {
        eax: size,
        ebx: offset,
        ecx,
        edx: 0,
    }
}

/// Made-up sizes chosen so that the two formats differ: 2 is user, 3 is user and 64-byte aligned in the
/// compacted form, 4 is supervisor.
fn cpuid() -> XsaveCpuid {
    XsaveCpuid::from_subleaves([
        (0, leaf(7, 7, 7)),
        (2, leaf(100, 576, 0)),
        (3, leaf(40, 1024, 2)),
        (4, leaf(8, 0, 1)),
        (5, leaf(0, 0, 0)),
    ])
    .unwrap()
}

fn area(len: usize, xstate: u64, xcomp: u64) -> Vec<u8> {
    let mut bytes = vec![0; len];
    bytes[512..520].copy_from_slice(&xstate.to_le_bytes());
    bytes[520..528].copy_from_slice(&xcomp.to_le_bytes());
    bytes
}

fn parse(bytes: &[u8]) -> Result<XsaveArea, Error> {
    XsaveArea::parse(bytes, &cpuid(), &Limits::default())
}

const C: u64 = 1 << 63;

#[test]
fn layout() {
    // Standard: CPUID offsets, whatever lies between.
    let mut bytes = area(1064, 0b1111, 0);
    bytes[0..2].copy_from_slice(&0x037F_u16.to_le_bytes());
    bytes[24..28].copy_from_slice(&0x1F80_u32.to_le_bytes());
    bytes[160] = 0xAA;
    bytes[1024] = 0xBB;
    let a = parse(&bytes).unwrap();
    assert_eq!(a.format(), Format::Standard);
    assert_eq!(a.required_len(), 1064);
    assert_eq!((a.fcw(), a.mxcsr()), (0x037F, 0x1F80));
    assert_eq!(a.xmm(0).unwrap()[0], 0xAA);
    assert_eq!(a.xmm(16), None);
    assert_eq!(a.component_bytes(3).unwrap()[0], 0xBB);
    assert_eq!(a.component_bytes(4), None);
    assert_eq!(a.as_bytes(), bytes);

    // Compacted: 576, then 676 rounded up to 704, then 744 unaligned.
    let a = parse(&area(752, 0b10100, C | 0b11111)).unwrap();
    assert_eq!(a.format(), Format::Compacted);
    assert_eq!(
        a.placed(),
        [
            Placed {
                index: 2,
                offset: 576,
                len: 100
            },
            Placed {
                index: 3,
                offset: 704,
                len: 40
            },
            Placed {
                index: 4,
                offset: 744,
                len: 8
            },
        ]
    );
    assert_eq!(a.required_len(), 752);

    // A component absent from XCOMP_BV takes no room.
    let a = parse(&area(616, 0, C | 0b1000)).unwrap();
    assert_eq!(
        a.placed(),
        [Placed {
            index: 3,
            offset: 576,
            len: 40
        }]
    );
}

#[test]
fn every_prefix_is_refused() {
    for bytes in [
        area(1064, 0b1100, 0),
        area(752, 0, C | 0b11100),
        area(576, 3, 0),
    ] {
        assert!(parse(&bytes).is_ok());
        for n in 0..bytes.len() {
            assert!(
                matches!(parse(&bytes[..n]), Err(Error::Truncated { .. })),
                "prefix {n}"
            );
        }
    }
}

#[test]
fn contradicting_headers_are_refused() {
    let invalid = |bytes: Vec<u8>| assert!(matches!(parse(&bytes), Err(Error::Invalid { .. })));
    invalid(area(2048, C, 0));
    invalid(area(2048, 0b100, C | 0b1000)); // XSTATE_BV outside XCOMP_BV
    invalid(area(2048, 0, 0b100)); // XCOMP_BV without the format bit
    invalid(area(2048, 1 << 4, 0)); // supervisor component, standard format
    invalid(area(2048, 1 << 9, 0)); // not described by CPUID
    for (xcomp, at) in [(0, 528), (C, 528), (C, 575)] {
        let mut bytes = area(2048, 0, xcomp);
        bytes[at] = 1;
        invalid(bytes);
    }
    // Bytes 63:24 are not faulted on in the standard form.
    let mut bytes = area(576, 0, 0);
    bytes[536] = 1;
    assert!(parse(&bytes).is_ok());
}

#[test]
fn limits_and_cpuid_are_checked() {
    let limits = Limits {
        max_alloc: 600,
        ..Limits::default()
    };
    let got = XsaveArea::parse(&area(752, 0, C | 0b100), &cpuid(), &limits);
    assert!(matches!(got, Err(Error::Limit { .. })));
    assert!(XsaveCpuid::from_subleaves([(63, leaf(1, 576, 0))]).is_err());
    assert!(XsaveCpuid::from_subleaves([(2, leaf(1, 512, 0))]).is_err());
    assert!(XsaveCpuid::from_subleaves([(2, leaf(1, 576, 0)), (2, leaf(1, 576, 0))]).is_err());
    let overlapping =
        XsaveCpuid::from_subleaves([(2, leaf(100, 576, 0)), (3, leaf(8, 600, 0))]).unwrap();
    let got = XsaveArea::parse(&area(2048, 0b1100, 0), &overlapping, &Limits::default());
    assert!(matches!(got, Err(Error::Invalid { .. })));
}

#[test]
fn parse_charges_the_copy_to_the_total() {
    let cpuid = machinekit_model::xsave::XsaveCpuid::from_subleaves([]).unwrap();
    let limits = machinekit_core::Limits {
        max_total_alloc: 100,
        ..Default::default()
    };
    let got = machinekit_model::xsave::XsaveArea::parse(&[0; 576], &cpuid, &limits);
    assert!(
        matches!(
            got,
            Err(machinekit_core::Error::Limit {
                limit: "max_total_alloc",
                ..
            })
        ),
        "{got:?}"
    );
}
