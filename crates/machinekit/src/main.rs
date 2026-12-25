//! Command-line entry point for `machinekit`.
//!
//! Exit status: 0 ok, 1 the file is corrupt or past a limit, or the guest address has no translation or is not in
//! the dump, 2 usage error or unreadable input. `diff` differs: 1 is differences, and a corrupt file is 2.
//! `validate` follows `diff`: 1 is a blocker, and a corrupt file is 2.

mod diff;
mod mem;
mod validate;

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use machinekit_core::Limits;
use machinekit_core::container::{Container, crc32c, section_name};

const USAGE: &str = "usage: machinekit inspect <file>
       machinekit validate <file> [--target <profile> [--source <profile>]] [--json]
       machinekit diff <a> <b> [--json] [--all]
       machinekit mem read <file> <gpa> <len> [--base <gpa>]
       machinekit mem translate <file> <cr3> <gva> [--base <gpa>] [--mode 4level|5level|pae|32bit]
           [--maxphys <32-52>] [--vendor intel|amd] [--write] [--user] [--execute]
           [--no-nxe] [--no-wp] [--no-pse] [--no-gbyte]";

/// Reads a regular file no larger than one allocation, or all of them together, may be.
fn read_bounded(path: &Path, limits: &Limits) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let max = limits
        .max_alloc
        .min(limits.max_input)
        .min(limits.max_total_alloc);
    let mut bytes = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::other(format!("larger than {max} bytes")));
    }
    Ok(bytes)
}

fn print_table(out: &mut impl Write, container: &Container<'_>) -> io::Result<()> {
    writeln!(
        out,
        "mkstate 1.{}, {} sections",
        container.minor,
        container.sections.len()
    )?;
    writeln!(
        out,
        "{:>10}  {:<8}  {:>12}  {:>12}  {:<8}  name",
        "id", "flags", "offset", "length", "crc32c"
    )?;
    for s in &container.sections {
        writeln!(
            out,
            "{:>10}  {:<8}  {:>12}  {:>12}  {:08x}  {}",
            s.id,
            if s.required { "required" } else { "optional" },
            s.offset,
            s.body.len(),
            crc32c(s.body),
            section_name(s.id).unwrap_or("unknown")
        )?;
    }
    out.flush()
}

fn inspect(path: &Path) -> u8 {
    let limits = Limits::default();
    let bytes = match read_bounded(path, &limits) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("machinekit: cannot read {}: {error}", path.display());
            return 2;
        }
    };
    let container = match Container::parse(&bytes, &limits) {
        Ok(container) => container,
        Err(error) => {
            eprintln!("machinekit: {}: {error}", path.display());
            return 1;
        }
    };
    match print_table(&mut io::stdout().lock(), &container) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("machinekit: cannot write output: {error}");
            2
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    ExitCode::from(match args.as_slice() {
        [command, path] if command == "inspect" => inspect(Path::new(path)),
        [command, rest @ ..] if command == "diff" => diff::run(rest).unwrap_or_else(|| {
            eprintln!("{USAGE}");
            2
        }),
        [command, rest @ ..] if command == "validate" => validate::run(rest).unwrap_or_else(|| {
            eprintln!("{USAGE}");
            2
        }),
        [command, rest @ ..] if command == "mem" => mem::run(rest).unwrap_or_else(|| {
            eprintln!("{USAGE}");
            2
        }),
        _ => {
            eprintln!("{USAGE}");
            2
        }
    })
}
