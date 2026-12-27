//! `machinekit convert` against files in a temp directory.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use machinekit_core::Limits;
use machinekit_core::container::{Container, MAGIC};
use machinekit_model::codec::{MachineState, OpaqueSection, VpState};
use machinekit_model::msr::MsrSet;
use machinekit_model::regs::Registers;

/// A directory removed when the test ends, passed or not.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("machinekit-convert-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One processor with registers and MSRs, and a section this version does not decode.
fn fixture() -> Vec<u8> {
    let mut msrs = MsrSet::new();
    msrs.push(0x10, 0x1234);
    MachineState {
        vps: vec![VpState {
            registers: Some(Registers {
                rflags: 2,
                rip: 0xfff0,
                ..Registers::default()
            }),
            msrs: Some(msrs),
            ..VpState::default()
        }],
        sections: vec![OpaqueSection {
            id: 999,
            required: false,
            body: b"later".to_vec(),
        }],
        ..MachineState::default()
    }
    .to_bytes(&Limits::default())
    .unwrap()
}

fn run_in(directory: &Path, args: &[&OsStr]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_machinekit"))
        .current_dir(directory)
        .arg("convert")
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

/// `convert <input> --to mkstate <output> <flags>`, run in `dir`.
fn convert(
    dir: &Dir,
    input: impl AsRef<OsStr>,
    output: impl AsRef<OsStr>,
    flags: &[&str],
) -> (i32, String, String) {
    let mut args = vec![
        input.as_ref(),
        OsStr::new("--to"),
        OsStr::new("mkstate"),
        output.as_ref(),
    ];
    args.extend(flags.iter().map(OsStr::new));
    run_in(&dir.0, &args)
}

#[test]
fn writes_the_same_state_and_prints_the_report() {
    let dir = Dir::new("write");
    let bytes = fixture();
    let input = dir.file("in", &bytes);

    let (code, out, err) = convert(&dir, "in", "out", &[]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let written = fs::read(dir.0.join("out")).unwrap();
    assert_eq!(written, bytes);
    assert_eq!(
        out,
        format!("mkstate, {} bytes: 0 loss(es), 0 note(s)\n", bytes.len())
    );
    // The input is untouched and no temporary file is left.
    assert_eq!(fs::read(input).unwrap(), bytes);
    assert_eq!(dir.names(), ["in", "out"]);

    let (code, out, _) = convert(&dir, "in", "json", &["--json"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        format!(
            "{{\"input\":\"in\",\"output\":\"json\",\"to\":\"mkstate\",\"length\":{},\
             \"entries\":[],\"assumptions\":[],\"losses\":0}}\n",
            bytes.len()
        )
    );

    // Sections in another order are read and written in this project's order.
    let limits = Limits::default();
    let mut container = Container::parse(&bytes, &limits).unwrap();
    container.sections.reverse();
    let reordered = container.to_bytes(&limits).unwrap();
    assert_ne!(reordered, bytes);
    dir.file("reordered", &reordered);
    assert_eq!(convert(&dir, "reordered", "canonical", &[]).0, 0);
    assert_eq!(fs::read(dir.0.join("canonical")).unwrap(), bytes);
}

#[test]
fn an_existing_output_needs_force() {
    let dir = Dir::new("clobber");
    let bytes = fixture();
    dir.file("in", &bytes);
    dir.file("out", b"precious");

    let (code, out, err) = convert(&dir, "in", "out", &[]);
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    assert!(err.contains("already exists"), "{err}");
    assert_eq!(fs::read(dir.0.join("out")).unwrap(), b"precious");

    let (code, _, err) = convert(&dir, "in", "out", &["--force"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read(dir.0.join("out")).unwrap(), bytes);
    assert_eq!(dir.names(), ["in", "out"]);

    fs::create_dir(dir.0.join("sub")).unwrap();
    for flags in [&[][..], &["--force"][..]] {
        let (code, _, err) = convert(&dir, "in", "sub", flags);
        assert_eq!(code, 2);
        assert!(err.contains("not a file"), "{err}");
    }
}

#[test]
fn the_input_is_never_written_over() {
    let dir = Dir::new("over");
    // Not in canonical order, so that writing over it would be seen.
    let limits = Limits::default();
    let canonical = fixture();
    let mut container = Container::parse(&canonical, &limits).unwrap();
    container.sections.reverse();
    let bytes = container.to_bytes(&limits).unwrap();
    let input = dir.file("in", &bytes);
    fs::create_dir(dir.0.join("sub")).unwrap();
    fs::hard_link(&input, dir.0.join("hard")).unwrap();

    let mut spellings: Vec<PathBuf> = vec![
        "in".into(),
        "./in".into(),
        "sub/../in".into(),
        input.clone(),
        "hard".into(),
    ];
    if cfg!(windows) {
        spellings.push("IN".into());
    }
    // Making a link needs a privilege on some systems.
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&input, dir.0.join("soft")).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&input, dir.0.join("soft")).is_ok();
    #[cfg(not(any(unix, windows)))]
    let linked = false;
    if linked {
        spellings.push("soft".into());
    }

    for output in &spellings {
        for flags in [&[][..], &["--force"][..]] {
            let (code, out, err) = convert(&dir, "in", output, flags);
            assert_eq!((code, out.as_str()), (2, ""), "{output:?} {flags:?}: {err}");
            assert!(err.contains("is the input file"), "{output:?}: {err}");
            assert_eq!(fs::read(&input).unwrap(), bytes, "{output:?} {flags:?}");
        }
    }
    // The other way round: the input named through the link.
    if linked {
        let (code, _, err) = convert(&dir, "soft", "in", &["--force"]);
        assert_eq!(code, 2);
        assert!(err.contains("is the input file"), "{err}");
    }
}

#[test]
fn a_failure_writes_nothing() {
    let dir = Dir::new("failure");
    let good = fixture();
    let refused = |input: &str, expected: &str| {
        for flags in [&[][..], &["--force"][..]] {
            let (code, out, err) = convert(&dir, input, "out", flags);
            assert_eq!((code, out.as_str()), (2, ""), "{input}: {err}");
            assert!(err.contains(expected), "{input}: {err}");
            assert!(!dir.0.join("out").exists(), "{input}");
        }
    };

    // The parsers are cut at every prefix in their own crates; a process per case, so a sample is enough here.
    for len in (0..good.len()).step_by(37).chain([good.len() - 1]) {
        dir.file("cut", &good[..len]);
        refused("cut", "cut: ");
    }
    let mut flipped = good.clone();
    *flipped.last_mut().unwrap() ^= 1;
    dir.file("flipped", &flipped);
    refused("flipped", "CRC-32C");

    // More sections than the reader limit.
    let count = u32::try_from(Limits::default().max_count + 1).unwrap();
    let mut many = MAGIC.to_vec();
    many.extend_from_slice(&[1, 0, 0, 0]);
    many.extend_from_slice(&count.to_le_bytes());
    many.extend_from_slice(&24_u64.to_le_bytes());
    dir.file("many", &many);
    refused("many", "limit max_count");

    refused("missing", "missing: ");
    refused("sub", "sub: ");

    // A failed run leaves an existing output as it was.
    dir.file("out", b"precious");
    assert_eq!(convert(&dir, "flipped", "out", &["--force"]).0, 2);
    assert_eq!(fs::read(dir.0.join("out")).unwrap(), b"precious");

    dir.file("good", &good);
    assert_eq!(convert(&dir, "good", "no/such/directory", &[]).0, 2);
    assert_eq!(dir.names(), ["cut", "flipped", "good", "many", "out"]);
}

#[test]
fn usage_and_targets_without_a_writer() {
    let dir = Dir::new("usage");
    dir.file("in", &fixture());
    let run = |line: &str| {
        let args: Vec<&OsStr> = line.split_whitespace().map(OsStr::new).collect();
        let (code, out, err) = run_in(&dir.0, &args);
        assert_eq!((code, out.as_str()), (2, ""), "{line}: {err}");
        err
    };
    for line in [
        "",
        "in out",
        "in --to mkstate",
        "in out --to",
        "in --to raw out",
        "in --to mkstate out extra",
        "in --to mkstate --to mkstate out",
        "in --to mkstate out --bogus",
    ] {
        assert!(run(line).starts_with("usage:"), "{line}");
    }
    for (target, expected) in [
        ("whp", "register values"),
        ("kvm", "readers only"),
        ("xen", "no xen family"),
        ("qemu", "no qemu family"),
        ("hyperv-vmrs", "no saved state layout"),
    ] {
        let err = run(&format!("in --to {target} out"));
        assert!(err.contains(expected), "{target}: {err}");
    }
    for line in ["guest.vmrs --to mkstate out", "in --to mkstate out.VMRS"] {
        assert!(run(line).contains("`hyperv-vmrs` family"), "{line}");
    }
    assert_eq!(dir.names(), ["in"]);
}
