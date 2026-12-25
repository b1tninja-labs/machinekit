//! Field-level comparison.

use machinekit_model::codec::{MachineState, OpaqueSection, VpState};
use machinekit_model::diff::{Difference, Value, diff, flatten, fnv1a64};
use machinekit_model::lapic::{LapicPage, offset};
use machinekit_model::msr::MsrSet;
use machinekit_model::regs::Registers;

fn state() -> MachineState {
    let mut msrs = MsrSet::new();
    msrs.push(0x10, 100);
    msrs.push(0x4000_0020, 200);
    msrs.push(0xC000_0080, 0xD01);
    let vp = |index| VpState {
        index,
        registers: Some(Registers::default()),
        msrs: Some(msrs.clone()),
        lapic: Some(LapicPage::default()),
        xsave: Some(vec![0; 576]),
        ..VpState::default()
    };
    MachineState {
        vps: vec![vp(2), vp(10)],
        ..MachineState::default()
    }
}

fn paths(differences: &[Difference]) -> Vec<&str> {
    differences.iter().map(|d| d.path.as_str()).collect()
}

/// The ROADMAP row `diff::fields`.
#[test]
fn fields() {
    let a = state();
    assert_eq!(diff(&a, &a, true), []);

    let mut b = a.clone();
    let vp = &mut b.vps[1];
    vp.registers.as_mut().unwrap().rip = 0x1000;
    let msrs = vp.msrs.as_mut().unwrap();
    msrs.set(0xC000_0080, 0x501);
    msrs.set(0x10, 101);
    msrs.set(0x4000_0020, 201);
    let page = vp.lapic.as_mut().unwrap();
    page.set_reg(offset::IRR + 48, 1);
    page.set_reg(offset::TIMER_CURRENT, 5);
    page.set_reg(0x400, 1);
    vp.xsave.as_mut().unwrap()[100] = 1;
    b.vps[0].registers.as_mut().unwrap().cs.base = 4;

    let found = diff(&a, &b, false);
    // Processor 2 before processor 10: by number, not by text.
    assert_eq!(
        paths(&found),
        [
            "vp2.cs.base",
            "vp10.rip",
            "vp10.msr.0xC0000080",
            "lapic.vp10.irr[3]",
            "lapic.vp10.unnamed",
            "vp10.xsave",
        ]
    );
    assert_eq!(found[1].a, Some(Value::Uint(0)));
    assert_eq!(found[1].b, Some(Value::Uint(0x1000)));
    assert!(matches!(
        (found[5].a, found[5].b),
        (
            Some(Value::Opaque { len: 576, fnv1a64: x }),
            Some(Value::Opaque { len: 576, fnv1a64: y })
        ) if x != y
    ));

    assert_eq!(
        paths(&diff(&a, &b, true))[2..7],
        [
            "vp10.msr.0x00000010",
            "vp10.msr.0x40000020",
            "vp10.msr.0xC0000080",
            "lapic.vp10.irr[3]",
            "lapic.vp10.timer_current",
        ]
    );
}

#[test]
fn what_one_side_lacks_is_reported() {
    let mut a = state();
    a.vps.truncate(1);
    let mut b = a.clone();
    a.vps[0].msrs = None;
    b.vps[0].msrs = Some(MsrSet::new());
    b.sections.push(OpaqueSection {
        id: 6,
        required: true,
        body: vec![1],
    });
    b.minor = 1;
    let found = diff(&a, &b, false);
    assert_eq!(
        paths(&found),
        [
            "mkstate.minor",
            "vp2.msr.count",
            "section[6].required",
            "section[6]"
        ]
    );
    assert_eq!((found[1].a, found[1].b), (None, Some(Value::Uint(0))));
    let reverse = diff(&b, &a, false);
    assert_eq!((reverse[1].a, reverse[1].b), (Some(Value::Uint(0)), None));
}

#[test]
fn msr_order_is_not_a_difference_and_repeats_are_kept() {
    let with = |entries: &[(u32, u64)]| {
        let mut msrs = MsrSet::new();
        for &(index, value) in entries {
            msrs.push(index, value);
        }
        MachineState {
            vps: vec![VpState {
                msrs: Some(msrs),
                ..VpState::default()
            }],
            ..MachineState::default()
        }
    };
    let a = with(&[(2, 1), (1, 7), (2, 3)]);
    assert_eq!(diff(&a, &with(&[(1, 7), (2, 1), (2, 3)]), true), []);
    assert_eq!(
        paths(&diff(&a, &with(&[(1, 7), (2, 1), (2, 4)]), true)),
        ["vp0.msr.0x00000002#1"]
    );
    assert_eq!(flatten(&a).len(), 5);
}

#[test]
fn hash_is_fnv1a64() {
    assert_eq!(fnv1a64(b""), 0xCBF2_9CE4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xAF63_DC4C_8601_EC8C);
}

#[test]
fn bounded_diff_refuses_a_state_that_lists_too_many_fields() {
    let mut msrs = machinekit_model::msr::MsrSet::new();
    for index in 0..1000 {
        msrs.push(index, 0);
    }
    let state = machinekit_model::codec::MachineState {
        vps: vec![machinekit_model::codec::VpState {
            msrs: Some(msrs),
            ..Default::default()
        }],
        ..Default::default()
    };
    let limits = machinekit_core::Limits {
        max_total_alloc: 4096,
        ..Default::default()
    };
    assert!(matches!(
        machinekit_model::diff::diff_bounded(&state, &state, false, &limits),
        Err(machinekit_core::Error::Limit {
            limit: "max_total_alloc",
            ..
        })
    ));
    let empty = machinekit_model::codec::MachineState::default();
    assert_eq!(
        machinekit_model::diff::diff_bounded(
            &state,
            &empty,
            true,
            &machinekit_core::Limits::default()
        )
        .unwrap(),
        diff(&state, &empty, true)
    );
}
