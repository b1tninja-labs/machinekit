//! `machinekit chain`: whether the files given are the whole differencing chain of the first one.
//!
//! Only the files named on the command line are opened, read-only. A path a file records is text.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use machinekit_chain::vhdx::{ByteSource, ChainFile, Report, VhdxError, check, printable};
use machinekit_core::Limits;

/// The longest chain accepted: `vhdkit`'s default depth.
const MAX_FILES: u32 = 64;

/// A file read at offsets, never whole.
struct FileSource {
    file: File,
    len: u64,
}

impl FileSource {
    fn open(path: &Path) -> io::Result<Self> {
        let not_a_file = || io::Error::other("not a regular file");
        // Asked before opening: opening a FIFO blocks until it has a writer.
        if !fs::metadata(path)?.is_file() {
            return Err(not_a_file());
        }
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(not_a_file());
        }
        Ok(Self {
            file,
            len: metadata.len(),
        })
    }
}

impl ByteSource for FileSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), VhdxError> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.len)
        {
            return Err(VhdxError::Truncated);
        }
        let mut file = &self.file;
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(buf))
            .map_err(|_| VhdxError::Source)
    }
}

fn print(out: &mut impl Write, report: &Report) -> io::Result<()> {
    for (i, entry) in report.files.iter().enumerate() {
        let name = printable(&entry.name);
        match &entry.facts {
            Ok(facts) => writeln!(
                out,
                "{i:>3}  {name}  {}, {} bytes, DataWriteGuid {{{}}}",
                if facts.parent.is_some() {
                    "differencing"
                } else {
                    "no parent"
                },
                facts.virtual_size,
                facts.data_write_guid
            )?,
            Err(error) => writeln!(out, "{i:>3}  {name}  not read: {error}")?,
        }
    }
    for (i, _) in report.linked.iter().enumerate().filter(|(_, ok)| **ok) {
        writeln!(out, "link {i} -> {}: parent GUID matches", i + 1)?;
    }
    for note in &report.notes {
        writeln!(out, "note: {}", report.remark(note))?;
    }
    for problem in &report.problems {
        writeln!(out, "{}", report.describe(problem))?;
    }
    if report.is_intact() {
        writeln!(out, "chain intact: {} files", report.files.len())?;
    } else {
        writeln!(out, "chain broken: {} problems", report.problems.len())?;
    }
    out.flush()
}

/// Runs `chain <leaf> [<parent> ...]`; `None` is a usage error.
pub(crate) fn run(args: &[OsString]) -> Option<u8> {
    if args.is_empty() || args.iter().any(|a| a.to_string_lossy().starts_with("--")) {
        return None;
    }
    let limits = Limits {
        max_depth: MAX_FILES,
        ..Limits::default()
    };
    // Counted before any file is opened.
    if args.len() > MAX_FILES as usize {
        return Some(crate::refuse(&format!("more than {MAX_FILES} files")));
    }
    let mut files = Vec::new();
    for arg in args {
        let path = Path::new(arg);
        match FileSource::open(path) {
            Ok(source) => files.push(ChainFile {
                name: path.display().to_string(),
                source,
            }),
            Err(error) => {
                return Some(crate::refuse(&format!(
                    "cannot read {}: {error}",
                    path.display()
                )));
            }
        }
    }
    let report = match check(&files, &limits) {
        Ok(report) => report,
        Err(error) => return Some(crate::refuse(&error.to_string())),
    };
    Some(match print(&mut io::stdout().lock(), &report) {
        Ok(()) => u8::from(!report.is_intact()),
        Err(error) => crate::refuse(&format!("cannot write output: {error}")),
    })
}
