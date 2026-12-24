//! ROADMAP M1: `SynIC` and synthetic timer state.

use machinekit_core::{Error, Limits};
use machinekit_model::msr::{self, MsrSet};
use machinekit_model::synic::{
    EventFlagPage, MessagePage, PAGE_LEN, Sint, SynicProblem, SynicState, TimerExpiry,
};

fn message_page() -> Vec<u8> {
    let mut page = vec![0; PAGE_LEN];
    let at = 2 * 256;
    page[at..at + 4].copy_from_slice(&0x8000_0010_u32.to_le_bytes());
    page[at + 4] = 24;
    page[at + 5] = 1;
    page[at + 16..at + 20].copy_from_slice(&3_u32.to_le_bytes());
    page[at + 24..at + 32].copy_from_slice(&100_u64.to_le_bytes());
    page[at + 32..at + 40].copy_from_slice(&105_u64.to_le_bytes());
    page
}

#[test]
fn state() {
    let reset = SynicState::default();
    assert!(reset.sints.iter().all(|s| s.masked()));
    assert_eq!(reset.sversion, 1);
    assert_eq!(reset.sints[0].0, 0x1_0000);
    assert!(Sint(0x1_0000).masked() && !Sint(0x8000).masked());
    assert_eq!(SynicState::from_msrs(&MsrSet::new()), reset);
    assert_eq!(reset.problems(), []);

    let mut msrs = MsrSet::new();
    msrs.push(msr::HV_SCONTROL, 1);
    msrs.push(msr::HV_SIEFP, 0x5001);
    msrs.push(msr::HV_SIMP, 0x6001);
    // Vector 0x30, AutoEOI.
    msrs.push(0x4000_0092, 0x2_0030);
    // Polling, vector 0.
    msrs.push(0x4000_009F, 0x4_0000);
    // Timer 3: enabled, periodic, auto-enable, SINT 2.
    msrs.push(0x4000_00B6, 0x2_000B);
    msrs.push(0x4000_00B7, 10_000);
    let state = SynicState::from_msrs(&msrs);
    assert!(state.scontrol.enabled() && state.simp.enabled());
    assert_eq!((state.siefp.gpa(), state.simp.gpa()), (0x5000, 0x6000));
    let sint = state.sints[2];
    assert_eq!(sint.vector(), 0x30);
    assert!(sint.auto_eoi() && !sint.masked() && !sint.polling());
    assert!(state.sints[15].polling());
    let timer = state.timers[3];
    let config = timer.config;
    assert!(config.enabled() && config.periodic() && config.auto_enable());
    assert!(!config.lazy() && !config.direct());
    assert_eq!((config.sint(), timer.count), (2, 10_000));
    assert_eq!(state.problems(), []);

    let mut stored = MsrSet::new();
    state.store_msrs(&mut stored);
    assert_eq!(SynicState::from_msrs(&stored), state);
    assert_eq!(stored.get(msr::HV_SVERSION), None);
    assert_eq!(stored.get(msr::HV_EOM), None);
}

#[test]
fn problems_are_all_reported() {
    let mut msrs = MsrSet::new();
    msrs.push(msr::HV_SIEFP, 0x5001);
    msrs.push(msr::HV_SIMP, 0x5001);
    msrs.push(0x4000_0090, 15);
    msrs.push(0x4000_00B0, 1);
    // Direct mode needs no SINT.
    msrs.push(0x4000_00B2, 0x1401);
    let state = SynicState::from_msrs(&msrs);
    assert_eq!(state.timers[1].config.apic_vector(), 0x40);
    assert_eq!(
        state.problems(),
        [
            SynicProblem::BadVector { sint: 0 },
            SynicProblem::TimerWithoutSint { timer: 0 },
            SynicProblem::PagesOverlap,
        ]
    );
}

#[test]
fn message_slots() {
    let page = MessagePage::from_bytes(&message_page(), &Limits::default()).unwrap();
    let message = page.slot(2).unwrap();
    assert!(message.pending);
    assert_eq!(message.payload.len(), 24);
    assert_eq!(
        message.timer_expiry(),
        Some(TimerExpiry {
            timer_index: 3,
            expiration_time: 100,
            delivery_time: 105
        })
    );
    assert_eq!(page.slot(1).unwrap().payload, [0_u8; 0]);
    assert_eq!(page.slot(1).unwrap().timer_expiry(), None);
    assert!(page.slot(16).is_none());
    assert_eq!(page.as_bytes().as_slice(), message_page());

    let mut bad = message_page();
    bad[2 * 256 + 4] = 241;
    assert!(matches!(
        MessagePage::from_bytes(&bad, &Limits::default()),
        Err(Error::Invalid { .. })
    ));
}

#[test]
fn event_flags() {
    let mut bytes = vec![0; PAGE_LEN];
    bytes[2 * 256 + 1] = 0b10;
    let mut page = EventFlagPage::from_bytes(&bytes, &Limits::default()).unwrap();
    assert_eq!(page.flag(2, 9), Some(true));
    assert_eq!(page.flag(2, 8), Some(false));
    assert_eq!(page.set_flags(2).collect::<Vec<_>>(), [9]);
    assert!(page.set_flag(15, 2047, true));
    assert_eq!(page.as_bytes()[PAGE_LEN - 1], 0x80);
    assert!(page.set_flag(2, 9, false));
    assert_eq!(page.set_flags(2).count(), 0);
    assert_eq!(page.flag(16, 0), None);
    assert!(!page.set_flag(0, 2048, true));
}

#[test]
fn pages_refuse_truncation_and_limits() {
    let limits = Limits::default();
    let bytes = vec![0; PAGE_LEN + 1];
    for len in 0..PAGE_LEN {
        for result in [
            MessagePage::from_bytes(&bytes[..len], &limits).map(|_| ()),
            EventFlagPage::from_bytes(&bytes[..len], &limits).map(|_| ()),
        ] {
            assert!(matches!(result, Err(Error::Truncated { .. })), "{len}");
        }
    }
    assert!(matches!(
        MessagePage::from_bytes(&bytes, &limits),
        Err(Error::Invalid { .. })
    ));
    let small = Limits {
        max_alloc: 4095,
        ..limits
    };
    assert!(matches!(
        EventFlagPage::from_bytes(&bytes[..PAGE_LEN], &small),
        Err(Error::Limit { .. })
    ));
}
