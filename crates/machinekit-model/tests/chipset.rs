//! `chipset` obligations.

use machinekit_model::chipset::{Access, Chipset, PitChannel, RedirectionEntry, Rtc, RtcTime};

#[test]
fn state() {
    let mut chipset = Chipset::default();

    let io = &mut chipset.ioapic;
    assert_eq!(io.read_register(1), Some(0x0017_0011));
    assert_eq!(io.redirection.len(), 24);
    assert!(io.redirection.iter().all(|e| e.masked()));
    io.redirection[23] = RedirectionEntry(0xAB00_0000_0000_F931);
    let e = io.redirection[23];
    assert_eq!(
        (e.vector(), e.delivery_mode(), e.destination()),
        (0x31, 1, 0xAB)
    );
    assert!(e.logical_destination() && e.delivery_pending() && e.active_low());
    assert!(e.remote_irr() && e.level_triggered() && !e.masked());
    // Entry 23 is registers 3Eh (low) and 3Fh (high).
    assert_eq!(io.read_register(0x3E), Some(0x0000_F931));
    assert_eq!(io.read_register(0x3F), Some(0xAB00_0000));
    assert_eq!(io.read_register(0x40), None);
    assert_eq!(io.read_register(3), None);

    let pic = &mut chipset.pic.slave;
    pic.icw = [0x11, 0x70, 0x02, 0x03];
    pic.irr = 0x10;
    pic.isr = 0x04;
    assert_eq!(pic.vector(4), 0x74);
    assert!(pic.auto_eoi());
    assert_eq!(pic.status(), 0x10);
    pic.read_isr = true;
    assert_eq!(pic.status(), 0x04);

    chipset.pit[2] = PitChannel {
        access: Access::LowHigh,
        mode_bits: 7,
        bcd: true,
        out: true,
        ..PitChannel::default()
    };
    assert_eq!(chipset.pit[2].mode(), 3);
    assert_eq!(chipset.pit[2].status_byte(), 0b1011_1111);
    chipset.pit[0] = PitChannel {
        access: Access::Low,
        mode_bits: 4,
        null_count: true,
        ..PitChannel::default()
    };
    assert_eq!(chipset.pit[0].mode(), 4);
    assert_eq!(chipset.pit[0].status_byte(), 0b0101_1000);

    assert_eq!(chipset.clone(), chipset);
}

fn rtc(register_b: u8, clock: [u8; 7]) -> Rtc {
    let mut rtc = Rtc::default();
    for (at, byte) in [0, 2, 4, 6, 7, 8, 9].into_iter().zip(clock) {
        rtc.bank[at] = byte;
    }
    rtc.bank[0x0B] = register_b;
    rtc
}

#[test]
fn rtc_formats() {
    let want = RtcTime {
        second: 59,
        minute: 30,
        hour: 23,
        weekday: 4,
        day: 31,
        month: 12,
        year: 26,
    };
    // BCD 24-hour, BCD 12-hour with PM, binary 24-hour, binary 12-hour with PM.
    let bcd = [0x59, 0x30, 0x23, 4, 0x31, 0x12, 0x26];
    assert_eq!(rtc(0x02, bcd).time(), Some(want));
    assert_eq!(
        rtc(0x00, [0x59, 0x30, 0x91, 4, 0x31, 0x12, 0x26]).time(),
        Some(want)
    );
    assert_eq!(rtc(0x06, [59, 30, 23, 4, 31, 12, 26]).time(), Some(want));
    assert_eq!(rtc(0x04, [59, 30, 0x8B, 4, 31, 12, 26]).time(), Some(want));
    // 12 AM is midnight, 12 PM is noon.
    assert_eq!(
        rtc(0x00, [0, 0, 0x12, 1, 1, 1, 0]).time().map(|t| t.hour),
        Some(0)
    );
    assert_eq!(
        rtc(0x00, [0, 0, 0x92, 1, 1, 1, 0]).time().map(|t| t.hour),
        Some(12)
    );
    // Not BCD, and an hour out of range.
    assert_eq!(rtc(0x02, [0x5A, 0, 0, 1, 1, 1, 0]).time(), None);
    assert_eq!(rtc(0x02, [0, 0, 0x24, 1, 1, 1, 0]).time(), None);
    assert_eq!(rtc(0x00, [0, 0, 0, 1, 1, 1, 0]).time(), None);
}
