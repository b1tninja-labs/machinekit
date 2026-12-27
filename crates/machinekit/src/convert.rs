//! `machinekit convert <in> --to mkstate <out>`: an `mkstate` file through the neutral model to a new `mkstate`
//! file, with the account of what was not carried.
//!
//! Exit status: 0 written with nothing lost, 1 written and the report has at least one loss, 2 for a usage error, an
//! input that cannot be read or decoded, a refused destination or a failed write. With status 2 no output is written.
//!
//! `mkstate` is the one target, because it is the one `machinekit-convert` writes as a file (its WHP target is
//! register values) and the one input, because no other source of that library has a file form.

use std::ffi::OsString;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use machinekit_convert::{At, Machine, Output, Report, Source, Target, convert};
use machinekit_core::Limits;

use crate::diff::json_string;
use crate::read_bounded;

#[derive(Debug)]
struct Args<'a> {
    input: &'a Path,
    output: &'a Path,
    to: &'a str,
    json: bool,
    force: bool,
}

fn parse_args(args: &[OsString]) -> Option<Args<'_>> {
    let (mut json, mut force, mut to, mut files) = (false, false, None, Vec::new());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--json") => json = true,
            Some("--force") => force = true,
            Some("--to") => {
                if to.replace(args.next()?.to_str()?).is_some() {
                    return None;
                }
            }
            Some(flag) if flag.starts_with("--") => return None,
            _ => files.push(Path::new(arg)),
        }
    }
    let [input, output] = files[..] else {
        return None;
    };
    Some(Args {
        input,
        output,
        to: to?,
        json,
        force,
    })
}

/// Why nothing is written for a `--to` word other than `mkstate`, or `None` if the word names no target.
fn target_refusal(to: &str) -> Option<String> {
    let target = match to {
        "whp" => {
            return Some(
                "no `whp` file is written: that target is register values, which only the library returns"
                    .into(),
            );
        }
        "kvm" => Target::Kvm,
        "xen" => Target::Xen,
        "qemu" => Target::Qemu,
        "hyperv-vmrs" => Target::HypervVmrs,
        _ => return None,
    };
    let reason = target.unsupported()?;
    Some(format!("conversion to `{to}` is unsupported: {reason}"))
}

/// What two names of one file share. Unix: device and inode.
#[cfg(unix)]
#[allow(clippy::unnecessary_wraps)] // `None` is for other systems.
fn identity(metadata: &Metadata) -> Option<(u64, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((metadata.dev(), metadata.ino(), 0))
}

/// Stable `std` gives no file id on Windows. Two names with the same size, creation time and write time are taken to
/// be one file: that is true of hard links and other spellings, and a false match only refuses.
#[cfg(windows)]
#[allow(clippy::unnecessary_wraps)] // `None` is for other systems.
fn identity(metadata: &Metadata) -> Option<(u64, u64, u64)> {
    use std::os::windows::fs::MetadataExt;
    Some((
        metadata.creation_time(),
        metadata.last_write_time(),
        metadata.file_size(),
    ))
}

#[cfg(not(any(unix, windows)))]
fn identity(_: &Metadata) -> Option<(u64, u64, u64)> {
    None
}

/// Whether `output`, which exists, is the file `input`. A link is followed.
fn same_file(input: &Path, output: &Path) -> io::Result<bool> {
    // A dangling link names no file, so not the input.
    let Ok(target) = fs::metadata(output) else {
        return Ok(false);
    };
    if fs::canonicalize(input)? == fs::canonicalize(output)? {
        return Ok(true);
    }
    let id = identity(&fs::metadata(input)?);
    Ok(id.is_some() && id == identity(&target))
}

/// Refuses a destination that is the input, is not a file, or exists without `force`.
fn check_destination(input: &Path, output: &Path, force: bool) -> Result<(), String> {
    let found = match fs::symlink_metadata(output) {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
    };
    if same_file(input, output).map_err(|e| e.to_string())? {
        return Err("is the input file: it is never written over".into());
    }
    if !found.is_file() && !found.is_symlink() {
        return Err("exists and is not a file".into());
    }
    if !force {
        return Err("already exists (--force replaces it)".into());
    }
    Ok(())
}

/// The output, written beside its destination under another name. Removed on drop unless renamed away.
struct Staged(PathBuf);

impl Staged {
    fn new(destination: &Path, bytes: &[u8]) -> io::Result<Self> {
        let directory = match destination.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let mut attempt = 0_u32;
        loop {
            let name = format!(".machinekit-{}-{attempt}.tmp", std::process::id());
            let path = directory.join(name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let staged = Self(path);
                    write_all(&mut file, bytes)?;
                    return Ok(staged);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && attempt < 16 => {
                    attempt += 1;
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Gives the file its name. A rename replaces the directory entry, so a link there is replaced and what it
    /// pointed to is left alone. Without `force` nothing that appeared since the check is replaced.
    fn publish(self, destination: &Path, bytes: &[u8], force: bool) -> io::Result<()> {
        if force {
            return fs::rename(&self.0, destination);
        }
        match fs::hard_link(&self.0, destination) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(error),
            // A file system without hard links.
            Err(_) => {
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(destination)?;
                write_all(&mut file, bytes).inspect_err(|_| {
                    let _ = fs::remove_file(destination);
                })
            }
        }
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn write_all(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()
}

fn print_text(out: &mut impl Write, report: &Report, length: usize) -> io::Result<()> {
    for assumption in &report.assumptions {
        writeln!(out, "assumption: {assumption}")?;
    }
    for entry in &report.entries {
        let word = if entry.kind.is_loss() { "lost" } else { "note" };
        write!(out, "{word}: {:?}: ", entry.stage)?;
        if let At::Vp(vp) = entry.at {
            write!(out, "vp{vp}: ")?;
        }
        write!(out, "{:?}: {:?}", entry.item, entry.kind)?;
        if !entry.bytes.is_empty() {
            write!(out, " ({} bytes)", entry.bytes.len())?;
        }
        writeln!(out)?;
    }
    let lost = report.lost().count();
    writeln!(
        out,
        "mkstate, {length} bytes: {lost} loss(es), {} note(s)",
        report.entries.len() - lost
    )
}

fn print_json(
    out: &mut impl Write,
    args: &Args<'_>,
    report: &Report,
    length: usize,
) -> io::Result<()> {
    let path = |p: &Path| json_string(&p.to_string_lossy());
    write!(
        out,
        "{{\"input\":{},\"output\":{},\"to\":\"mkstate\",\"length\":{length},\"entries\":[",
        path(args.input),
        path(args.output)
    )?;
    for (i, entry) in report.entries.iter().enumerate() {
        let comma = if i == 0 { "" } else { "," };
        let vp = match entry.at {
            At::Vp(vp) => vp.to_string(),
            At::Machine => "null".into(),
        };
        write!(
            out,
            "{comma}{{\"stage\":\"{:?}\",\"vp\":{vp},\"item\":{},\"kind\":\"{:?}\",\"lost\":{},\"bytes\":\"",
            entry.stage,
            json_string(&format!("{:?}", entry.item)),
            entry.kind,
            entry.kind.is_loss()
        )?;
        for byte in &entry.bytes {
            write!(out, "{byte:02x}")?;
        }
        write!(out, "\"}}")?;
    }
    let assumptions: Vec<String> = report.assumptions.iter().map(|a| json_string(a)).collect();
    writeln!(
        out,
        "],\"assumptions\":[{}],\"losses\":{}}}",
        assumptions.join(","),
        report.lost().count()
    )
}

/// The status of a conversion that was written.
fn status(report: &Report) -> u8 {
    u8::from(report.lost().next().is_some())
}

/// Converts and writes. The report is printed while the output still has its temporary name, so that a failure to
/// print leaves nothing behind.
fn write(args: &Args<'_>, limits: &Limits) -> Result<u8, (PathBuf, String)> {
    let on_input = |e: &dyn std::fmt::Display| (args.input.to_path_buf(), e.to_string());
    let on_output = |e: &dyn std::fmt::Display| (args.output.to_path_buf(), e.to_string());

    let bytes = read_bounded(args.input, limits).map_err(|e| on_input(&e))?;
    let machine = Machine::from_mkstate(&bytes, limits).map_err(|e| on_input(&e))?;
    drop(bytes);
    let conversion = convert(&Source::Machine(Box::new(machine)), Target::Mkstate, limits)
        .map_err(|e| on_input(&e))?;
    // The library has other outputs when its family features are on.
    #[allow(irrefutable_let_patterns)]
    let Output::Mkstate(encoded) = &conversion.output else {
        return Err(on_output(&"the conversion returned no mkstate bytes"));
    };

    check_destination(args.input, args.output, args.force).map_err(|e| on_output(&e))?;
    let staged = Staged::new(args.output, encoded).map_err(|e| on_output(&e))?;

    let mut out = io::BufWriter::new(io::stdout().lock());
    let printed = if args.json {
        print_json(&mut out, args, &conversion.report, encoded.len())
    } else {
        print_text(&mut out, &conversion.report, encoded.len())
    };
    printed
        .and_then(|()| out.flush())
        .map_err(|e| on_output(&format!("cannot print the report: {e}")))?;

    staged
        .publish(args.output, encoded, args.force)
        .map_err(|e| on_output(&e))?;
    Ok(status(&conversion.report))
}

/// Runs the command on the arguments after `convert`; `None` for a usage error.
pub fn run(args: &[OsString]) -> Option<u8> {
    let args = parse_args(args)?;
    if args.to != "mkstate" {
        let reason = target_refusal(args.to)?;
        eprintln!("machinekit: {reason}");
        return Some(2);
    }
    Some(match write(&args, &Limits::default()) {
        Ok(status) => status,
        Err((path, reason)) => {
            eprintln!("machinekit: {}: {reason}", path.display());
            2
        }
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use machinekit_convert::{At, Item, Loss, LossKind, Report, Stage};

    use super::{Args, print_json, print_text, status};

    fn entry(at: At, item: Item, kind: LossKind, bytes: &[u8]) -> Loss {
        Loss {
            stage: Stage::Target,
            at,
            item,
            kind,
            bytes: bytes.to_vec(),
        }
    }

    // No `mkstate` input loses anything today, so the lossy path is tested on a made-up report.
    #[test]
    fn a_loss_is_printed_and_changes_the_status() {
        let mut report = Report::default();
        assert_eq!(status(&report), 0);
        report
            .entries
            .push(entry(At::Machine, Item::Rtc, LossKind::NotSupplied, &[]));
        report.assumptions.push("a \"quoted\" one");
        assert_eq!(status(&report), 0);
        report.entries.push(entry(
            At::Vp(3),
            Item::Msr(16),
            LossKind::NotState,
            &[0x0a, 0xff],
        ));
        assert_eq!(status(&report), 1);

        let mut text = Vec::new();
        print_text(&mut text, &report, 7).unwrap();
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "assumption: a \"quoted\" one\n\
             note: Target: Rtc: NotSupplied\n\
             lost: Target: vp3: Msr(16): NotState (2 bytes)\n\
             mkstate, 7 bytes: 1 loss(es), 1 note(s)\n"
        );

        let args = Args {
            input: Path::new("a"),
            output: Path::new("b"),
            to: "mkstate",
            json: true,
            force: false,
        };
        let mut json = Vec::new();
        print_json(&mut json, &args, &report, 7).unwrap();
        assert_eq!(
            String::from_utf8(json).unwrap(),
            "{\"input\":\"a\",\"output\":\"b\",\"to\":\"mkstate\",\"length\":7,\"entries\":[\
             {\"stage\":\"Target\",\"vp\":null,\"item\":\"Rtc\",\"kind\":\"NotSupplied\",\"lost\":false,\"bytes\":\"\"},\
             {\"stage\":\"Target\",\"vp\":3,\"item\":\"Msr(16)\",\"kind\":\"NotState\",\"lost\":true,\"bytes\":\"0aff\"}\
             ],\"assumptions\":[\"a \\\"quoted\\\" one\"],\"losses\":1}\n"
        );
    }
}
