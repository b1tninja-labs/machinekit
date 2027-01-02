//! Command-line entry point for `machinekit`.
//!
//! Exit status: 0 ok, 1 the file is corrupt or past a limit, or the guest address has no translation or is not in
//! the dump, 2 usage error or unreadable input. `diff` differs: 1 is differences, and a corrupt file is 2.
//! `validate` follows `diff`: 1 is a blocker, and a corrupt file is 2. So does `convert`: 1 is an output written with a
//! loss, and 2 writes nothing. A family this build cannot serve is 2.

#[cfg(feature = "chain")]
mod chain;
mod convert;
mod diff;
mod families;
#[cfg(feature = "mem")]
mod mem;
mod validate;

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

// Linked by their features; no command calls them yet.
#[cfg(feature = "kvm")]
use machinekit_kvm as _;
#[cfg(feature = "whp")]
use machinekit_whp as _;

use machinekit_core::Limits;
use machinekit_core::container::{Container, crc32c, section_name};

const USAGE: &str = "usage: machinekit inspect <file>
       machinekit validate <file> [--target <profile> [--source <profile>]] [--json]
       machinekit diff <a> <b> [--json] [--all]
       machinekit convert <in> --to mkstate <out> [--force] [--json]";

#[cfg(feature = "mem")]
const MEM_USAGE: &str = "
       machinekit mem read <file> <gpa> <len> [--format raw|elf] [--base <gpa>]
       machinekit mem translate <file> <cr3> <gva> [--format raw|elf] [--base <gpa>]
           [--mode 4level|5level|pae|32bit] [--maxphys <32-52>] [--vendor intel|amd]
           [--write] [--user] [--execute] [--no-nxe] [--no-wp] [--no-pse] [--no-gbyte]
mem <file> is a flat dump or an ELF core file. Without --format, a file that starts with the ELF magic is
read as an ELF core file; --format raw reads it as bytes. In a core file, p_paddr of each PT_LOAD header is
ASSUMED to be the guest-physical address. Neither kind of file is loaded whole; a core file may be at most
64 GiB. --base applies to a flat dump only.";
#[cfg(not(feature = "mem"))]
const MEM_USAGE: &str = "";

#[cfg(feature = "chain")]
const CHAIN_USAGE: &str = "
       machinekit chain <leaf.avhdx> [<parent> ...]
chain takes every file of the chain: the leaf, then each parent, nearest first. Only those files are opened,
read-only; a path recorded inside a file is printed and never followed.";
#[cfg(not(feature = "chain"))]
const CHAIN_USAGE: &str = "";

fn usage() -> u8 {
    eprintln!("{USAGE}{MEM_USAGE}{CHAIN_USAGE}");
    2
}

fn refuse(reason: &str) -> u8 {
    eprintln!("machinekit: {reason}");
    2
}

/// The largest file read whole: no larger than one allocation, or all of them together, may be.
fn input_max(limits: &Limits) -> u64 {
    limits
        .max_alloc
        .min(limits.max_input)
        .min(limits.max_total_alloc)
}

/// Reads a regular file no larger than [`input_max`].
fn read_bounded(path: &Path, limits: &Limits) -> io::Result<Vec<u8>> {
    let not_a_file = || io::Error::other("not a regular file");
    // Asked before opening: opening a FIFO blocks until it has a writer.
    if !fs::metadata(path)?.is_file() {
        return Err(not_a_file());
    }
    let file = File::open(path)?;
    // Asked again of what was opened, in case the name now means something else.
    if !file.metadata()?.is_file() {
        return Err(not_a_file());
    }
    let max = input_max(limits);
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

fn run(command: &OsStr, rest: &[OsString]) -> u8 {
    let takes_files = ["inspect", "diff", "validate", "convert"]
        .iter()
        .any(|c| command == *c)
        || (cfg!(feature = "mem") && command == "mem")
        || (cfg!(feature = "chain") && command == "chain");
    if takes_files {
        if let Some(reason) = rest.iter().find_map(|a| families::input_refusal(a)) {
            return refuse(&reason);
        }
    }
    let status = match command.to_str() {
        Some("inspect") => match rest {
            [path] => Some(inspect(Path::new(path))),
            _ => None,
        },
        Some("convert") => convert::run(rest),
        Some("diff") => diff::run(rest),
        Some("validate") => validate::run(rest),
        #[cfg(feature = "mem")]
        Some("mem") => mem::run(rest),
        #[cfg(feature = "chain")]
        Some("chain") => chain::run(rest),
        _ => {
            if let Some(reason) = families::refusal(command) {
                return refuse(&reason);
            }
            None
        }
    };
    status.unwrap_or_else(usage)
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    ExitCode::from(match args.split_first() {
        Some((command, rest)) => run(command, rest),
        None => usage(),
    })
}
