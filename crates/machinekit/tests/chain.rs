//! `machinekit chain` on small VHDX files built in a temporary directory.

#![cfg(feature = "chain")]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

#[path = "../../machinekit-chain/tests/support/mod.rs"]
mod support;
use support::{base, child};

/// A directory removed when the test ends, passed or not.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let id = std::process::id();
        let path = std::env::temp_dir().join(format!("machinekit-chain-{name}-{id}"));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn chain(dir: &TempDir, names: &[&str]) -> (Option<i32>, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_machinekit"))
        .current_dir(&dir.0)
        .arg("chain")
        .args(names)
        .output()
        .unwrap();
    (
        status.code(),
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

#[test]
fn chain_command() {
    let dir = TempDir::new("command");
    let base_ = base(1, 11);
    let mid = child(&base_, 1, 2, 12, ".\\base.vhdx");
    let leaf = child(&base_, 2, 3, 13, ".\\mid.avhdx");
    let all = [
        ("leaf.avhdx", &leaf),
        ("mid.avhdx", &mid),
        ("base.vhdx", &base_),
    ];
    for (name, bytes) in all {
        fs::write(dir.0.join(name), bytes).unwrap();
    }

    let (code, out, err) = chain(&dir, &["leaf.avhdx", "mid.avhdx", "base.vhdx"]);
    assert_eq!((code, err.as_str()), (Some(0), ""), "{out}");
    assert!(
        out.contains("link 0 -> 1") && out.contains("link 1 -> 2"),
        "{out}"
    );
    assert!(out.contains("chain intact: 3 files"), "{out}");

    // The parents are next to the leaf, under the names it records, and are not looked for.
    let (code, out, _) = chain(&dir, &["leaf.avhdx"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("missing: the parent of leaf.avhdx"), "{out}");
    assert!(out.contains(".\\mid.avhdx"), "{out}");
    assert!(!out.contains("base.vhdx"), "{out}");

    let (code, out, _) = chain(&dir, &["leaf.avhdx", "base.vhdx", "mid.avhdx"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("reordered:"), "{out}");
    assert!(out.contains("chain broken: 2 problems"), "{out}");

    fs::write(dir.0.join("junk.vhdx"), b"not a disk").unwrap();
    let (code, out, _) = chain(&dir, &["junk.vhdx"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("unreadable: junk.vhdx"), "{out}");

    for names in [&["absent.vhdx"][..], &["leaf.avhdx", "."]] {
        let (code, out, err) = chain(&dir, names);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{names:?}");
        assert!(err.contains("cannot read"), "{err}");
    }
    let (code, _, err) = chain(&dir, &["base.vhdx"; 65]);
    assert_eq!(code, Some(2));
    assert!(err.contains("more than 64 files"), "{err}");
    for names in [&[][..], &["--follow", "leaf.avhdx"]] {
        let (code, _, err) = chain(&dir, names);
        assert_eq!(code, Some(2), "{names:?}");
        assert!(err.contains("machinekit chain <leaf.avhdx>"), "{err}");
    }

    // Nothing was written.
    for (name, bytes) in all {
        assert_eq!(&fs::read(dir.0.join(name)).unwrap(), bytes, "{name}");
    }
}
