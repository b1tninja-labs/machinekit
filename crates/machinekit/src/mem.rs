//! `machinekit mem`: reads and address translation over guest-physical memory in a flat dump or an ELF core file.
//!
//! The file is opened for reading only and is never loaded whole. A read of a flat dump seeks to what it needs. An
//! ELF core file has its headers read and checked first, through [`ElfCoreSource`], and then each read seeks the
//! same way. `p_paddr` of each `PT_LOAD` header is **assumed** to be the guest-physical address.
//!
//! Without `--format`, a file that starts with the four bytes of the ELF magic is read as an ELF core file and any
//! other as a flat dump. There is no fallback from one to the other: `--format raw` reads such a file as bytes.

use std::cell::RefCell;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use machinekit_core::{Error, Limits};
use machinekit_mem::{
    Access, ElfCoreSource, ElfSourceError, GuestMemory, Hole, Paging, PagingMode, ReadAt,
    TranslateError, Vendor, translate_traced,
};

/// The most bytes one `mem read` prints.
const MAX_DUMP: u64 = 1 << 24;

const ELF_MAGIC: [u8; 4] = *b"\x7fELF";

/// What `--format` names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Raw,
    Elf,
}

/// A file left on disk. As a flat dump, its first byte is at guest-physical `base`.
struct FileMemory {
    file: File,
    base: u64,
    len: u64,
    /// The first read failure. [`GuestMemory`] has no way to carry it, so the bytes are reported as a hole.
    failed: RefCell<Option<io::Error>>,
}

impl FileMemory {
    fn open(path: &Path, base: u64) -> io::Result<Self> {
        // Asked before opening: opening a FIFO blocks until it has a writer.
        if !std::fs::metadata(path)?.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        let file = File::open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        if base.checked_add(meta.len()).is_none() {
            return Err(io::Error::other(
                "--base puts the dump past the address space",
            ));
        }
        Ok(Self {
            file,
            base,
            len: meta.len(),
            failed: RefCell::new(None),
        })
    }

    fn fetch(&self, at: u64, buf: &mut [u8]) -> io::Result<()> {
        let mut file = &self.file;
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(buf)
    }

    fn starts_as_elf(&self) -> io::Result<bool> {
        let mut magic = [0; 4];
        if self.len < magic.len() as u64 {
            return Ok(false);
        }
        self.fetch(0, &mut magic)?;
        Ok(magic == ELF_MAGIC)
    }
}

impl ReadAt for FileMemory {
    fn size(&self) -> u64 {
        self.len
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.fetch(offset, buf)
    }
}

/// The memory a command reads, in either format.
enum Source {
    Flat(FileMemory),
    Elf(ElfCoreSource<FileMemory>),
}

impl Source {
    /// The first failure to read the file.
    fn failure(&self) -> Option<String> {
        match self {
            Self::Flat(flat) => flat.failed.borrow().as_ref().map(ToString::to_string),
            Self::Elf(core) => core.failure().map(ToString::to_string),
        }
    }
}

impl GuestMemory for Source {
    fn read(&self, gpa: u64, buf: &mut [u8]) -> machinekit_core::Result<Vec<Hole>> {
        match self {
            Self::Flat(flat) => flat.read(gpa, buf),
            Self::Elf(core) => core.read(gpa, buf),
        }
    }
}

fn cannot_read(path: &Path, error: &dyn std::fmt::Display) -> u8 {
    eprintln!("machinekit: cannot read {}: {error}", path.display());
    2
}

impl GuestMemory for FileMemory {
    fn read(&self, gpa: u64, buf: &mut [u8]) -> machinekit_core::Result<Vec<Hole>> {
        let end = gpa.checked_add(buf.len() as u64).ok_or(Error::Invalid {
            field: "gpa range",
            offset: gpa,
            reason: "passes the end of the address space",
        })?;
        buf.fill(0);
        let from = gpa.max(self.base);
        let to = end.min(self.base + self.len);
        if from >= to {
            let len = end - gpa;
            return Ok(if len == 0 {
                Vec::new()
            } else {
                vec![Hole { gpa, len }]
            });
        }
        // Both offsets are within `buf.len()`, so they fit `usize`.
        let start = usize::try_from(from - gpa).unwrap_or(0);
        let stop = usize::try_from(to - gpa).unwrap_or(0);
        if let Err(error) = self.fetch(from - self.base, &mut buf[start..stop]) {
            self.failed.borrow_mut().get_or_insert(error);
            buf.fill(0);
            return Ok(vec![Hole {
                gpa,
                len: end - gpa,
            }]);
        }
        let mut holes = Vec::new();
        if from > gpa {
            holes.push(Hole {
                gpa,
                len: from - gpa,
            });
        }
        if end > to {
            holes.push(Hole {
                gpa: to,
                len: end - to,
            });
        }
        Ok(holes)
    }
}

/// Decimal, or hexadecimal with `0x`.
fn number(text: &OsString) -> Option<u64> {
    let text = text.to_str()?;
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) if !hex.starts_with('+') => u64::from_str_radix(hex, 16).ok(),
        Some(_) => None,
        None => text.parse().ok(),
    }
}

/// Opens `path` in the format asked for, or the one its first bytes name. A refusal is said on standard error and
/// returned as the exit status.
fn open(path: &Path, base: Option<u64>, format: Option<Format>) -> Result<Source, u8> {
    let flat = match FileMemory::open(path, base.unwrap_or(0)) {
        Ok(flat) => flat,
        Err(error) => return Err(cannot_read(path, &error)),
    };
    let detected = match format {
        Some(_) => false,
        None => match flat.starts_as_elf() {
            Ok(elf) => elf,
            Err(error) => return Err(cannot_read(path, &error)),
        },
    };
    // Said after a refusal of a file nobody called an ELF core file.
    let hint = if detected {
        " (read as an ELF core file because of its first four bytes; --format raw reads it as a flat dump)"
    } else {
        ""
    };
    if !detected && format != Some(Format::Elf) {
        return Ok(Source::Flat(flat));
    }
    if base.is_some() {
        eprintln!("machinekit: --base applies to a flat dump only{hint}");
        return Err(2);
    }
    match ElfCoreSource::new(flat, &Limits::default()) {
        Ok(core) => Ok(Source::Elf(core)),
        Err(ElfSourceError::Io(error)) => Err(cannot_read(path, &error)),
        Err(ElfSourceError::Format(error)) => {
            eprintln!("machinekit: {}: {error}{hint}", path.display());
            Err(1)
        }
    }
}

/// Runs `mem <args>` and returns the exit status, or `None` if the arguments are not a valid command.
pub fn run(args: &[OsString]) -> Option<u8> {
    let [verb, path, first, second, options @ ..] = args else {
        return None;
    };
    let (first, second) = (number(first)?, number(second)?);
    let translating = match verb.to_str()? {
        "read" => false,
        "translate" => true,
        _ => return None,
    };

    let (mut base, mut format) = (None, None);
    let mut access = Access::default();
    let mut paging = Paging {
        mode: PagingMode::Long4,
        cr3: first,
        max_phys_bits: 52,
        nxe: true,
        wp: true,
        gbyte_pages: true,
        vendor: Vendor::Intel,
    };
    let (mut mode, mut pse) = (String::from("4level"), true);
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match option.to_str()? {
            "--base" => base = Some(number(options.next()?)?),
            "--format" => {
                format = Some(match options.next()?.to_str()? {
                    "raw" => Format::Raw,
                    "elf" => Format::Elf,
                    _ => return None,
                });
            }
            _ if !translating => return None,
            "--mode" => options.next()?.to_str()?.clone_into(&mut mode),
            "--maxphys" => paging.max_phys_bits = u8::try_from(number(options.next()?)?).ok()?,
            "--vendor" => {
                paging.vendor = match options.next()?.to_str()? {
                    "intel" => Vendor::Intel,
                    "amd" => Vendor::Amd,
                    _ => return None,
                }
            }
            "--write" => access.write = true,
            "--user" => access.user = true,
            "--execute" => access.execute = true,
            "--no-nxe" => paging.nxe = false,
            "--no-wp" => paging.wp = false,
            "--no-pse" => pse = false,
            "--no-gbyte" => paging.gbyte_pages = false,
            _ => return None,
        }
    }
    paging.mode = match mode.as_str() {
        "4level" => PagingMode::Long4,
        "5level" => PagingMode::Long5,
        "pae" => PagingMode::Pae,
        "32bit" => PagingMode::Bits32 { pse },
        _ => return None,
    };
    if !translating && second > MAX_DUMP {
        eprintln!("machinekit: length {second} is more than {MAX_DUMP}");
        return Some(2);
    }

    let path = Path::new(path);
    let memory = match open(path, base, format) {
        Ok(memory) => memory,
        Err(status) => return Some(status),
    };

    let mut out = io::stdout().lock();
    let status = if translating {
        translation(&mut out, &memory, &paging, second, access)
    } else {
        dump(&mut out, &memory, first, second)
    };
    let status = status.and_then(|status| out.flush().map(|()| status));
    if let Some(error) = memory.failure() {
        return Some(cannot_read(path, &error));
    }
    Some(status.unwrap_or_else(|error| {
        eprintln!("machinekit: cannot write output: {error}");
        2
    }))
}

/// Sixteen bytes a line, `??` for a byte the dump does not hold.
fn dump(out: &mut impl Write, memory: &Source, gpa: u64, len: u64) -> io::Result<u8> {
    if gpa.checked_add(len).is_none() {
        eprintln!("machinekit: the range passes the end of the address space");
        return Ok(2);
    }
    // Adjacent holes of neighbouring rows are one range.
    let (mut done, mut missing) = (0, Vec::<Hole>::new());
    while done < len {
        let at = gpa + done;
        let mut row = [0; 16];
        let n = usize::try_from((len - done).min(16)).unwrap_or(16);
        let holes = match memory.read(at, &mut row[..n]) {
            Ok(holes) => holes,
            // The caller says why the file could not be read.
            Err(_) if memory.failure().is_some() => return Ok(2),
            Err(error) => {
                eprintln!("machinekit: {error}");
                return Ok(2);
            }
        };
        if memory.failure().is_some() {
            return Ok(2);
        }
        for &hole in &holes {
            match missing.last_mut() {
                Some(last) if last.gpa + last.len == hole.gpa => last.len += hole.len,
                _ => missing.push(hole),
            }
        }
        let held = |i: usize| {
            let byte = at + i as u64;
            !holes.iter().any(|h| byte >= h.gpa && byte - h.gpa < h.len)
        };
        write!(out, "{at:016x} ")?;
        for (i, byte) in row.iter().enumerate() {
            if i >= n {
                write!(out, "   ")?;
            } else if held(i) {
                write!(out, " {byte:02x}")?;
            } else {
                write!(out, " ??")?;
            }
        }
        write!(out, "  |")?;
        for (i, &byte) in row[..n].iter().enumerate() {
            let shown = if held(i) && (byte == b' ' || byte.is_ascii_graphic()) {
                char::from(byte)
            } else {
                '.'
            };
            write!(out, "{shown}")?;
        }
        writeln!(out, "|")?;
        done += n as u64;
    }
    if !missing.is_empty() {
        out.flush()?;
        let mut total = 0;
        for hole in &missing {
            eprintln!("machinekit: hole at {:#x}, {} bytes", hole.gpa, hole.len);
            total += hole.len;
        }
        eprintln!("machinekit: {total} bytes are not in the dump");
        return Ok(1);
    }
    Ok(0)
}

/// Prints each entry the walk reads, then the mapping or why there is none.
fn translation(
    out: &mut impl Write,
    memory: &Source,
    paging: &Paging,
    gva: u64,
    access: Access,
) -> io::Result<u8> {
    let mut steps = Vec::new();
    let result = translate_traced(memory, paging, gva, access, &Limits::default(), &mut steps);
    for step in &steps {
        writeln!(
            out,
            "{:<4}  at {:#x}  entry {:#018x}",
            format!("{:?}", step.level),
            step.entry_gpa,
            step.entry
        )?;
    }
    match result {
        Ok(map) => {
            writeln!(
                out,
                "gpa {:#x}  page {:#x}  writable {}  user {}  executable {}",
                map.gpa, map.page_size, map.writable, map.user, map.executable
            )?;
            Ok(0)
        }
        Err(error) => {
            // The steps go out before the reason.
            out.flush()?;
            eprintln!("machinekit: {error}");
            Ok(match error {
                TranslateError::Input(_) => 2,
                _ => 1,
            })
        }
    }
}
