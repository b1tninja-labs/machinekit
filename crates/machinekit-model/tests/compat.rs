//! `compat::*` rows of `ROADMAP.md` M5, over synthetic profiles.

use std::collections::BTreeSet;

use machinekit_model::compat::{
    Blocker, Check, ConfigVersion, CpuidLeaf, Device, Generation, MATRIX, Offer, ProcessorLimits,
    Reoffer, Side, SourceProfile, TargetProfile, Vendor, check,
};

const V9: ConfigVersion = ConfigVersion { major: 9, minor: 0 };

fn leaf(leaf: u32, subleaf: u32, registers: [u32; 4]) -> CpuidLeaf {
    CpuidLeaf {
        leaf,
        subleaf,
        registers,
    }
}

fn offer(relid: u32, instance: u8) -> Offer {
    Offer {
        relid,
        interface: [instance + 100; 16],
        instance: [instance; 16],
        subchannel_index: 0,
    }
}

/// Sub-channel `index` of `offer(_, instance)`.
fn subchannel(relid: u32, instance: u8, index: u16) -> Offer {
    Offer {
        subchannel_index: index,
        ..offer(relid, instance)
    }
}

fn disk() -> Device {
    Device {
        kind: "disk".into(),
        id: "0".into(),
    }
}

/// A source and a target with nothing between them.
fn pair() -> (SourceProfile, TargetProfile) {
    // `GenuineIntel` in EBX, ECX, EDX.
    let cpuid = vec![
        leaf(0, 0, [1, 0x756e_6547, 0x6c65_746e, 0x4965_6e69]),
        leaf(1, 0, [0x000a_0655, 0, 0b11, 0]),
    ];
    let limits = ProcessorLimits {
        limit_processor_features: Some(false),
        limit_cpuid: Some(false),
    };
    let source = SourceProfile {
        vendor: Some(Vendor::Intel),
        host_signature: Some(0x000a_0655),
        generation: Some(Generation::Two),
        version: Some(V9),
        limits,
        cpuid: Some(cpuid.clone()),
        synthetic_features: Some(BTreeSet::from(["synic".to_owned()])),
        devices: Some(BTreeSet::from([disk()])),
        offers: Some(vec![offer(1, 1), offer(2, 2)]),
    };
    let target = TargetProfile {
        vendor: source.vendor,
        host_signature: source.host_signature,
        generation: source.generation,
        supported_versions: Some(BTreeSet::from([V9])),
        limits,
        cpuid: Some(cpuid),
        synthetic_features: source.synthetic_features.clone(),
        devices: source.devices.clone(),
        offers: source.offers.clone(),
        reoffered: BTreeSet::new(),
    };
    (source, target)
}

fn blockers(source: &SourceProfile, target: &TargetProfile) -> Vec<Blocker> {
    check(source, target).map_or_else(|r| r.blockers().cloned().collect(), |_| Vec::new())
}

fn after(change: impl FnOnce(&mut SourceProfile, &mut TargetProfile)) -> Vec<Blocker> {
    let (mut source, mut target) = pair();
    change(&mut source, &mut target);
    blockers(&source, &target)
}

#[test]
fn matrix() {
    let (source, target) = pair();
    let clear = check(&source, &target).expect("identical profiles");
    let all = [
        Check::Vendor,
        Check::Generation,
        Check::Version,
        Check::ProcessorLimits,
        Check::Cpuid,
        Check::SyntheticFeatures,
        Check::Devices,
        Check::Vmbus,
    ];
    assert_eq!(clear.checks, all);
    assert_eq!(clear.reoffered, []);
    assert!(MATRIX.iter().all(|row| !row.requires.is_empty()));
    assert!(
        MATRIX
            .iter()
            .all(|row| !row.cites.is_empty() || row.unconfirmed.is_some())
    );

    assert_eq!(
        after(|_, t| t.generation = Some(Generation::One)),
        [Blocker::Generation {
            source: Generation::Two,
            target: Generation::One
        }]
    );
    let older = ConfigVersion { major: 8, minor: 0 };
    assert_eq!(
        after(|_, t| t.supported_versions = Some(BTreeSet::from([older]))),
        [Blocker::Version(V9)]
    );
    assert_eq!(
        after(|_, t| t.synthetic_features = Some(BTreeSet::new())),
        [Blocker::SyntheticFeature("synic".into())]
    );
    assert_eq!(
        after(|_, t| t.devices = Some(BTreeSet::new())),
        [Blocker::Device(disk())]
    );
    // More than the source used is not a loss.
    assert_eq!(
        after(|s, _| {
            s.synthetic_features = Some(BTreeSet::new());
            s.devices = Some(BTreeSet::new());
        }),
        []
    );
}

#[test]
fn refuse() {
    // Nothing known is refused on every row, never passed.
    let refusal = check(&SourceProfile::default(), &TargetProfile::default()).unwrap_err();
    let seen: BTreeSet<Check> = refusal.blockers().map(Blocker::check).collect();
    assert_eq!(seen, MATRIX.iter().map(|row| row.check).collect());
    assert!(
        refusal
            .blockers()
            .all(|b| matches!(b, Blocker::Unknown { .. }))
    );

    let (source, mut target) = pair();
    target.devices = None;
    target.generation = Some(Generation::One);
    target.vendor = Some(Vendor::Amd);
    let refusal = check(&source, &target).unwrap_err();
    let order: Vec<Check> = refusal.blockers().map(Blocker::check).collect();
    assert_eq!(
        order,
        [
            Check::Vendor,
            // The target's leaf 0 still says Intel.
            Check::Vendor,
            Check::Generation,
            Check::Devices
        ]
    );
    assert_eq!(
        *refusal.first(),
        Blocker::Vendor {
            source: Vendor::Intel,
            target: Vendor::Amd
        }
    );
    let text = refusal.to_string();
    assert!(text.starts_with("refused: Vendor {"), "{text}");
    assert!(text.contains("4 blocker(s)"), "{text}");
    assert!(
        text.contains("Generation") && text.contains("devices"),
        "{text}"
    );
}

#[test]
fn cpuid() {
    let extra = leaf(7, 0, [0, 1, 0, 0]);
    let differs = |source, target| Blocker::Cpuid {
        leaf: 7,
        subleaf: 0,
        source,
        target,
    };
    // Missing on the target, and added by it: both change what the guest reads.
    assert_eq!(
        after(|s, _| s.cpuid.as_mut().unwrap().push(extra)),
        [differs(Some(extra.registers), None)]
    );
    assert_eq!(
        after(|_, t| t.cpuid.as_mut().unwrap().push(extra)),
        [differs(None, Some(extra.registers))]
    );
    assert_eq!(
        after(|_, t| t.cpuid.as_mut().unwrap().push(leaf(7, 0, [0; 4]))),
        []
    );
    // A superset of feature bits is still a difference, and so is a subset.
    for bits in [0b111, 0b01] {
        let found = after(|_, t| t.cpuid.as_mut().unwrap()[1].registers[2] = bits);
        assert!(
            matches!(found[..], [Blocker::Cpuid { leaf: 1, .. }]),
            "{found:?}"
        );
    }
    assert_eq!(
        after(|_, t| {
            let list = t.cpuid.as_mut().unwrap();
            let again = list[1];
            list.push(again);
        }),
        [Blocker::DuplicateLeaf {
            side: Side::Target,
            leaf: 1,
            subleaf: 0
        }]
    );
    assert!(matches!(
        after(|s, _| s.cpuid = Some(Vec::new()))[..],
        [Blocker::Unknown {
            check: Check::Cpuid,
            side: Side::Source,
            ..
        }]
    ));
}

#[test]
fn vmbus() {
    let relid = Blocker::Relid {
        instance: [2; 16],
        subchannel_index: 0,
        source: 2,
        target: 3,
    };
    assert_eq!(
        after(|_, t| t.offers.as_mut().unwrap()[1].relid = 3),
        [relid]
    );
    assert_eq!(
        after(|_, t| {
            t.offers.as_mut().unwrap().pop();
            // A rescind with no new offer is a lost device.
            t.reoffered.insert([2; 16]);
        }),
        [Blocker::OfferMissing(offer(2, 2))]
    );
    assert_eq!(
        after(|_, t| {
            t.offers.as_mut().unwrap()[1].interface = [9; 16];
            t.reoffered.insert([2; 16]);
        }),
        [Blocker::OfferInterface {
            instance: [2; 16],
            subchannel_index: 0
        }]
    );
    assert_eq!(
        after(|_, t| t.offers.as_mut().unwrap().push(offer(3, 3))),
        [Blocker::OfferAdded(offer(3, 3))]
    );
    assert_eq!(
        after(|_, t| t.offers.as_mut().unwrap()[1].relid = 1)[0],
        Blocker::DuplicateOffer {
            side: Side::Target,
            offer: Offer {
                relid: 1,
                ..offer(2, 2)
            }
        }
    );

    let (source, mut target) = pair();
    let offers = target.offers.as_mut().unwrap();
    offers[1].relid = 3;
    offers.push(offer(4, 4));
    target.reoffered = BTreeSet::from([[2; 16], [4; 16]]);
    let clear = check(&source, &target).expect("declared changes");
    assert_eq!(
        clear.reoffered,
        [
            Reoffer {
                instance: [2; 16],
                subchannel_index: 0,
                source: Some(2),
                target: 3
            },
            Reoffer {
                instance: [4; 16],
                subchannel_index: 0,
                source: None,
                target: 4
            }
        ]
    );
}

#[test]
fn limits() {
    let other = 0x000b_0671;
    assert_eq!(
        after(|_, t| t.host_signature = Some(other)),
        [Blocker::ProcessorWithoutLimit {
            source: 0x000a_0655,
            target: other
        }]
    );
    let limited = |s: &mut SourceProfile, t: &mut TargetProfile| {
        s.limits.limit_processor_features = Some(true);
        t.limits.limit_processor_features = Some(true);
        t.host_signature = Some(other);
    };
    assert_eq!(after(limited), []);
    // The limit does not excuse a CPUID difference.
    let found = after(|s, t| {
        limited(s, t);
        t.cpuid.as_mut().unwrap()[1].registers[2] = 1;
    });
    assert!(matches!(found[..], [Blocker::Cpuid { .. }]), "{found:?}");
    // A setting is never changed to make the move fit.
    assert_eq!(
        after(|s, _| s.limits.limit_cpuid = Some(true)),
        [Blocker::LimitSetting {
            setting: "LimitCPUID",
            source: true
        }]
    );
    assert_eq!(
        after(|_, t| t.limits.limit_processor_features = Some(true)),
        [Blocker::LimitSetting {
            setting: "LimitProcessorFeatures",
            source: false
        }]
    );
    assert_eq!(
        after(|s, _| s.host_signature = None),
        [Blocker::Unknown {
            check: Check::ProcessorLimits,
            side: Side::Source,
            what: "host_signature"
        }]
    );
}

#[test]
fn vendor() {
    // `AuthenticAMD` in EBX, ECX, EDX.
    let amd = [1, 0x6874_7541, 0x444d_4163, 0x6974_6e65];
    assert_eq!(Vendor::from_leaf0(amd[1], amd[2], amd[3]), Vendor::Amd);
    let found = after(|_, t| {
        t.vendor = Some(Vendor::Amd);
        t.cpuid.as_mut().unwrap()[0].registers = amd;
        t.limits.limit_processor_features = Some(true);
    });
    assert_eq!(
        found[0],
        Blocker::Vendor {
            source: Vendor::Intel,
            target: Vendor::Amd
        }
    );
    assert_eq!(
        after(|_, t| t.cpuid.as_mut().unwrap()[0].registers = amd)[0],
        Blocker::VendorContradiction(Side::Target)
    );
}

/// [`pair`] with a sub-channel of the second channel at both ends.
fn with_subchannel(edit: impl FnOnce(&mut SourceProfile, &mut TargetProfile)) -> Vec<Blocker> {
    after(|s, t| {
        s.offers.as_mut().unwrap().push(subchannel(3, 2, 1));
        t.offers.as_mut().unwrap().push(subchannel(3, 2, 1));
        edit(s, t);
    })
}

#[test]
fn identical_profiles_with_a_sub_channel_are_clear() {
    assert_eq!(with_subchannel(|_, _| {}), []);
}

#[test]
fn sub_channel_differences_are_refused() {
    assert_eq!(
        with_subchannel(|_, t| {
            t.offers.as_mut().unwrap().pop();
            t.reoffered.insert([2; 16]);
        }),
        [Blocker::OfferMissing(subchannel(3, 2, 1))]
    );
    assert_eq!(
        with_subchannel(|_, t| t.offers.as_mut().unwrap()[2].relid = 4),
        [Blocker::Relid {
            instance: [2; 16],
            subchannel_index: 1,
            source: 3,
            target: 4
        }]
    );
    assert_eq!(
        with_subchannel(|_, t| t.offers.as_mut().unwrap().push(subchannel(4, 2, 2))),
        [Blocker::OfferAdded(subchannel(4, 2, 2))]
    );
    // The same index twice is still a duplicate.
    assert_eq!(
        with_subchannel(|_, t| t.offers.as_mut().unwrap().push(subchannel(4, 2, 1)))[0],
        Blocker::DuplicateOffer {
            side: Side::Target,
            offer: subchannel(4, 2, 1)
        }
    );
    // Equal profiles do not excuse a sub-channel that has no primary, or another interface than its primary.
    for bad in [
        subchannel(4, 3, 1),
        Offer {
            interface: [9; 16],
            ..subchannel(4, 1, 1)
        },
    ] {
        assert_eq!(
            with_subchannel(|s, t| {
                s.offers.as_mut().unwrap().push(bad);
                t.offers.as_mut().unwrap().push(bad);
            }),
            [Side::Source, Side::Target]
                .map(|side| Blocker::SubchannelWithoutPrimary { side, offer: bad })
        );
    }
}
