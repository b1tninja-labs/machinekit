//! `machinekit validate` against files in a temp directory.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Command;

use machinekit_core::Limits;
use machinekit_model::codec::{MachineState, VpState};
use machinekit_model::msr::MsrSet;
use machinekit_model::regs::Registers;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("machinekit-validate-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A real-mode processor, which the validator accepts, changed by `change`.
fn state(change: impl FnOnce(&mut Registers)) -> Vec<u8> {
    let mut registers = Registers {
        rflags: 2,
        ..Registers::default()
    };
    change(&mut registers);
    encode(vec![VpState {
        registers: Some(registers),
        msrs: Some(MsrSet::new()),
        ..VpState::default()
    }])
}

fn encode(vps: Vec<VpState>) -> Vec<u8> {
    MachineState {
        vps,
        ..MachineState::default()
    }
    .to_bytes(&Limits::default())
    .unwrap()
}

fn validate(args: &[&OsStr]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_machinekit"))
        .arg("validate")
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

const PROFILE: &str = "vendor intel
host_signature 1
generation 2
limit_processor_features false
limit_cpuid false
cpuid 0 0 1 0x756e6547 0x6c65746e 0x49656e69
none synthetic_feature
none device
none offer
";

fn profiles(dir: &Dir) -> (PathBuf, PathBuf) {
    let source = format!("machinekit-profile 1 source\nversion 9.0\n{PROFILE}");
    let target = format!("machinekit-profile 1 target\nsupports_version 9.0\n{PROFILE}");
    (
        dir.file("source", source.as_bytes()),
        dir.file("target", target.as_bytes()),
    )
}

#[test]
fn every_finding_and_the_exit_status() {
    let dir = Dir::new("state");
    let good = dir.file("good", &state(|_| {}));
    let (code, out, err) = validate(&[good.as_os_str()]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    // What was not checked is said, not passed over.
    for expected in [
        "unknown: MemoryMap",
        "unknown: vp0: Apic",
        "0 blocker(s)",
        "no blocker found among these checks",
    ] {
        assert!(out.contains(expected), "no {expected:?} in {out}");
    }

    let bad = dir.file("bad", &state(|r| (r.rflags, r.cr8) = (0, 16)));
    let (code, out, _) = validate(&[bad.as_os_str()]);
    assert_eq!(code, 1);
    for expected in [
        "blocker: vp0: RflagsReserved",
        "blocker: vp0: Cr8Range",
        "2 blocker(s)",
    ] {
        assert!(out.contains(expected), "no {expected:?} in {out}");
    }
    assert!(!out.contains("no blocker found"), "{out}");
}

#[test]
fn a_state_with_nothing_to_check_is_blocked() {
    let dir = Dir::new("empty");
    let none = dir.file("none", &encode(Vec::new()));
    let msrs_only = dir.file(
        "msrs",
        &encode(vec![VpState {
            msrs: Some(MsrSet::new()),
            ..VpState::default()
        }]),
    );
    for file in [none, msrs_only] {
        let (code, out, _) = validate(&[file.as_os_str()]);
        assert_eq!(code, 1, "{out}");
        assert!(out.contains("blocker: "), "{out}");
    }
}

#[test]
fn target_runs_the_matrix() {
    let dir = Dir::new("target");
    let file = dir.file("state", &state(|_| {}));
    let (source, target) = profiles(&dir);
    let flag = OsStr::new;

    let (code, out, err) = validate(&[
        file.as_os_str(),
        flag("--source"),
        source.as_os_str(),
        flag("--target"),
        target.as_os_str(),
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("checks: state, Vendor, Generation"), "{out}");

    // Without a source profile every fact of the source is unknown, and that blocks.
    let (code, out, _) = validate(&[file.as_os_str(), flag("--target"), target.as_os_str()]);
    assert_eq!(code, 1);
    for check in [
        "Vendor",
        "Generation",
        "Version",
        "ProcessorLimits",
        "Cpuid",
        "SyntheticFeatures",
        "Devices",
        "Vmbus",
    ] {
        let expected = format!("blocker: {check}: Unknown");
        assert!(out.contains(&expected), "no {expected:?} in {out}");
    }

    // A target that says nothing blocks too.
    let bare = dir.file("bare", b"machinekit-profile 1 target\n");
    let (code, out, _) = validate(&[
        file.as_os_str(),
        flag("--source"),
        source.as_os_str(),
        flag("--target"),
        bare.as_os_str(),
    ]);
    assert_eq!(code, 1);
    assert!(out.contains("side: Target"), "{out}");
}

#[test]
fn json() {
    let dir = Dir::new("json");
    let file = dir.file("state", &state(|r| r.cr8 = 16));
    let quoted = file.to_str().unwrap().replace('\\', "\\\\");
    let (code, out, _) = validate(&[file.as_os_str(), OsStr::new("--json")]);
    assert_eq!(code, 1);
    assert!(
        out.starts_with(&format!(
            "{{\"file\":\"{quoted}\",\"source\":null,\"target\":null,\"findings\":[{{\"severity\":\"unknown\""
        )),
        "{out}"
    );
    assert!(
        out.contains("{\"severity\":\"blocker\",\"check\":\"Cr8Range\",\"vp\":0,\"detail\":\""),
        "{out}"
    );
    assert!(
        out.ends_with("],\"checks\":[\"state\"],\"blockers\":1}\n"),
        "{out}"
    );
}

#[test]
fn usage_and_unreadable_input_are_2() {
    let dir = Dir::new("errors");
    let good = state(|_| {});
    let file = dir.file("state", &good);
    let cut = dir.file("cut", &good[..good.len() - 1]);
    let (source, target) = profiles(&dir);
    let missing = dir.0.join("missing");
    let (file, source, target) = (file.as_os_str(), source.as_os_str(), target.as_os_str());
    let flag = OsStr::new;

    for args in [
        vec![cut.as_os_str()],
        vec![missing.as_os_str()],
        vec![file, flag("--target"), missing.as_os_str()],
        // Each profile in the other's place.
        vec![file, flag("--target"), source],
        vec![file, flag("--source"), target, flag("--target"), target],
    ] {
        let (code, out, err) = validate(&args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}: {err}");
        assert!(err.starts_with("machinekit: "), "{err}");
    }
    for args in [
        vec![],
        vec![file, file],
        vec![file, flag("--target")],
        vec![file, flag("--source"), source],
        vec![file, flag("--target"), target, flag("--target"), target],
        vec![file, flag("--bogus")],
    ] {
        let (code, _, err) = validate(&args);
        assert_eq!(code, 2, "{args:?}");
        assert!(err.starts_with("usage:"), "{args:?}: {err}");
    }
}
