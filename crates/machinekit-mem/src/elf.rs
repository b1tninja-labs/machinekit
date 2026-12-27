//! An ELF core file as guest-physical memory.
//!
//! The layout is the System V gABI's (`gabi` §4.eheader, §4.sheader, §5.pheader); the program-header count past
//! `0xFFFF` is the AMD64 psABI's (`x86-64-psabi` §4.1.2), applied here to every machine and class.
//!
//! The gABI leaves the contents of a core file unspecified. **Assumed**, not taken from any producer's source:
//! `p_paddr` of a `PT_LOAD` header is the guest-physical address of the segment. A core file of a process has no
//! physical addresses, and nothing in the file says which kind it is, so the caller must know that the file is a
//! dump of physical memory. `p_vaddr`, `p_flags`, `p_align`, `e_machine` and every note are not read.

use machinekit_core::{Budget, Cursor, Error, Limits, Result};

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
    /// and for two segments whose physical ranges overlap.
    pub fn new(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        let size = bytes.len() as u64;
        if size > limits.max_input {
            return Err(Error::Limit {
                limit: "max_input",
                value: size,
                max: limits.max_input,
            });
        }
        let header = Header::read(bytes)?;
        let count = header.count;
        if count > limits.max_count {
            return Err(Error::Limit {
                limit: "max_count",
                value: count,
                max: limits.max_count,
            });
        }

        // The whole table must be in the input before anything is allocated for it.
        let stride = u64::from(header.phentsize);
        let table = count.checked_mul(stride).ok_or(invalid(
            "program header table",
            header.phoff,
            "size overflows",
        ))?;
        slice(bytes, "program header table", header.phoff, table)?;

        let mut budget = Budget::new(limits);
        // `(gpa, exclusive end of the memory image, file bytes, offset of the program header)`.
        let mut segments = budget.vec::<(u64, u64, &[u8], u64)>(count)?;
        for index in 0..count {
            // Inside the table, so neither operation can overflow.
            let at = header.phoff + index * stride;
            let Some(load) = header.load(bytes, at)? else {
                continue;
            };
            if load.filesz > load.memsz {
                return Err(invalid("p_filesz", at, "is larger than p_memsz"));
            }
            let end = load.paddr.checked_add(load.memsz).ok_or(invalid(
                "p_paddr",
                at,
                "segment passes the end of the address space",
            ))?;
            let data = slice(bytes, "segment data", load.offset, load.filesz)?;
            if load.memsz != 0 {
                segments.push((load.paddr, end, data, at));
            }
        }

        segments.sort_unstable_by_key(|s| s.0);
        for pair in segments.windows(2) {
            if pair[0].1 > pair[1].0 {
                return Err(invalid(
                    "p_paddr",
                    pair[1].3,
                    "segment overlaps another segment",
                ));
            }
        }

        let mut ranges = budget.vec::<(u64, &[u8])>(segments.len() as u64)?;
        ranges.extend(
            segments
                .iter()
                .filter(|s| !s.2.is_empty())
                .map(|s| (s.0, s.2)),
        );
        Ok(Self(SparseMemory::from_checked(ranges)))
    }
}

impl GuestMemory for ElfCoreMemory<'_> {
    fn read(&self, gpa: u64, buf: &mut [u8]) -> Result<Vec<Hole>> {
        self.0.read(gpa, buf)
    }
}

const fn invalid(field: &'static str, offset: u64, reason: &'static str) -> Error {
    Error::Invalid {
        field,
        offset,
        reason,
    }
}

/// `len` bytes of the input at `offset`.
fn slice<'a>(bytes: &'a [u8], field: &'static str, offset: u64, len: u64) -> Result<&'a [u8]> {
    let size = bytes.len() as u64;
    let range = offset
        .checked_add(len)
        .filter(|&end| end <= size)
        .and_then(|end| Some(usize::try_from(offset).ok()?..usize::try_from(end).ok()?));
    range
        .and_then(|range| bytes.get(range))
        .ok_or(Error::Truncated {
            field,
            offset,
            need: len,
            have: size.saturating_sub(offset),
        })
}

/// A cursor over the input from `offset` on, which may be past its end.
fn cursor(bytes: &[u8], offset: u64) -> Cursor<'_> {
    let start = usize::try_from(offset).map_or(bytes.len(), |o| o.min(bytes.len()));
    Cursor::new(&bytes[start..], offset)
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
    fn read(bytes: &[u8]) -> Result<Self> {
        let mut c = cursor(bytes, 0);
        if c.array::<4>("e_ident magic")? != *b"\x7fELF" {
            return Err(invalid("e_ident magic", 0, "not an ELF file"));
        }
        let wide = match c.u8("EI_CLASS")? {
            1 => false,
            2 => true,
            _ => return Err(invalid("EI_CLASS", 4, "neither 32-bit nor 64-bit")),
        };
        let big = match c.u8("EI_DATA")? {
            1 => false,
            2 => true,
            _ => return Err(invalid("EI_DATA", 5, "unknown byte order")),
        };
        if c.u8("EI_VERSION")? != 1 {
            return Err(invalid("EI_VERSION", 6, "unknown version"));
        }
        c.take("e_ident padding", 9)?;
        let e = Encoding { wide, big };
        if e.u16(&mut c, "e_type")? != ET_CORE {
            return Err(invalid("e_type", 16, "not a core file"));
        }
        e.u16(&mut c, "e_machine")?;
        if e.u32(&mut c, "e_version")? != 1 {
            return Err(invalid("e_version", 20, "unknown version"));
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
            extended_count(bytes, e, shoff, shentsize, header_size)?
        } else {
            u64::from(phnum)
        };
        if count != 0 {
            if phentsize < if wide { 56 } else { 32 } {
                return Err(invalid(
                    "e_phentsize",
                    if wide { 54 } else { 42 },
                    "smaller than a program header",
                ));
            }
            if phoff < header_size {
                return Err(invalid(
                    "e_phoff",
                    if wide { 32 } else { 28 },
                    "table overlaps the ELF header",
                ));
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
    fn load(&self, bytes: &[u8], at: u64) -> Result<Option<Load>> {
        let e = self.encoding;
        let mut c = cursor(bytes, at);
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
fn extended_count(
    bytes: &[u8],
    e: Encoding,
    shoff: u64,
    shentsize: u16,
    header_size: u64,
) -> Result<u64> {
    let size: u16 = if e.wide { 64 } else { 40 };
    if shoff < header_size || shentsize < size {
        return Err(invalid(
            "e_shoff",
            if e.wide { 40 } else { 32 },
            "e_phnum is PN_XNUM and there is no section header 0",
        ));
    }
    let entry = slice(bytes, "section header 0", shoff, u64::from(size))?;
    let at = if e.wide { 44 } else { 28 };
    let mut c = Cursor::new(&entry[at..], shoff.saturating_add(at as u64));
    let count = u64::from(e.u32(&mut c, "sh_info")?);
    if count < u64::from(PN_XNUM) {
        return Err(invalid(
            "sh_info",
            shoff.saturating_add(at as u64),
            "extended program header count is below PN_XNUM",
        ));
    }
    Ok(count)
}
