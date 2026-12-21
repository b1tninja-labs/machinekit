//! The `machinekit` binary on a fixture built in a temporary directory.

use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use machinekit_core::Limits;
use machinekit_core::container::{Container, Section};

/// A directory removed when the test ends, passed or not.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("machinekit-cli-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_machinekit"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn inspect_fixture() {
    let dir = TempDir::new();
    let good = dir.0.join("good.mkstate");
    let bad = dir.0.join("bad.mkstate");
    let mut bytes = Container {
        minor: 0,
        sections: vec![
            Section::new(1, true, b"manifest"),
            Section::new(999, false, b"later"),
        ],
    }
    .to_bytes(&Limits::default())
    .unwrap();
    fs::write(&good, &bytes).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&bad, &bytes).unwrap();

    let inspect = OsStr::new("inspect");
    let output = run(&[inspect, good.as_os_str()]);
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8(output.stdout).unwrap();
    for expected in ["2 sections", "manifest", "999", "unknown", "optional"] {
        assert!(text.contains(expected), "no {expected:?} in {text}");
    }

    let output = run(&[inspect, bad.as_os_str()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("CRC-32C"));
    assert_eq!(output.stdout.len(), 0);

    let missing = dir.0.join("missing");
    assert_eq!(run(&[inspect, missing.as_os_str()]).status.code(), Some(2));
    assert_eq!(run(&[inspect, dir.0.as_os_str()]).status.code(), Some(2));
    assert_eq!(run(&[]).status.code(), Some(2));
    assert_eq!(run(&[inspect]).status.code(), Some(2));
}
