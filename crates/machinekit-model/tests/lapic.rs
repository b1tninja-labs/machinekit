//! `lapic` obligations.

use machinekit_core::{Error, Limits};
use machinekit_model::lapic::{Bank, LapicPage, LvtKind, PAGE_LEN, offset};

#[test]
fn state() {
    let mut bytes = vec![0_u8; PAGE_LEN];
    // Distinct filler in the unused bytes of a register slot and past the registers: both must survive.
    bytes[0x84] = 0x5A;
    bytes[PAGE_LEN - 1] = 0xA5;
    let mut put = |at: usize, v: u32| bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(offset::ID, 0x0700_0000);
    put(offset::VERSION, 0x0006_0014);
    put(offset::TPR, 0x35);
    put(offset::PPR, 0x60);
    put(offset::SVR, 0x1FF);
    put(0x130, 1 << 1); // ISR vector 97
    put(0x1F0, 1 << 31); // TMR vector 255
    put(0x210, 1); // IRR vector 32
    put(offset::ICR_LOW, 0x000C_C50E);
    put(offset::ICR_HIGH, 0x0300_0000);
    put(offset::LVT_TIMER, 0x0002_00EF);
    put(offset::LVT_LINT0, 0x0001_D700);
    put(offset::TIMER_INITIAL, 1000);
    put(offset::TIMER_CURRENT, 999);
    put(offset::TIMER_DIVIDE, 0b1011);

    let page = LapicPage::from_bytes(&bytes, &Limits::default()).unwrap();
    assert_eq!(page.as_bytes().as_slice(), bytes);
    assert_eq!(
        (page.id(), page.version(), page.max_lvt_entry()),
        (7, 0x14, 6)
    );
    assert_eq!((page.tpr(), page.ppr()), (0x35, 0x60));
    assert!(page.ppr_is_consistent());
    assert!(page.software_enabled());
    assert_eq!(page.spurious_vector(), 0xFF);
    assert_eq!(page.highest(Bank::Isr), Some(97));
    assert_eq!(page.highest(Bank::Tmr), Some(255));
    assert!(page.vector_bit(Bank::Irr, 32) && !page.vector_bit(Bank::Irr, 33));

    let icr = page.icr();
    assert_eq!(
        (
            icr.vector(),
            icr.message_type(),
            icr.shorthand(),
            icr.destination()
        ),
        (0x0E, 5, 3, 3)
    );
    assert!(icr.level_assert() && icr.level_triggered());
    assert!(!icr.logical_destination() && !icr.delivery_pending());

    let timer = page.lvt(LvtKind::Timer);
    assert_eq!(
        (timer.vector(), timer.timer_mode(), timer.masked()),
        (0xEF, 1, false)
    );
    let lint0 = page.lvt(LvtKind::Lint0);
    assert_eq!(lint0.delivery_mode(), 7);
    assert!(
        lint0.masked() && lint0.level_triggered() && lint0.remote_irr() && lint0.delivery_pending()
    );
    assert_eq!(
        (page.timer_initial_count(), page.timer_current_count()),
        (1000, 999)
    );
    assert_eq!(page.timer_divisor(), 1);
}

#[test]
fn round_trip_through_the_setters() {
    let mut page = LapicPage::default();
    assert!(page.set_reg(offset::TPR, 0x20));
    for v in [16, 63, 64, 200] {
        page.set_vector_bit(Bank::Irr, v, true);
    }
    page.set_vector_bit(Bank::Irr, 200, false);
    let again = LapicPage::from_bytes(page.as_bytes(), &Limits::default()).unwrap();
    assert_eq!(again, page);
    assert_eq!(again.tpr(), 0x20);
    assert_eq!(again.highest(Bank::Irr), Some(64));
    // Vector 63 is bit 31 of the second register.
    assert_eq!(again.reg(0x210), Some(1 << 31));
    assert_eq!(again.reg(0x84), None);
    assert_eq!(again.reg(PAGE_LEN), None);
    assert!(!page.set_reg(0x84, 1) && !page.set_reg(usize::MAX - 15, 1));
}

#[test]
fn divide_values() {
    let mut page = LapicPage::default();
    for (reg, want) in [
        (0, 2),
        (1, 4),
        (2, 8),
        (3, 16),
        (8, 32),
        (9, 64),
        (10, 128),
        (11, 1),
    ] {
        page.set_reg(offset::TIMER_DIVIDE, reg);
        assert_eq!(page.timer_divisor(), want, "{reg:#x}");
    }
}

#[test]
fn ppr_rule() {
    let consistent = |tpr, isr: Option<u8>, ppr| {
        let mut page = LapicPage::default();
        page.set_reg(offset::TPR, tpr);
        page.set_reg(offset::PPR, ppr);
        if let Some(v) = isr {
            page.set_vector_bit(Bank::Isr, v, true);
        }
        page.ppr_is_consistent()
    };
    assert!(consistent(0x45, Some(0x31), 0x45) && !consistent(0x45, Some(0x31), 0x40));
    assert!(consistent(0x25, Some(0x31), 0x30) && !consistent(0x25, Some(0x31), 0x31));
    assert!(consistent(0x35, Some(0x31), 0x35) && consistent(0x35, Some(0x31), 0x30));
    assert!(!consistent(0x35, Some(0x31), 0x31));
}

#[test]
fn every_prefix_is_refused() {
    let bytes = [0_u8; PAGE_LEN + 1];
    let parse = |n: usize| LapicPage::from_bytes(&bytes[..n], &Limits::default());
    for n in 0..PAGE_LEN {
        assert!(
            matches!(parse(n), Err(Error::Truncated { .. })),
            "prefix {n}"
        );
    }
    assert!(parse(PAGE_LEN).is_ok());
    assert!(matches!(parse(PAGE_LEN + 1), Err(Error::Invalid { .. })));
    let small = Limits {
        max_alloc: 100,
        ..Limits::default()
    };
    assert!(matches!(
        LapicPage::from_bytes(&bytes[..PAGE_LEN], &small),
        Err(Error::Limit { .. })
    ));
}
