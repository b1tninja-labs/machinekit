//! `chipset` obligations.

use machinekit_model::chipset::{
    Access, CMOS_BANK, Chipset, PitChannel, RedirectionEntry, Rtc, RtcTime,
};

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

#[test]
fn ioapic_id_irr_and_the_other_pic() {
    let mut chipset = Chipset::default();
    chipset.ioapic.id = 0x0500_0000;
    chipset.ioapic.arbitration = 0x0300_0000;
    chipset.ioapic.irr = 1 << 23;
    assert_eq!(chipset.ioapic.read_register(0), Some(0x0500_0000));
    assert_eq!(chipset.ioapic.read_register(2), Some(0x0300_0000));
    assert_eq!(chipset.ioapic.irr, 1 << 23);

    // Writing one 8259 leaves the other alone.
    chipset.pic.master.imr = 0xFB;
    chipset.pic.master.icw = [0x11, 0x08, 0x04, 0x01];
    assert_eq!(chipset.pic.master.vector(1), 0x09);
    assert!(!chipset.pic.master.auto_eoi());
    assert_eq!(chipset.pic.slave, Chipset::default().pic.slave);
}

type Flag = fn(RedirectionEntry) -> bool;

#[test]
fn each_redirection_flag_is_its_own_bit() {
    let flags: [(u32, Flag); 6] = [
        (11, RedirectionEntry::logical_destination),
        (12, RedirectionEntry::delivery_pending),
        (13, RedirectionEntry::active_low),
        (14, RedirectionEntry::remote_irr),
        (15, RedirectionEntry::level_triggered),
        (16, RedirectionEntry::masked),
    ];
    for bit in 0..64 {
        for (at, flag) in flags {
            assert_eq!(flag(RedirectionEntry(1 << bit)), bit == at, "bit {bit}");
        }
    }
}

#[test]
fn cmos_bytes() {
    let mut rtc = Rtc::default();
    assert_eq!(rtc.bank.len(), CMOS_BANK);
    assert_eq!(rtc.extended, None);
    for (at, byte) in rtc.bank.iter_mut().zip(0..) {
        *at = byte;
    }
    assert_eq!(
        (
            rtc.register_a(),
            rtc.register_b(),
            rtc.register_c(),
            rtc.register_d()
        ),
        (0x0A, 0x0B, 0x0C, 0x0D)
    );
    rtc.extended = Some([0x5A; CMOS_BANK]);
    rtc.index = 0x7F;
    rtc.nmi_disabled = true;
    let chipset = Chipset {
        rtc: rtc.clone(),
        ..Chipset::default()
    };
    assert_eq!(chipset.rtc, rtc);
    assert_ne!(chipset, Chipset::default());
}
