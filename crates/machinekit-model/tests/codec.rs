//! `mkstate` sections of the model.

use machinekit_core::container::{Container, Section};
use machinekit_core::{Error, Limits};
use machinekit_model::codec::{
    Blob, MachineState, OpaqueSection, SECTION_BLOBS, SECTION_MSRS, SECTION_REGISTERS, VpState,
};
use machinekit_model::lapic::{LapicPage, offset};
use machinekit_model::msr::MsrSet;
use machinekit_model::regs::{Gpr, Registers, Segment, SegmentAttributes, TableRegister};

fn registers() -> Registers {
    let mut r = Registers::default();
    // A different value in every field, so that two swapped fields do not compare equal.
    let mut n = 0x1000_u64;
    let mut next = || {
        n += 1;
        n
    };
    for g in Gpr::ALL {
        r.set_gpr(g, next());
    }
    r.rip = next();
    r.rflags = next();
    for (i, s) in [
        &mut r.es,
        &mut r.cs,
        &mut r.ss,
        &mut r.ds,
        &mut r.fs,
        &mut r.gs,
        &mut r.ldtr,
        &mut r.tr,
    ]
    .into_iter()
    .enumerate()
    {
        *s = Segment {
            selector: 8 * u16::try_from(i).unwrap() + 8,
            base: next(),
            limit: u32::try_from(next()).unwrap(),
            attributes: SegmentAttributes::from_vmx(0xA09B + u32::try_from(i).unwrap()),
        };
    }
    r.gdtr = TableRegister {
        base: next(),
        limit: 0x7F,
    };
    r.idtr = TableRegister {
        base: next(),
        limit: 0xFFF,
    };
    r.cr0 = next();
    r.cr2 = next();
    r.cr3 = next();
    r.cr4 = next();
    r.cr8 = next();
    r.dr = [next(), next(), next(), next()];
    r.dr6 = next();
    r.dr7 = next();
    r.efer = next();
    r
}

fn state() -> MachineState {
    let mut msrs = MsrSet::new();
    msrs.push(0xC000_0082, 7);
    msrs.push(0x10, 8);
    msrs.push(0x10, 9);
    let mut page = LapicPage::default();
    page.set_reg(offset::SVR, 0x1FF);
    MachineState {
        minor: 2,
        vps: vec![
            VpState {
                index: 0,
                registers: Some(registers()),
                msrs: Some(msrs),
                lapic: Some(page),
                xsave: Some(vec![5; 600]),
                blobs: vec![Blob {
                    kind: 99,
                    bytes: vec![1, 2, 3],
                }],
            },
            VpState {
                index: 3,
                msrs: Some(MsrSet::new()),
                ..VpState::default()
            },
        ],
        sections: vec![
            OpaqueSection {
                id: 6,
                required: true,
                body: vec![4; 9],
            },
            OpaqueSection {
                id: 0x8000,
                required: false,
                body: b"later".to_vec(),
            },
        ],
    }
}

fn small() -> MachineState {
    let mut msrs = MsrSet::new();
    msrs.push(0x10, 8);
    MachineState {
        vps: vec![VpState {
            registers: Some(registers()),
            msrs: Some(msrs),
            blobs: vec![Blob {
                kind: 9,
                bytes: vec![1, 2, 3],
            }],
            ..VpState::default()
        }],
        ..MachineState::default()
    }
}

#[test]
fn round_trip() {
    let limits = Limits::default();
    let state = state();
    let bytes = state.to_bytes(&limits).unwrap();
    assert_eq!(MachineState::from_bytes(&bytes, &limits).unwrap(), state);
    let container = Container::parse(&bytes, &limits).unwrap();
    let ids: Vec<u32> = container.sections.iter().map(|s| s.id).collect();
    assert_eq!(ids, [3, 4, 5, 6, 0x8000]);
    assert_eq!(
        container.section(SECTION_REGISTERS).unwrap().body.len(),
        8 + 8 + 464
    );
}

#[test]
fn every_prefix_of_the_file_is_refused() {
    let limits = Limits::default();
    let bytes = small().to_bytes(&limits).unwrap();
    for len in 0..bytes.len() {
        assert!(
            MachineState::from_bytes(&bytes[..len], &limits).is_err(),
            "{len}"
        );
    }
}

/// The container of `bytes` with the body of section `id` replaced, CRC recomputed.
fn with_body(bytes: &[u8], id: u32, body: &[u8]) -> Vec<u8> {
    let limits = Limits::default();
    let mut container = Container::parse(bytes, &limits).unwrap();
    for s in &mut container.sections {
        if s.id == id {
            *s = Section::new(id, s.required, body);
        }
    }
    container.to_bytes(&limits).unwrap()
}

#[test]
fn every_prefix_of_every_body_is_refused() {
    let limits = Limits::default();
    let bytes = small().to_bytes(&limits).unwrap();
    let container = Container::parse(&bytes, &limits).unwrap();
    for id in [SECTION_REGISTERS, SECTION_BLOBS, SECTION_MSRS] {
        let body = container.section(id).unwrap().body;
        for len in 0..body.len() {
            let cut = with_body(&bytes, id, &body[..len]);
            assert!(
                matches!(
                    MachineState::from_bytes(&cut, &limits),
                    Err(Error::Truncated { .. })
                ),
                "section {id} length {len}"
            );
        }
        let mut long = body.to_vec();
        long.push(0);
        assert!(MachineState::from_bytes(&with_body(&bytes, id, &long), &limits).is_err());
    }
}

#[test]
fn a_flipped_bit_is_refused_or_seen() {
    let limits = Limits::default();
    let state = small();
    let bytes = state.to_bytes(&limits).unwrap();
    for at in 0..bytes.len() {
        for bit in 0..8 {
            let mut flipped = bytes.clone();
            flipped[at] ^= 1 << bit;
            if let Ok(read) = MachineState::from_bytes(&flipped, &limits) {
                assert_ne!(read, state, "byte {at} bit {bit}");
            }
        }
    }
    // Past the CRC: whatever the body says, reading it returns.
    let container = Container::parse(&bytes, &limits).unwrap();
    for s in &container.sections {
        for at in 0..s.body.len() {
            for bit in 0..8 {
                let mut body = s.body.to_vec();
                body[at] ^= 1 << bit;
                if let Ok(read) = MachineState::from_bytes(&with_body(&bytes, s.id, &body), &limits)
                {
                    assert_ne!(read, state, "section {} byte {at} bit {bit}", s.id);
                }
            }
        }
    }
}

#[test]
fn state_sections_are_checked() {
    let limits = Limits::default();
    let bytes = small().to_bytes(&limits).unwrap();
    let container = Container::parse(&bytes, &limits).unwrap();
    let body = container.section(SECTION_MSRS).unwrap().body.to_vec();
    let reason = |bytes: &[u8]| match MachineState::from_bytes(bytes, &limits) {
        Err(Error::Invalid { reason, .. }) => reason,
        other => panic!("{other:?}"),
    };

    let mut newer = body.clone();
    newer[0] = 2;
    assert_eq!(
        reason(&with_body(&bytes, SECTION_MSRS, &newer)),
        "unsupported"
    );

    let mut twice = body.clone();
    twice[4] = 2;
    twice.extend_from_slice(&body[8..]);
    assert_eq!(
        reason(&with_body(&bytes, SECTION_MSRS, &twice)),
        "not ascending"
    );

    let mut optional = Container::parse(&bytes, &limits).unwrap();
    optional.sections[0].required = false;
    assert_eq!(
        reason(&optional.to_bytes(&limits).unwrap()),
        "a state section must be required"
    );
}

#[test]
fn limits_bound_the_reader_and_the_writer() {
    let base = Limits::default();
    let state = state();
    let bytes = state.to_bytes(&base).unwrap();
    for (name, limits) in [
        // One virtual processor or one MSR too many.
        (
            "max_count",
            Limits {
                max_count: 2,
                ..base
            },
        ),
        (
            "max_total_alloc",
            Limits {
                max_total_alloc: 1000,
                ..base
            },
        ),
    ] {
        for error in [
            MachineState::from_bytes(&bytes, &limits).unwrap_err(),
            state.to_bytes(&limits).unwrap_err(),
        ] {
            assert!(
                matches!(error, Error::Limit { limit, .. } if limit == name),
                "{name}: {error}"
            );
        }
    }
}

#[test]
fn the_writer_refuses_what_it_would_lose() {
    let limits = Limits::default();
    let refused = |change: fn(&mut MachineState)| {
        let mut state = state();
        change(&mut state);
        assert!(matches!(
            state.to_bytes(&limits),
            Err(Error::Invalid { .. })
        ));
    };
    refused(|s| s.vps.swap(0, 1));
    refused(|s| s.vps[1].msrs = None);
    refused(|s| s.vps[0].blobs[0].kind = 1);
    refused(|s| s.sections[0].id = 5);
    refused(|s| {
        s.vps[0].registers.as_mut().unwrap().cs.attributes.kind = 16;
    });
}

#[test]
fn the_container_directory_counts_towards_the_total() {
    use machinekit_core::Limits;
    use machinekit_core::container::Section;
    // Unknown optional sections with empty bodies: the directory and the list of kept sections are all there is.
    let bytes = Container {
        minor: 0,
        sections: (100..200).map(|id| Section::new(id, false, b"")).collect(),
    }
    .to_bytes(&Limits::default())
    .unwrap();
    let directory = 100 * (size_of::<Section<'_>>() + 4 + 16) as u64;
    let kept = 100 * size_of::<machinekit_model::codec::OpaqueSection>() as u64;
    // Either part fits alone, both do not.
    let limits = Limits {
        max_total_alloc: directory.max(kept),
        ..Limits::default()
    };
    let got = machinekit_model::codec::MachineState::from_bytes(&bytes, &limits);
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

#[test]
fn a_kind_zero_blob_beside_an_xsave_area_is_written_back() {
    let mut machine = small();
    machine.vps[0].xsave = Some(vec![0; 576]);
    machine.vps[0].blobs = vec![Blob {
        kind: 0,
        bytes: vec![1],
    }];
    let bytes = machine.to_bytes(&Limits::default()).unwrap();
    let back = MachineState::from_bytes(&bytes, &Limits::default()).unwrap();
    assert_eq!(back, machine);
}

/// Writing the state again would drop a state section that has no record, so the reader refuses one.
#[test]
fn a_state_section_with_no_record_is_refused() {
    let limits = Limits::default();
    let body = [1, 0, 0, 0, 0, 0, 0, 0];
    for id in [SECTION_REGISTERS, SECTION_BLOBS, SECTION_MSRS] {
        let bytes = Container {
            minor: 0,
            sections: vec![machinekit_core::container::Section::new(id, true, &body)],
        }
        .to_bytes(&limits)
        .unwrap();
        let got = MachineState::from_bytes(&bytes, &limits);
        assert!(
            matches!(
                got,
                Err(Error::Invalid {
                    field: "record count",
                    ..
                })
            ),
            "section {id}: {got:?}"
        );
    }
}
