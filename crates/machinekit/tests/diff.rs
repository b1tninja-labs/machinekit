//! `machinekit diff` against files in a temp directory.

use std::path::{Path, PathBuf};
use std::process::Command;

use machinekit_core::Limits;
use machinekit_model::codec::{MachineState, VpState};
use machinekit_model::msr::MsrSet;
use machinekit_model::regs::Registers;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("machinekit-diff-{}-{name}", std::process::id()));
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

fn state(rip: u64, tsc: u64) -> Vec<u8> {
    let mut msrs = MsrSet::new();
    msrs.push(0x10, tsc);
    MachineState {
        vps: vec![VpState {
            registers: Some(Registers {
                rip,
                ..Registers::default()
            }),
            msrs: Some(msrs),
            xsave: Some(vec![0; 576]),
            ..VpState::default()
        }],
        ..MachineState::default()
    }
    .to_bytes(&Limits::default())
    .unwrap()
}

fn run(args: &[&std::ffi::OsStr]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_machinekit"))
        .arg("diff")
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn diff(a: &Path, b: &Path, flags: &[&str]) -> (i32, String, String) {
    let mut args = vec![a.as_os_str(), b.as_os_str()];
    args.extend(flags.iter().map(std::ffi::OsStr::new));
    run(&args)
}

#[test]
fn exit_status_and_output() {
    let dir = Dir::new("output");
    let a = dir.file("a", &state(1, 5));
    let later = dir.file("later", &state(1, 6));
    let b = dir.file("b", &state(2, 5));

    assert_eq!(diff(&a, &a, &[]), (0, String::new(), String::new()));
    assert_eq!(diff(&a, &later, &[]), (0, String::new(), String::new()));
    assert_eq!(
        diff(&a, &later, &["--all"]),
        (1, "vp0.msr.0x00000010: 0x5 -> 0x6\n".into(), String::new())
    );
    assert_eq!(
        diff(&a, &b, &[]),
        (1, "vp0.rip: 0x1 -> 0x2\n".into(), String::new())
    );
}

#[test]
fn json() {
    let dir = Dir::new("json");
    let a = dir.file("a", &state(1, 5));
    let b = dir.file("b", &state(u64::MAX, 5));
    let quoted = |p: &Path| p.to_str().unwrap().replace('\\', "\\\\");

    let (code, out, _) = diff(&a, &b, &["--json"]);
    assert_eq!(code, 1);
    assert_eq!(
        out,
        format!(
            "{{\"a\":\"{}\",\"b\":\"{}\",\"differences\":[{{\"path\":\"vp0.rip\",\"a\":\"0x1\",\"b\":\"0xFFFFFFFFFFFFFFFF\"}}]}}\n",
            quoted(&a),
            quoted(&b)
        )
    );
    let (code, out, _) = diff(&a, &a, &["--json"]);
    assert_eq!(code, 0);
    assert!(out.ends_with("\"differences\":[]}\n"), "{out}");
}

#[test]
fn usage_unreadable_and_corrupt_are_2() {
    let dir = Dir::new("errors");
    let good = state(1, 5);
    let a = dir.file("a", &good);
    let mut bytes = good.clone();
    *bytes.last_mut().unwrap() ^= 1;
    let corrupt = dir.file("corrupt", &bytes);
    let cut = dir.file("cut", &good[..good.len() - 1]);

    for other in [corrupt, cut, dir.0.join("missing")] {
        for (x, y) in [(&a, &other), (&other, &a)] {
            let (code, out, err) = diff(x, y, &[]);
            assert_eq!((code, out.as_str()), (2, ""), "{err}");
            assert!(err.contains(other.to_str().unwrap()), "{err}");
        }
    }
    for args in [vec![], vec![a.as_os_str()], vec![a.as_os_str(); 3]] {
        let (code, _, err) = run(&args);
        assert_eq!(code, 2);
        assert!(err.starts_with("usage:"), "{err}");
    }
    assert_eq!(diff(&a, &a, &["--bogus"]).0, 2);
}
