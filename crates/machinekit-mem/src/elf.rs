//! An ELF core file as guest-physical memory.
//!
//! The layout is the System V gABI's (`gabi` §4.eheader, §4.sheader, §5.pheader); the program-header count past
//! `0xFFFF` is the AMD64 psABI's (`x86-64-psabi` §4.1.2), applied here to every machine and class.
//!
//! The gABI leaves the contents of a core file unspecified. **Assumed**, not taken from any producer's source:
//! `p_paddr` of a `PT_LOAD` header is the guest-physical address of the segment. A core file of a process has no
//! physical addresses, and nothing in the file says which kind it is, so the caller must know that the file is a
//! dump of physical memory. `p_vaddr`, `p_flags`, `p_align`, `e_machine` and every note are not read.
//! No value of `p_paddr` is taken to mean "no physical address": a segment with all bits set is read like any
//! other (in class 64 it then passes the end of the address space and is refused).
//!
//! Segments may overlap in physical addresses where they agree: at every shared address both hold the same file
//! byte, or neither holds one. This is this project's rule, decided from the file's own bytes, and relies on
//! nothing about a producer. Any other overlap is refused, so no byte is ever picked over another.
//!
//! [`ElfCoreMemory`] takes the whole file as bytes. [`ElfCoreSource`] takes it as a [`ReadAt`] source and reads
//! only what it needs. Both check the file with the same code.

use std::cell::OnceCell;
use std::fmt;
use std::io;

use machinekit_core::{Budget, Cursor, Error, Limits, Result};

use crate::memory::end_of;
use crate::sparse::read_ranges;
use crate::{GuestMemory, Hole, SparseMemory};

const ET_CORE: u16 = 4;
const PT_LOAD: u32 = 1;
const PN_XNUM: u16 = 0xFFFF;

/// The guest-physical memory of an ELF core file, borrowed from the caller's bytes.
///
/// Where `p_memsz` is larger than `p_filesz`, the bytes past `p_filesz` are reported as holes. The gABI defines
/// them as zero for a loaded program; this reader does not extend that to a dump, so that it never returns a byte
/// the file does not hold.
#[derive(Debug, Clone)]
pub struct ElfCoreMemory<'a>(SparseMemory<'a>);

impl<'a> ElfCoreMemory<'a> {
    /// Reads the headers of a whole ELF core file, of either class and either byte order.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`] if a header, the program-header table or a segment's file bytes pass the end of the
    /// input; [`Error::Limit`] past `max_input`, past `max_count` program headers or past the allocation limits;
    /// [`Error::Invalid`] for anything that is not a version 1 ELF core file, for an impossible header field,
    /// for a segment with more file bytes than memory bytes or one that passes the end of the address space,
    /// for two segments that overlap and do not agree, and for overlaps that would take more comparing than the
    /// file is long.
    pub fn new(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        let ranges = scan(&bytes, limits)?;
        Ok(Self(SparseMemory::from_checked(ranges)))
    }
}

impl GuestMemory for ElfCoreMemory<'_> {
    fn read(&self, gpa: u64, buf: &mut [u8]) -> Result<Vec<Hole>> {
        self.0.read(gpa, buf)
    }
}

/// A file that can be read at any offset. The library opens no file: the caller supplies this.
///
/// The contents and the size must not change while an [`ElfCoreSource`] uses them. It checks the headers and
/// the overlaps once, when it is made, and reads segment bytes later.
pub trait ReadAt {
    /// The length of the file in bytes.
    fn size(&self) -> u64;

    /// Fills the whole of `buf` from `offset`.
    ///
    /// # Errors
    ///
    /// Any failure to read, including an end of the file before `buf` is full.
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
}

impl<T: ReadAt + ?Sized> ReadAt for &T {
    fn size(&self) -> u64 {
        (**self).size()
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        (**self).read_exact_at(offset, buf)
    }
}

impl ReadAt for [u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let from = usize::try_from(offset).ok();
        let held = from
            .and_then(|from| self.get(from..from.checked_add(buf.len())?))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        buf.copy_from_slice(held);
        Ok(())
    }
}

/// Why an [`ElfCoreSource`] could not be made.
#[derive(Debug)]
pub enum ElfSourceError {
    /// The file is refused, for the reasons [`ElfCoreMemory::new`] gives.
    Format(Error),
    /// The source could not be read.
    Io(io::Error),
}

impl From<Error> for ElfSourceError {
    fn from(error: Error) -> Self {
        Self::Format(error)
    }
}

impl fmt::Display for ElfSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(error) => error.fmt(f),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ElfSourceError {}

/// The guest-physical memory of an ELF core file that is read as it is needed.
///
/// What is accepted, what is refused and what a read returns are as for [`ElfCoreMemory`]. `max_input` bounds the
/// size of the source. No allocation grows with the size of the file: the lists of segments and ranges are bounded
/// by `max_count` and charged to the allocation limits, and the headers and the program-header table are read one
/// entry at a time into fixed buffers.
///
/// Making one reads the ELF header, section header 0 if the count is there, and every program header. Segments
/// that overlap in physical addresses but use different places in the file are also read and compared, a fixed
/// buffer at a time, up to the same bound as for [`ElfCoreMemory`] (the length of the file plus the number of
/// program headers, counted in compared bytes, of which each takes one byte from either side).
#[derive(Debug)]
pub struct ElfCoreSource<S> {
    source: S,
    /// As the ranges of [`SparseMemory`], with places in the file for bytes.
    ranges: Vec<(u64, Extent)>,
    failed: OnceCell<io::Error>,
}

impl<S: ReadAt> ElfCoreSource<S> {
    /// Reads and checks the headers of an ELF core file.
    ///
    /// # Errors
    ///
    /// [`ElfSourceError::Format`] as [`ElfCoreMemory::new`]; [`ElfSourceError::Io`] if the source fails.
    pub fn new(source: S, limits: &Limits) -> std::result::Result<Self, ElfSourceError> {
        let ranges = scan(&Lazy(&source), limits)?;
        Ok(Self {
            source,
            ranges,
            failed: OnceCell::new(),
        })
    }

    /// The first failure of the source in a [`GuestMemory::read`], which can only say that there was one.
    pub fn failure(&self) -> Option<&io::Error> {
        self.failed.get()
    }
}

impl<S: ReadAt> GuestMemory for ElfCoreSource<S> {
    /// # Errors
    ///
    /// Also [`Error::Invalid`] with the field `source` and the file offset if the source fails; `buf` is then all
    /// zero, and [`ElfCoreSource::failure`] has the cause.
    fn read(&self, gpa: u64, buf: &mut [u8]) -> Result<Vec<Hole>> {
        end_of(gpa, buf.len())?;
        let holes = read_ranges(
            &self.ranges,
            gpa,
            buf,
            |extent| extent.len,
            |extent, from, out| {
                let at = extent.offset + from;
                self.source.read_exact_at(at, out).map_err(|error| {
                    let _ = self.failed.set(error);
                    invalid("source", at, "could not be read")
                })
            },
        );
        if holes.is_err() {
            buf.fill(0);
        }
        holes
    }
}

/// The file bytes of a segment or a part of one.
trait Image: Copy {
    fn length(self) -> u64;
    /// The bytes from `from` to `to` of these, both within them.
    fn part(self, from: u64, to: u64) -> Self;
    /// Whether these are the very same bytes of the file, which need no comparing.
    fn same(self, other: Self) -> bool;
}

impl Image for &[u8] {
    fn length(self) -> u64 {
        self.len() as u64
    }

    fn part(self, from: u64, to: u64) -> Self {
        let index = |v| usize::try_from(v).map_or(self.len(), |v: usize| v.min(self.len()));
        &self[index(from)..index(to)]
    }

    fn same(self, other: Self) -> bool {
        std::ptr::eq(self, other)
    }
}

/// A place in the file that has been checked to be within it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Extent {
    offset: u64,
    len: u64,
}

impl Image for Extent {
    fn length(self) -> u64 {
        self.len
    }

    fn part(self, from: u64, to: u64) -> Self {
        Self {
            offset: self.offset + from,
            len: to - from,
        }
    }

    fn same(self, other: Self) -> bool {
        self == other
    }
}

/// What the checks need of the file, so that there is one copy of them.
trait Input {
    type Image: Image;
    type Error: From<Error>;

    fn size(&self) -> u64;
    /// Fills `buf` from `offset`. The caller has checked that the range is within the file.
    fn fetch(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), Self::Error>;
    /// The `len` bytes at `offset`. The caller has checked that the range is within the file.
    fn image(&self, offset: u64, len: u64) -> Self::Image;
    /// Whether two images of one length hold the same bytes.
    fn equal(&self, a: Self::Image, b: Self::Image) -> std::result::Result<bool, Self::Error>;
}

impl<'a> Input for &'a [u8] {
    type Image = &'a [u8];
    type Error = Error;

    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn fetch(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let whole: &[u8] = self;
        buf.copy_from_slice(whole.part(offset, offset + buf.len() as u64));
        Ok(())
    }

    fn image(&self, offset: u64, len: u64) -> &'a [u8] {
        let whole: &'a [u8] = self;
        whole.part(offset, offset + len)
    }

    fn equal(&self, a: &'a [u8], b: &'a [u8]) -> Result<bool> {
        Ok(a == b)
    }
}

/// A [`ReadAt`] source as the checks see it.
struct Lazy<'s, S>(&'s S);

/// The bytes compared at a time.
const CHUNK: usize = 8 * 1024;

impl<S: ReadAt> Input for Lazy<'_, S> {
    type Image = Extent;
    type Error = ElfSourceError;

    fn size(&self) -> u64 {
        self.0.size()
    }

    fn fetch(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), ElfSourceError> {
        self.0
            .read_exact_at(offset, buf)
            .map_err(ElfSourceError::Io)
    }

    fn image(&self, offset: u64, len: u64) -> Extent {
        Extent { offset, len }
    }

    fn equal(&self, a: Extent, b: Extent) -> std::result::Result<bool, ElfSourceError> {
        let (mut mine, mut theirs) = ([0; CHUNK], [0; CHUNK]);
        let mut done = 0;
        while done < a.len {
            let n = usize::try_from(a.len - done).map_or(CHUNK, |left| left.min(CHUNK));
            self.fetch(a.offset + done, &mut mine[..n])?;
            self.fetch(b.offset + done, &mut theirs[..n])?;
            if mine[..n] != theirs[..n] {
                return Ok(false);
            }
            done += n as u64;
        }
        Ok(true)
    }
}

/// Checks an ELF core file and returns its disjoint file-backed ranges as `(gpa, file bytes)`, sorted.
fn scan<I: Input>(
    input: &I,
    limits: &Limits,
) -> std::result::Result<Vec<(u64, I::Image)>, I::Error> {
    let size = input.size();
    if size > limits.max_input {
        return Err(Error::Limit {
            limit: "max_input",
            value: size,
            max: limits.max_input,
        }
        .into());
    }
    let header = Header::read(input)?;
    let count = header.count;
    if count > limits.max_count {
        return Err(Error::Limit {
            limit: "max_count",
            value: count,
            max: limits.max_count,
        }
        .into());
    }

    // The whole table must be in the input before anything is allocated for it.
    let stride = u64::from(header.phentsize);
    let table = count.checked_mul(stride).ok_or(invalid(
        "program header table",
        header.phoff,
        "size overflows",
    ))?;
    check_range(size, "program header table", header.phoff, table)?;

    let mut budget = Budget::new(limits);
    // `(gpa, exclusive end of the memory image, file bytes, offset of the program header)`.
    let mut segments = budget.vec::<(u64, u64, I::Image, u64)>(count)?;
    for index in 0..count {
        // Inside the table, so neither operation can overflow.
        let at = header.phoff + index * stride;
        let Some(load) = header.load(input, at)? else {
            continue;
        };
        if load.filesz > load.memsz {
            return Err(invalid("p_filesz", at, "is larger than p_memsz").into());
        }
        let end = load.paddr.checked_add(load.memsz).ok_or(invalid(
            "p_paddr",
            at,
            "segment passes the end of the address space",
        ))?;
        check_range(size, "segment data", load.offset, load.filesz)?;
        if load.memsz != 0 {
            let data = input.image(load.offset, load.filesz);
            segments.push((load.paddr, end, data, at));
        }
    }

    segments.sort_unstable_by_key(|s| s.0);
    merge(input, &segments, &mut budget, size.saturating_add(count))
}

/// The disjoint file-backed ranges of `segments`, which are sorted by start, as `(gpa, exclusive end, file
/// bytes, offset of the program header)`. `allowance` bounds the work of comparing overlaps.
fn merge<I: Input>(
    input: &I,
    segments: &[(u64, u64, I::Image, u64)],
    budget: &mut Budget,
    allowance: u64,
) -> std::result::Result<Vec<(u64, I::Image)>, I::Error> {
    let mut ranges = budget.vec::<(u64, I::Image)>(segments.len() as u64)?;
    // The furthest memory end and file-byte end so far. No segment still to come starts below one already seen,
    // so from its start on, the earlier segments hold exactly the addresses below `held`.
    let (mut covered, mut held) = (0_u64, 0_u64);
    let mut spent = 0_u64;
    for &(start, end, data, at) in segments {
        // Within `end`, which has been checked.
        let data_end = start + data.length();
        let shared = end.min(covered);
        if shared > start {
            let stop = data_end.min(shared);
            if stop != held.clamp(start, shared) {
                return Err(invalid(
                    "p_paddr",
                    at,
                    "segment overlaps another segment that holds other addresses",
                )
                .into());
            }
            let first = ranges.partition_point(|&(s, b)| s + b.length() <= start);
            for &(s, b) in &ranges[first..] {
                if s >= stop {
                    break;
                }
                let (from, to) = (s.max(start), stop.min(s + b.length()));
                let mine = data.part(from - start, to - start);
                let theirs = b.part(from - s, to - s);
                // The very same bytes of the file need no comparing.
                let same = mine.same(theirs);
                spent = spent.saturating_add(if same { 1 } else { to - from });
                if spent > allowance {
                    return Err(invalid(
                        "p_paddr",
                        at,
                        "overlapping segments take too long to compare",
                    )
                    .into());
                }
                if !same && !input.equal(mine, theirs)? {
                    return Err(invalid(
                        "p_paddr",
                        at,
                        "segment overlaps another segment with different bytes",
                    )
                    .into());
                }
            }
        }
        let new = held.max(start);
        if data_end > new {
            ranges.push((new, data.part(new - start, data_end - start)));
        }
        covered = covered.max(end);
        held = held.max(data_end);
    }
    Ok(ranges)
}

const fn invalid(field: &'static str, offset: u64, reason: &'static str) -> Error {
    Error::Invalid {
        field,
        offset,
        reason,
    }
}

/// Refuses `len` bytes at `offset` that are not all within a file of `size` bytes.
fn check_range(size: u64, field: &'static str, offset: u64, len: u64) -> Result<()> {
    if offset.checked_add(len).is_some_and(|end| end <= size) {
        return Ok(());
    }
    Err(Error::Truncated {
        field,
        offset,
        need: len,
        have: size.saturating_sub(offset),
    })
}

/// The class and byte order of the file.
#[derive(Clone, Copy)]
struct Encoding {
    wide: bool,
    big: bool,
}

impl Encoding {
    fn u16(self, c: &mut Cursor<'_>, field: &'static str) -> Result<u16> {
        let raw = c.array(field)?;
        Ok(if self.big {
            u16::from_be_bytes(raw)
        } else {
            u16::from_le_bytes(raw)
        })
    }

    fn u32(self, c: &mut Cursor<'_>, field: &'static str) -> Result<u32> {
        let raw = c.array(field)?;
        Ok(if self.big {
            u32::from_be_bytes(raw)
        } else {
            u32::from_le_bytes(raw)
        })
    }

    /// An address, offset or size: 64 bits in class 64, 32 bits in class 32.
    fn word(self, c: &mut Cursor<'_>, field: &'static str) -> Result<u64> {
        if !self.wide {
            return self.u32(c, field).map(u64::from);
        }
        let raw = c.array(field)?;
        Ok(if self.big {
            u64::from_be_bytes(raw)
        } else {
            u64::from_le_bytes(raw)
        })
    }
}

/// What of the ELF header the reader uses.
struct Header {
    encoding: Encoding,
    phoff: u64,
    phentsize: u16,
    count: u64,
}

/// The fields of one `PT_LOAD` program header.
struct Load {
    offset: u64,
    paddr: u64,
    filesz: u64,
    memsz: u64,
}

impl Header {
    fn read<I: Input>(input: &I) -> std::result::Result<Self, I::Error> {
        // The longest ELF header, or the whole of a shorter file.
        let mut head = [0; 64];
        let len = usize::try_from(input.size()).map_or(head.len(), |size| size.min(head.len()));
        input.fetch(0, &mut head[..len])?;
        let mut c = Cursor::new(&head[..len], 0);
        if c.array::<4>("e_ident magic")? != *b"\x7fELF" {
            return Err(invalid("e_ident magic", 0, "not an ELF file").into());
        }
        let wide = match c.u8("EI_CLASS")? {
            1 => false,
            2 => true,
            _ => return Err(invalid("EI_CLASS", 4, "neither 32-bit nor 64-bit").into()),
        };
        let big = match c.u8("EI_DATA")? {
            1 => false,
            2 => true,
            _ => return Err(invalid("EI_DATA", 5, "unknown byte order").into()),
        };
        if c.u8("EI_VERSION")? != 1 {
            return Err(invalid("EI_VERSION", 6, "unknown version").into());
        }
        c.take("e_ident padding", 9)?;
        let e = Encoding { wide, big };
        if e.u16(&mut c, "e_type")? != ET_CORE {
            return Err(invalid("e_type", 16, "not a core file").into());
        }
        e.u16(&mut c, "e_machine")?;
        if e.u32(&mut c, "e_version")? != 1 {
            return Err(invalid("e_version", 20, "unknown version").into());
        }
        e.word(&mut c, "e_entry")?;
        let phoff = e.word(&mut c, "e_phoff")?;
        let shoff = e.word(&mut c, "e_shoff")?;
        e.u32(&mut c, "e_flags")?;
        e.u16(&mut c, "e_ehsize")?;
        let phentsize = e.u16(&mut c, "e_phentsize")?;
        let phnum = e.u16(&mut c, "e_phnum")?;
        let shentsize = e.u16(&mut c, "e_shentsize")?;
        e.u16(&mut c, "e_shnum")?;
        e.u16(&mut c, "e_shstrndx")?;
        let header_size = c.offset();

        let count = if phnum == PN_XNUM {
            extended_count(input, e, shoff, shentsize, header_size)?
        } else {
            u64::from(phnum)
        };
        if count != 0 {
            if phentsize < if wide { 56 } else { 32 } {
                return Err(invalid(
                    "e_phentsize",
                    if wide { 54 } else { 42 },
                    "smaller than a program header",
                )
                .into());
            }
            if phoff < header_size {
                return Err(invalid(
                    "e_phoff",
                    if wide { 32 } else { 28 },
                    "table overlaps the ELF header",
                )
                .into());
            }
        }
        Ok(Self {
            encoding: e,
            phoff,
            phentsize,
            count,
        })
    }

    /// The program header at `at`, if it is a `PT_LOAD`.
    fn load<I: Input>(&self, input: &I, at: u64) -> std::result::Result<Option<Load>, I::Error> {
        let e = self.encoding;
        // `e_phentsize` is at least this, and the table is within the file.
        let mut entry = [0; 56];
        let entry = &mut entry[..if e.wide { 56 } else { 32 }];
        input.fetch(at, entry)?;
        let mut c = Cursor::new(entry, at);
        if e.u32(&mut c, "p_type")? != PT_LOAD {
            return Ok(None);
        }
        // `p_flags` follows `p_type` in class 64 and `p_memsz` in class 32.
        if e.wide {
            e.u32(&mut c, "p_flags")?;
        }
        let offset = e.word(&mut c, "p_offset")?;
        e.word(&mut c, "p_vaddr")?;
        Ok(Some(Load {
            offset,
            paddr: e.word(&mut c, "p_paddr")?,
            filesz: e.word(&mut c, "p_filesz")?,
            memsz: e.word(&mut c, "p_memsz")?,
        }))
    }
}

/// The program-header count from `sh_info` of section header 0, for `e_phnum == PN_XNUM`.
fn extended_count<I: Input>(
    input: &I,
    e: Encoding,
    shoff: u64,
    shentsize: u16,
    header_size: u64,
) -> std::result::Result<u64, I::Error> {
    let size: u16 = if e.wide { 64 } else { 40 };
    if shoff < header_size || shentsize < size {
        return Err(invalid(
            "e_shoff",
            if e.wide { 40 } else { 32 },
            "e_phnum is PN_XNUM and there is no section header 0",
        )
        .into());
    }
    check_range(input.size(), "section header 0", shoff, u64::from(size))?;
    let mut entry = [0; 64];
    let entry = &mut entry[..usize::from(size)];
    input.fetch(shoff, entry)?;
    let at = if e.wide { 44 } else { 28 };
    let mut c = Cursor::new(&entry[at..], shoff.saturating_add(at as u64));
    let count = u64::from(e.u32(&mut c, "sh_info")?);
    if count < u64::from(PN_XNUM) {
        return Err(invalid(
            "sh_info",
            shoff.saturating_add(at as u64),
            "extended program header count is below PN_XNUM",
        )
        .into());
    }
    Ok(count)
}
