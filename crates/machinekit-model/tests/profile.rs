//! The text form of the compatibility profiles, well formed and hostile.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use machinekit_core::{Error, Limits};
use machinekit_model::compat::{ConfigVersion, SourceProfile, Vendor, check};
use machinekit_model::profile::{source, target};

const COMMON: &str = "vendor intel
host_signature 0x000a0655
generation 2
limit_processor_features false
limit_cpuid false
cpuid 0 0 1 0x756e6547 0x6c65746e 0x49656e69
synthetic_feature synic
device disk 0
offer 1 00000000-0000-0000-0000-000000000001 00000000000000000000000000000002
";

fn source_text() -> String {
    format!("# a comment\nmachinekit-profile 1 source\nversion 9.0\n{COMMON}")
}

fn target_text() -> String {
    format!("machinekit-profile 1 target\r\nsupports_version 9.0\n{COMMON}")
}

#[test]
fn every_directive_reaches_the_comparison() {
    let limits = Limits::default();
    let ours = source(source_text().as_bytes(), &limits).unwrap();
    let theirs = target(target_text().as_bytes(), &limits).unwrap();
    assert_eq!(ours.vendor, Some(Vendor::Intel));
    assert_eq!(ours.version, Some(ConfigVersion { major: 9, minor: 0 }));
    assert_eq!(ours.offers.as_ref().unwrap()[0].instance[15], 2);
    assert!(check(&ours, &theirs).is_ok());
}

#[test]
fn a_sub_channel_index_tells_offers_of_one_instance_apart() {
    let limits = Limits::default();
    let sub = "offer 2 00000000-0000-0000-0000-000000000001 00000000000000000000000000000002 1\n";
    let ours = source((source_text() + sub).as_bytes(), &limits).unwrap();
    let theirs = target((target_text() + sub).as_bytes(), &limits).unwrap();
    let offers = ours.offers.as_ref().unwrap();
    assert_eq!(
        (offers[0].subchannel_index, offers[1].subchannel_index),
        (0, 1)
    );
    assert!(check(&ours, &theirs).is_ok());
}

#[test]
fn absent_is_unknown_and_none_is_empty() {
    let limits = Limits::default();
    let bare = source(b"machinekit-profile 1 source\n", &limits).unwrap();
    assert_eq!(bare, SourceProfile::default());
    let empty = source(
        b"machinekit-profile 1 source\nnone device\nnone offer\nnone synthetic_feature\n",
        &limits,
    )
    .unwrap();
    assert_eq!(empty.devices, Some(BTreeSet::new()));
    assert_eq!(empty.offers, Some(Vec::new()));
    assert_eq!(empty.synthetic_features, Some(BTreeSet::new()));
}

#[test]
fn refuses_what_the_format_does_not_allow() {
    let limits = Limits::default();
    for (line, field) in [
        ("vendor via", "vendor"),
        ("vendor other:00", "vendor"),
        ("generation 3", "generation"),
        ("host_signature 0x100000000", "host_signature"),
        ("host_signature +1", "host_signature"),
        ("limit_cpuid yes", "limit_cpuid"),
        ("version 9", "version"),
        ("supports_version 9.0", "supports_version"),
        ("reoffered 00000000000000000000000000000001", "reoffered"),
        ("vendor intel\nvendor intel", "vendor"),
        ("device a b\ndevice a b", "device"),
        ("none device\ndevice a b", "none"),
        ("none cpuid", "none"),
        ("offer 1 00 00", "offer"),
        (
            "offer 1 00000000000000000000000000000001 00000000000000000000000000000002 0x10000",
            "offer",
        ),
        ("vendr intel", "directive"),
        ("vendor intel extra", "directive"),
        ("cpuid 1 2 3 4 5 6 7 8 9", "directive"),
    ] {
        let text = format!("machinekit-profile 1 source\n{line}\n");
        let got = source(text.as_bytes(), &limits);
        assert!(
            matches!(got, Err(Error::Invalid { field: f, .. }) if f == field),
            "{line}: {got:?}"
        );
    }
    for text in ["", "vendor intel\n", "machinekit-profile 2 source\n"] {
        assert!(source(text.as_bytes(), &limits).is_err(), "{text:?}");
    }
    // A profile cannot stand in for the other role.
    assert!(target(source_text().as_bytes(), &limits).is_err());
    assert!(matches!(
        source(b"machinekit-profile 1 source\n\xff", &limits),
        Err(Error::Invalid { offset: 28, .. })
    ));
}

#[test]
fn truncation_and_bit_flips_never_panic() {
    let limits = Limits::default();
    let text = target_text().into_bytes();
    for n in 0..text.len() {
        let _ = target(&text[..n], &limits);
    }
    for i in 0..text.len() {
        for bit in 0..8 {
            let mut bytes = text.clone();
            bytes[i] ^= 1 << bit;
            let _ = target(&bytes, &limits);
        }
    }
}

#[test]
fn bounded_by_the_limits() {
    let mut text = String::from("machinekit-profile 1 source\n");
    for i in 0..1000 {
        writeln!(text, "device disk {i}").unwrap();
    }
    for (limit, limits) in [
        (
            "max_count",
            Limits {
                max_count: 999,
                ..Limits::default()
            },
        ),
        (
            "max_total_alloc",
            Limits {
                max_total_alloc: 4096,
                ..Limits::default()
            },
        ),
        (
            "max_input",
            Limits {
                max_input: 100,
                ..Limits::default()
            },
        ),
        (
            "max_alloc",
            Limits {
                max_alloc: 100,
                ..Limits::default()
            },
        ),
    ] {
        let got = source(text.as_bytes(), &limits);
        assert!(
            matches!(got, Err(Error::Limit { limit: l, .. }) if l == limit),
            "{limit}: {got:?}"
        );
    }
    assert!(source(text.as_bytes(), &Limits::default()).is_ok());
}
