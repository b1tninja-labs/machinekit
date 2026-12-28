//! The checkpoint tree from hand-built exports. Every id, name and path here is made up.

use machinekit_chain::tree::{Association, Finding, SystemType, Tree};
use machinekit_core::{Error, Limits};

const CLASS: &str = r"\\EXAMPLE\root\virtualization\v2:Msvm_VirtualSystemSettingData.InstanceID=";

/// `Parent` as a JSON string, naming `id`.
fn parent(id: &str) -> String {
    let path = format!("{CLASS}\"{}\"", id.replace('\\', r"\\"));
    format!("\"{}\"", path.replace('\\', r"\\").replace('"', "\\\""))
}

/// An object with an id and, unless `of` is empty, a parent.
fn child(id: &str, of: &str) -> String {
    let of = if of.is_empty() {
        "null".to_owned()
    } else {
        parent(of)
    };
    format!(r#"{{"InstanceID":"{id}","Parent":{of}}}"#)
}

fn read(objects: &[String]) -> Tree {
    let text = format!("[{}]", objects.join(","));
    Tree::parse(text.as_bytes(), &Limits::default()).unwrap()
}

fn export() -> String {
    format!(
        r#"[
  {{
    "InstanceID": "Microsoft:made-up-vm",
    "ElementName": "example",
    "VirtualSystemIdentifier": "made-up-vm",
    "VirtualSystemType": "Microsoft:Hyper-V:System:Realized",
    "Parent": {current},
    "IsSaved": false,
    "UserSnapshotType": 5,
    "Notes": ["ignored"],
    "BootOrder": [0, 1, 2, 3]
  }},
  {{
    "InstanceID": "Microsoft:made-up-first",
    "VirtualSystemType": "Microsoft:Hyper-V:Snapshot:Realized",
    "Parent": null,
    "CreationTime": "\/Date(0)\/",
    "SnapshotDataRoot": "X:\\example",
    "GuestStateDataRoot": "X:\\example\\state",
    "GuestStateFile": "made-up-first.bin",
    "IsSaved": true
  }},
  {{
    "InstanceID": "Microsoft:made-up-second",
    "VirtualSystemType": "Microsoft:Hyper-V:Snapshot:Recovery",
    "Parent": {second}
  }}
]"#,
        current = parent("Microsoft:made-up-second"),
        second = parent("Microsoft:made-up-first"),
    )
}

#[test]
fn model() {
    let tree = Tree::parse(export().as_bytes(), &Limits::default()).unwrap();
    assert_eq!(tree.findings, []);
    assert_eq!(tree.nodes.len(), 3);
    assert_eq!(tree.roots().collect::<Vec<_>>(), [1]);
    assert_eq!(tree.children(1).collect::<Vec<_>>(), [2]);
    assert_eq!(tree.children(2).collect::<Vec<_>>(), [0]);

    let vm = &tree.nodes[0];
    assert_eq!(vm.system_type, Some(SystemType::Realized));
    assert_eq!(vm.element_name.as_deref(), Some("example"));
    assert_eq!(vm.system_identifier.as_deref(), Some("made-up-vm"));
    assert_eq!(vm.is_saved, Some(false));
    assert_eq!(vm.user_snapshot_type, Some(5));

    let first = &tree.nodes[1];
    assert_eq!(first.system_type, Some(SystemType::SnapshotRealized));
    assert_eq!(first.creation_time.as_deref(), Some("/Date(0)/"));
    assert_eq!(first.snapshot_data_root.as_deref(), Some(r"X:\example"));
    assert_eq!(
        first.guest_state_data_root.as_deref(),
        Some(r"X:\example\state")
    );
    assert_eq!(first.guest_state_file.as_deref(), Some("made-up-first.bin"));
    assert_eq!(first.is_saved, Some(true));
    assert_eq!(
        tree.nodes[2].system_type,
        Some(SystemType::SnapshotRecovery)
    );
}

#[test]
fn no_guess() {
    let tree = Tree::parse(export().as_bytes(), &Limits::default()).unwrap();
    // Names that invite a guess: the checkpoint's id, and exactly what its settings name.
    for file in [
        "Microsoft:made-up-first.vmrs",
        "made-up-first.vmrs",
        "made-up-first.bin",
        r"X:\example\state\made-up-first.bin",
    ] {
        assert_eq!(tree.associate(file), Association::Unassociated, "{file}");
    }
}

#[test]
fn every_system_type_string() {
    use SystemType as T;
    for (text, expected) in [
        ("System:Realized", T::Realized),
        ("System:Planned", T::Planned),
        ("Snapshot:Realized", T::SnapshotRealized),
        ("Snapshot:Recovery", T::SnapshotRecovery),
        ("Snapshot:Planned", T::SnapshotPlanned),
        ("Snapshot:Missing", T::SnapshotMissing),
        ("Snapshot:Replica:Standard", T::ReplicaStandard),
        (
            "Snapshot:Replica:ApplicationConsistent",
            T::ReplicaApplicationConsistent,
        ),
        (
            "Snapshot:Replica:PlannedFailover",
            T::ReplicaPlannedFailover,
        ),
        ("Made:Up", T::Other("Microsoft:Hyper-V:Made:Up".to_owned())),
    ] {
        let object = format!(r#"{{"VirtualSystemType":"Microsoft:Hyper-V:{text}"}}"#);
        let tree = Tree::parse(object.as_bytes(), &Limits::default()).unwrap();
        assert_eq!(tree.nodes[0].system_type, Some(expected));
    }
}

#[test]
fn cycles_are_cut_and_reported() {
    // 0 hangs off the cycle 1 -> 2 -> 3 -> 1, and 4 is its own parent.
    let tree = read(&[
        child("t", "a"),
        child("a", "b"),
        child("b", "c"),
        child("c", "a"),
        child("s", "s"),
    ]);
    assert_eq!(
        tree.findings,
        [
            Finding::Cycle {
                records: vec![1, 2, 3]
            },
            Finding::Cycle { records: vec![4] },
        ]
    );
    assert_eq!(tree.roots().collect::<Vec<_>>(), [1, 2, 3, 4]);
    assert_eq!(tree.nodes[0].parent, Some(1));
}

#[test]
fn duplicate_and_missing() {
    let tree = read(&[
        child("a", ""),
        child("a", ""),
        child("b", "a"),
        child("c", "gone"),
        r#"{"Parent":"Msvm_Other.InstanceID=\"a\""}"#.to_owned(),
        "7".to_owned(),
    ]);
    assert_eq!(
        tree.findings,
        [
            Finding::NotAnObject { record: 5 },
            Finding::MissingId { record: 4 },
            Finding::DuplicateId {
                instance_id: "a".to_owned(),
                records: vec![0, 1]
            },
            Finding::AmbiguousParent {
                record: 2,
                instance_id: "a".to_owned()
            },
            Finding::MissingParent {
                record: 3,
                instance_id: "gone".to_owned()
            },
            Finding::UnreadableParent { record: 4 },
        ]
    );
    assert!(tree.nodes.iter().all(|node| node.parent.is_none()));
}

#[test]
fn parent_path_forms() {
    // An id with characters the path has to escape.
    let id = r"m\\n";
    let tree = read(&[child(id, ""), child("x", r"m\n")]);
    assert_eq!(tree.nodes[1].parent, Some(0));

    for path in [
        "a",
        r#"Msvm_VirtualSystemSettingData.InstanceID=\"a"#,
        r#"Msvm_VirtualSystemSettingData.InstanceID=\"a\",Other=1"#,
        r#"NotMsvm_VirtualSystemSettingData.InstanceID=\"a\""#,
    ] {
        let tree = read(&[
            child("a", ""),
            format!(r#"{{"InstanceID":"x","Parent":"{path}"}}"#),
        ]);
        assert_eq!(
            tree.findings,
            [Finding::UnreadableParent { record: 1 }],
            "{path}"
        );
    }
}

#[test]
fn wrong_types_are_findings() {
    let text = br#"{"InstanceID":1,"IsSaved":"True","UserSnapshotType":65536,"ElementName":[]}"#;
    let tree = Tree::parse(text, &Limits::default()).unwrap();
    let wrong = |property| Finding::WrongType {
        record: 0,
        property,
    };
    assert_eq!(
        tree.findings,
        [
            wrong("InstanceID"),
            wrong("ElementName"),
            wrong("IsSaved"),
            wrong("UserSnapshotType"),
            Finding::MissingId { record: 0 },
        ]
    );
    assert!(matches!(
        Tree::parse(b"3", &Limits::default()),
        Err(Error::Invalid {
            field: "export",
            ..
        })
    ));
}

#[test]
fn truncation_and_bit_flips() {
    let text = export();
    for end in 0..text.len() {
        assert!(
            Tree::parse(&text.as_bytes()[..end], &Limits::default()).is_err(),
            "prefix {end}"
        );
    }
    for at in 0..text.len() {
        for bit in 0..8 {
            let mut bytes = text.clone().into_bytes();
            bytes[at] ^= 1 << bit;
            let _ = Tree::parse(&bytes, &Limits::default());
        }
    }
}

#[test]
fn a_long_chain_and_a_long_cycle() {
    let count = 20_000;
    let mut objects: Vec<String> = (0..count)
        .map(|i| child(&i.to_string(), &(i + 1).to_string()))
        .collect();
    objects.push(child(&count.to_string(), ""));
    assert_eq!(read(&objects).findings, []);
    objects[count] = child(&count.to_string(), "0");
    let tree = read(&objects);
    assert!(
        matches!(&tree.findings[..], [Finding::Cycle { records }] if records.len() == count + 1)
    );
}

#[test]
fn asking_every_node_for_its_children_is_not_quadratic() {
    let count = 60_000;
    let objects: Vec<String> = (0..count)
        .map(|i| {
            let of = if i == 0 {
                String::new()
            } else {
                format!("n{}", i - 1)
            };
            child(&format!("n{i}"), &of)
        })
        .collect();
    let tree = read(&objects);
    let began = std::time::Instant::now();
    for i in 0..count {
        let want: &[usize] = if i + 1 == count { &[] } else { &[i + 1] };
        assert!(tree.children(i).eq(want.iter().copied()), "node {i}");
    }
    assert_eq!(tree.children(count).count(), 0);
    let took = began.elapsed();
    assert!(took.as_secs() < 5, "{took:?}");
}

#[test]
fn nodes_are_charged_to_the_budget() {
    let text = format!("[{}]", ["{}"; 100].join(","));
    let nodes = 100 * size_of::<machinekit_chain::tree::Node>() as u64;
    let base = Limits::default();
    for (name, limits) in [
        (
            "max_alloc",
            Limits {
                max_alloc: nodes - 1,
                ..base
            },
        ),
        // The document and the nodes each fit; together they do not.
        (
            "max_total_alloc",
            Limits {
                max_total_alloc: nodes,
                ..base
            },
        ),
    ] {
        let got = Tree::parse(text.as_bytes(), &limits);
        assert!(
            matches!(got, Err(Error::Limit { limit, .. }) if limit == name),
            "{name}: {got:?}"
        );
    }
}
