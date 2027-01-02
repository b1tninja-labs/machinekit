//! The `machinekit` binary on a fixture built in a temporary directory.

use std::ffi::OsStr;
use std::fs;
#[cfg(feature = "mem")]
use std::io::Write;
#[cfg(feature = "mem")]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Output};

use machinekit_core::Limits;
use machinekit_core::container::{Container, Section};

/// A directory removed when the test ends, passed or not.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let id = std::process::id();
        let path = std::env::temp_dir().join(format!("machinekit-cli-{name}-{id}"));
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
    let dir = TempDir::new("inspect");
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

/// Runs `mem <verb> <file> <rest>` and returns the status, stdout and stderr.
#[cfg(feature = "mem")]
fn run_mem(verb: &str, file: &Path, rest: &str) -> (Option<i32>, String, String) {
    let mut args = vec![OsStr::new("mem"), OsStr::new(verb), file.as_os_str()];
    args.extend(rest.split_whitespace().map(OsStr::new));
    let output = run(&args);
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[cfg(feature = "mem")]
#[test]
fn mem() {
    let dir = TempDir::new("mem");
    let dump = dir.0.join("flat.bin");
    // PML4 at 0x1000 -> PDPT 0x2000 -> PD 0x3000 -> PT 0x4000 -> page 0x5000, mapped read-only at gva 0.
    let mut bytes = vec![0_u8; 0x5010];
    for (at, value) in [
        (0x1000, 0x2007_u64),
        (0x2000, 0x3007),
        (0x3000, 0x4007),
        (0x4000, 0x5005),
    ] {
        bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    bytes[0x5000..].copy_from_slice(b"guest memory\0\x01\x02\xff");
    fs::write(&dump, &bytes).unwrap();

    let (code, out, _) = run_mem("read", &dump, "0x5000 16");
    assert_eq!(code, Some(0));
    assert_eq!(
        out,
        "0000000000005000  67 75 65 73 74 20 6d 65 6d 6f 72 79 00 01 02 ff  |guest memory....|\n"
    );
    // Partly and wholly outside the dump.
    let (code, out, err) = run_mem("read", &dump, "0x500e 4");
    assert_eq!(code, Some(1));
    assert!(out.contains(" 02 ff ?? ??"), "{out}");
    assert!(err.contains("2 bytes"), "{err}");
    assert_eq!(run_mem("read", &dump, "0x9000 1").0, Some(1));
    let (code, out, _) = run_mem("read", &dump, "0x10_000 1");
    assert_eq!((code, out.as_str()), (Some(2), ""));
    // With a base, the first byte of the file has that address.
    let (code, out, _) = run_mem("read", &dump, "0x105000 5 --base 0x100000");
    assert_eq!(code, Some(0));
    assert!(out.ends_with("|guest|\n"), "{out}");
    assert_eq!(run_mem("read", &dump, "0 0x1000001").0, Some(2));
    assert_eq!(run_mem("read", &dump, "0xffffffffffffffff 2").0, Some(2));

    let (code, out, _) = run_mem("translate", &dump, "0x1000 0xc --user");
    assert_eq!(code, Some(0));
    for expected in [
        "Pml4  at 0x1000",
        "Pt    at 0x4000",
        "gpa 0x500c",
        "writable false",
    ] {
        assert!(out.contains(expected), "no {expected:?} in {out}");
    }
    // A fault shows the walk so far.
    let (code, out, err) = run_mem("translate", &dump, "0x1000 0 --write");
    assert_eq!(code, Some(1));
    assert!(
        out.contains("Pt    at 0x4000") && !out.contains("gpa"),
        "{out}"
    );
    assert!(err.contains("page fault at Pt: ReadOnly"), "{err}");
    assert_eq!(
        run_mem("translate", &dump, "0x1000 0 --write --no-wp").0,
        Some(0)
    );
    // A table outside the dump, and a non-canonical address.
    let (code, _, err) = run_mem("translate", &dump, "0x80000 0");
    assert_eq!(code, Some(1));
    assert!(err.contains("not in the memory source"), "{err}");
    assert_eq!(
        run_mem("translate", &dump, "0x1000 0x800000000000").0,
        Some(1)
    );
    // The mode reaches the walk: as 5-level, the same CR3 needs one more level.
    let (_, out, _) = run_mem("translate", &dump, "0x1000 0 --mode 5level");
    assert!(out.contains("Pml5  at 0x1000"), "{out}");
    assert_eq!(
        run_mem("translate", &dump, "0x1000 0 --maxphys 53").0,
        Some(2)
    );

    // Every truncation of the dump is a clean refusal until the last table entry is whole.
    for len in [0, 0x1007, 0x2007, 0x3007, 0x4007, 0x4008] {
        fs::write(&dump, &bytes[..len]).unwrap();
        let expected = i32::from(len < 0x4008);
        assert_eq!(
            run_mem("translate", &dump, "0x1000 0").0,
            Some(expected),
            "{len:#x}"
        );
    }

    // Reading never changes the file.
    fs::write(&dump, &bytes).unwrap();
    run_mem("read", &dump, "0 64");
    assert_eq!(fs::read(&dump).unwrap(), bytes);

    let missing = dir.0.join("missing");
    assert_eq!(run_mem("read", &missing, "0 1").0, Some(2));
    assert_eq!(run_mem("read", &dir.0, "0 1").0, Some(2));
    assert_eq!(run_mem("read", &dump, "0").0, Some(2));
    assert_eq!(run_mem("read", &dump, "0 1 --write").0, Some(2));
    assert_eq!(
        run_mem("translate", &dump, "0x1000 0 --mode 3level").0,
        Some(2)
    );
    assert_eq!(run_mem("translate", &dump, "0x1000 zero").0, Some(2));
    assert_eq!(run_mem("walk", &dump, "0 0").0, Some(2));
}

/// A little-endian ELF64 core file with one `PT_LOAD` per `(p_paddr, file bytes, p_memsz)`.
#[cfg(feature = "mem")]
fn elf_core(segments: &[(u64, &[u8], u64)]) -> Vec<u8> {
    let mut out = b"\x7fELF\x02\x01\x01".to_vec();
    out.resize(16, 0);
    let put = |out: &mut Vec<u8>, value: u64, width: usize| {
        out.extend_from_slice(&value.to_le_bytes()[..width]);
    };
    let count = segments.len() as u64;
    // e_type to e_shstrndx.
    for (value, width) in [
        (4, 2),
        (62, 2),
        (1, 4),
        (0, 8),
        (64, 8),
        (0, 8),
        (0, 4),
        (64, 2),
        (56, 2),
        (count, 2),
        (0, 2),
        (0, 2),
        (0, 2),
    ] {
        put(&mut out, value, width);
    }
    let mut offset = 64 + 56 * count;
    for &(paddr, data, memsz) in segments {
        let filesz = data.len() as u64;
        // p_type, p_flags, p_offset, p_vaddr, p_paddr, p_filesz, p_memsz, p_align.
        for (value, width) in [
            (1, 4),
            (0, 4),
            (offset, 8),
            (0, 8),
            (paddr, 8),
            (filesz, 8),
            (memsz, 8),
            (0, 8),
        ] {
            put(&mut out, value, width);
        }
        offset += filesz;
    }
    for (_, data, _) in segments {
        out.extend_from_slice(data);
    }
    out
}

#[cfg(feature = "mem")]
#[test]
fn mem_elf_core() {
    let dir = TempDir::new("mem-elf");
    let file = dir.0.join("guest.core");
    // The tables of `mem`, from guest-physical 0x1000, in one segment; the data in another, half of it not in the file.
    let mut tables = vec![0_u8; 0x3008];
    for (at, value) in [
        (0, 0x2007_u64),
        (0x1000, 0x3007),
        (0x2000, 0x4007),
        (0x3000, 0x5005),
    ] {
        tables[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    let data = b"guest memory\0\x01\x02\xff";
    let bytes = elf_core(&[(0x5000, data, 32), (0x1000, &tables, 0x3008)]);
    fs::write(&file, &bytes).unwrap();

    for format in ["", " --format elf"] {
        let (code, out, err) = run_mem("read", &file, &format!("0x5000 16{format}"));
        assert_eq!((code, err.as_str()), (Some(0), ""));
        assert!(out.ends_with("|guest memory....|\n"), "{out}");

        let (code, out, err) = run_mem("translate", &file, &format!("0x1000 0xc --user{format}"));
        assert_eq!((code, err.as_str()), (Some(0), ""));
        assert!(out.contains("gpa 0x500c"), "{out}");
    }

    // Holes are named by address, and neighbouring rows make one range.
    let (code, out, err) = run_mem("read", &file, "0x4ff8 72");
    assert_eq!(code, Some(1));
    assert!(out.starts_with("0000000000004ff8  ?? ??"), "{out}");
    assert_eq!(
        err.lines().collect::<Vec<_>>(),
        [
            "machinekit: hole at 0x4ff8, 8 bytes",
            "machinekit: hole at 0x5010, 48 bytes",
            "machinekit: 56 bytes are not in the dump",
        ]
    );
    let (code, _, err) = run_mem("translate", &file, "0x80000 0");
    assert_eq!(code, Some(1));
    assert!(err.contains("not in the memory source"), "{err}");

    // As a flat dump, the same file is its own bytes.
    let (code, out, _) = run_mem("read", &file, "0 4 --format raw");
    assert_eq!(code, Some(0));
    assert!(out.contains("7f 45 4c 46"), "{out}");
    let (code, out, _) = run_mem("read", &file, "0x100000 4 --format raw --base 0x100000");
    assert_eq!(code, Some(0));
    assert!(out.ends_with("|.ELF|\n"), "{out}");
    for rest in ["0 4 --base 0", "0 4 --base 0 --format elf"] {
        let (code, out, err) = run_mem("read", &file, rest);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{rest}");
        assert!(err.contains("--base applies to a flat dump only"), "{err}");
    }
    assert_eq!(run_mem("read", &file, "0 1 --format core").0, Some(2));
    assert_eq!(run_mem("read", &file, "0 1 --format").0, Some(2));
    assert_eq!(fs::read(&file).unwrap(), bytes);
}

#[cfg(feature = "mem")]
#[test]
fn mem_elf_refusals() {
    let dir = TempDir::new("mem-elf-bad");
    let file = dir.0.join("dump");

    // Every truncation that keeps the magic is a corrupt core file, never silently a flat dump.
    let bytes = elf_core(&[(0, b"0123456789abcdef", 16)]);
    for len in 4..bytes.len() {
        fs::write(&file, &bytes[..len]).unwrap();
        let (code, out, err) = run_mem("read", &file, "0 1");
        assert_eq!((code, out.as_str()), (Some(1), ""), "{len}");
        assert!(
            err.contains("truncated") && err.contains("--format raw"),
            "{err}"
        );
        assert_eq!(run_mem("read", &file, "0 1 --format raw").0, Some(0));
    }
    // Overlapping segments.
    fs::write(&file, elf_core(&[(0, b"ab", 2), (1, b"cd", 2)])).unwrap();
    let (code, _, err) = run_mem("read", &file, "0 1");
    assert_eq!(code, Some(1));
    assert!(err.contains("overlaps"), "{err}");

    // A file without the magic is a core file only if the caller says so.
    fs::write(&file, b"flat").unwrap();
    assert_eq!(run_mem("read", &file, "0 4").0, Some(0));
    let (code, _, err) = run_mem("read", &file, "0 4 --format elf");
    assert_eq!(code, Some(1));
    assert!(
        err.contains("not an ELF file") && !err.contains("--format raw"),
        "{err}"
    );

    let missing = dir.0.join("missing");
    assert_eq!(run_mem("read", &missing, "0 1 --format elf").0, Some(2));
    assert_eq!(run_mem("read", &dir.0, "0 1 --format elf").0, Some(2));
}

#[cfg(feature = "mem")]
#[test]
fn mem_elf_large() {
    let dir = TempDir::new("mem-elf-large");
    let file = dir.0.join("large.core");
    // More than may be read whole. Only the headers, the first bytes and the length are written.
    let memsz = Limits::default().max_alloc + 4096;
    let mut bytes = elf_core(&[(0x1000, b"", memsz)]);
    // p_filesz of the only segment.
    bytes[96..104].copy_from_slice(&memsz.to_le_bytes());
    bytes.extend_from_slice(b"first bytes");
    let big = fs::File::create(&file).unwrap();
    (&big).write_all(&bytes).unwrap();
    big.set_len(120 + memsz).unwrap();
    drop(big);

    let (code, out, err) = run_mem("read", &file, "0x1000 11");
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(out.ends_with("|first bytes|\n"), "{out}");
    let (code, out, err) = run_mem("read", &file, &format!("{} 4", 0x1000 + memsz - 4));
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(out.contains(" 00 00 00 00 "), "{out}");

    // A file one byte short of what its header says is refused before anything is printed.
    let big = fs::OpenOptions::new().write(true).open(&file).unwrap();
    big.set_len(119 + memsz).unwrap();
    drop(big);
    let (code, out, err) = run_mem("read", &file, "0x1000 11");
    assert_eq!((code, out.as_str()), (Some(1), ""));
    assert!(err.contains("truncated segment data"), "{err}");
}

#[test]
fn features() {
    let refused = |args: &[&OsStr]| {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(output.stdout.len(), 0, "{args:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    let families = [
        ("whp", Some(cfg!(feature = "whp"))),
        ("hyperv-vmrs", None),
        ("xen", None),
        ("qemu", None),
        ("kvm", Some(cfg!(feature = "kvm"))),
        ("mem", Some(cfg!(feature = "mem"))),
        ("chain", Some(cfg!(feature = "chain"))),
    ];
    for (name, included) in families {
        let err = refused(&[OsStr::new(name), OsStr::new("leaf.avhdx")]);
        let expected = match included {
            None => format!(
                "the `{name}` family is not available in this build: there is no reader for it"
            ),
            Some(false) => format!(
                "the `{name}` family is not available in this build (Cargo feature `{name}`)"
            ),
            // `mem` and `chain` have a command: these arguments are a usage error and a file that is not there.
            Some(true) if name == "mem" => "usage: ".into(),
            Some(true) if name == "chain" => "cannot read leaf.avhdx".into(),
            Some(true) => format!("the `{name}` family is built in, but there is no `{name}`"),
        };
        assert!(err.contains(&expected), "{name}: {err}");
    }

    // A `.vmrs` input is named, not parsed, whether or not it exists.
    let dir = TempDir::new("features");
    let saved = dir.0.join("guest.VMRS");
    fs::write(&saved, b"not an mkstate container").unwrap();
    let saved = saved.as_os_str();
    let missing = OsStr::new("missing.vmrs");
    let other = OsStr::new("other.mkstate");
    let mut requests = vec![
        vec![OsStr::new("inspect"), saved],
        vec![OsStr::new("inspect"), missing],
        vec![OsStr::new("validate"), saved],
        vec![OsStr::new("diff"), other, saved],
    ];
    if cfg!(feature = "mem") {
        requests.push(["mem", "read"].map(OsStr::new).to_vec());
        requests
            .last_mut()
            .unwrap()
            .extend([saved, OsStr::new("0"), OsStr::new("1")]);
    }
    for args in requests {
        let err = refused(&args);
        assert!(
            err.contains("the `hyperv-vmrs` family is not available"),
            "{args:?}: {err}"
        );
    }
    let usage = refused(&[]);
    assert_eq!(usage.contains("mem translate"), cfg!(feature = "mem"));
    assert_eq!(
        usage.contains("ASSUMED to be the guest-physical"),
        cfg!(feature = "mem")
    );
}

/// What is not a regular file is named as such before it is opened: opening a FIFO blocks until it has a writer.
#[test]
fn only_a_regular_file_is_opened() {
    let dir = std::env::temp_dir().join(format!("machinekit-not-a-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = run(&["inspect".as_ref(), dir.as_os_str()]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not a regular file"), "{err}");
}

#[cfg(unix)]
#[test]
fn a_fifo_does_not_block() {
    use std::process::{Command, Stdio};

    let path = std::env::temp_dir().join(format!("machinekit-fifo-{}", std::process::id()));
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_machinekit"))
        .arg("inspect")
        .arg(&path)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let began = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if began.elapsed().as_secs() >= 30 {
            child.kill().unwrap();
            child.wait().unwrap();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    std::fs::remove_file(&path).unwrap();
    assert_eq!(status.and_then(|s| s.code()), Some(2));
}
