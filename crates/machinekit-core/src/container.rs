//! The `mkstate` container (`docs/formats.md` §4): a header, a section directory and section bodies.
//!
//! All integers are little-endian. The header is the magic, `u16` major, `u16` minor, `u32` section count and
//! `u64` total length. Each directory entry is `u32` id, `u32` flags (bit 0: required), `u64` offset, `u64` length,
//! `u32` CRC-32C of the body and `u32` zero. Only the bodies are covered by a CRC.
//!
//! Beyond §4, the reader and writer also refuse a repeated id, an undefined flag bit, a nonzero reserved field,
//! bytes after the total length, a body that starts inside the header or directory, and a major version other than
//! [`MAJOR`]. The reader also refuses a byte after the directory that no body covers: there is no padding.
//!
//! The reader checks the whole directory before it computes any CRC, so the bytes it sums are at most the file's.

use std::collections::BTreeSet;

use crate::limits::within;
use crate::{Budget, Cursor, Error, Limits, Result};

/// The first eight bytes of a container.
pub const MAGIC: [u8; 8] = *b"MKSTATE\0";
/// The major version this code reads and writes.
pub const MAJOR: u16 = 1;
/// Size of the fixed header.
pub const HEADER_LEN: usize = 24;
/// Size of one directory entry.
pub const ENTRY_LEN: usize = 32;

const FLAG_REQUIRED: u32 = 1;

/// The name of a section id this version knows, or `None`.
#[must_use]
pub const fn section_name(id: u32) -> Option<&'static str> {
    Some(match id {
        1 => "manifest",
        2 => "partition properties",
        3 => "vp registers",
        4 => "vp state blobs",
        5 => "msr list",
        6 => "memory map",
        7 => "memory pages",
        8 => "platform tables",
        9 => "chipset state",
        10 => "vmbus state",
        11 => "device state",
        12 => "disk references",
        _ => return None,
    })
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0_u32; 256];
    let mut i = 0;
    let mut seed = 0_u32;
    while i < 256 {
        let mut crc = seed;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0x82F6_3B78
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
        seed += 1;
    }
    table
};

/// CRC-32C (Castagnoli) of `bytes`.
#[must_use]
pub fn crc32c(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, &b| {
        (crc >> 8) ^ CRC_TABLE[usize::from(crc.to_le_bytes()[0] ^ b)]
    })
}

/// One section. An unknown optional section is kept as it is, so writing the container again preserves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Section<'a> {
    /// Section id.
    pub id: u32,
    /// Whether a reader that does not know the id must refuse the file.
    pub required: bool,
    /// Where the body was in the parsed input. The writer ignores it and lays bodies out itself.
    pub offset: u64,
    /// The body.
    pub body: &'a [u8],
}

impl<'a> Section<'a> {
    /// A section to be written.
    #[must_use]
    pub const fn new(id: u32, required: bool, body: &'a [u8]) -> Self {
        Self {
            id,
            required,
            offset: 0,
            body,
        }
    }
}

/// A parsed, or to be written, container.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Container<'a> {
    /// Minor version.
    pub minor: u16,
    /// Sections in directory order.
    pub sections: Vec<Section<'a>>,
}

fn invalid(field: &'static str, offset: u64, reason: &'static str) -> Error {
    Error::Invalid {
        field,
        offset,
        reason,
    }
}

/// Bounds the section count and charges the directory's three vectors. The writer only builds one of them, but
/// charges the same, so it refuses whatever the reader would.
fn charge_directory(budget: &mut Budget, count: u64, limits: &Limits) -> Result<()> {
    within("max_count", count, limits.max_count)?;
    budget.charge_items::<Section<'_>>(count)?;
    budget.charge_items::<u32>(count)?;
    budget.charge_items::<(u64, u64)>(count)
}

/// The rules a section must meet whether it is read or written. `seen` collects the ids.
fn check_section(seen: &mut BTreeSet<u32>, id: u32, required: bool, at: u64) -> Result<()> {
    if required && section_name(id).is_none() {
        return Err(invalid("section id", at, "unknown required section"));
    }
    if !seen.insert(id) {
        return Err(invalid("section id", at, "repeated section id"));
    }
    Ok(())
}

/// Refuses bodies that overlap, and bytes between `start` and `end` that are in none of them. `extents` are the
/// bodies that are not empty, each already within that range.
fn check_cover(extents: &mut [(u64, u64)], start: u64, end: u64) -> Result<()> {
    extents.sort_unstable();
    if let Some(pair) = extents.windows(2).find(|pair| pair[1].0 < pair[0].1) {
        return Err(invalid("section offset", pair[1].0, "sections overlap"));
    }
    let mut covered = start;
    for &(from, to) in extents.iter().chain(&[(end, end)]) {
        if from > covered {
            return Err(invalid(
                "section offset",
                covered,
                "bytes belong to no section",
            ));
        }
        covered = to;
    }
    Ok(())
}

impl<'a> Container<'a> {
    /// The section with this id.
    #[must_use]
    pub fn section(&self, id: u32) -> Option<&Section<'a>> {
        self.sections.iter().find(|s| s.id == id)
    }

    /// Reads a whole container. Bodies borrow from `input`.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`], [`Error::Limit`] or [`Error::Invalid`]; see the module documentation.
    pub fn parse(input: &'a [u8], limits: &Limits) -> Result<Self> {
        Self::parse_with(input, &mut Budget::new(limits))
    }

    /// [`Container::parse`] under a budget the caller goes on using, so that the directory counts towards the
    /// total allocation of the whole read.
    ///
    /// # Errors
    ///
    /// As [`Container::parse`].
    pub fn parse_with(input: &'a [u8], budget: &mut Budget) -> Result<Self> {
        let limits = *budget.limits();
        let len = input.len() as u64;
        within("max_input", len, limits.max_input)?;
        let mut c = Cursor::new(input, 0);
        if c.array::<8>("magic")? != MAGIC {
            return Err(invalid("magic", 0, "not an mkstate container"));
        }
        if c.u16("major")? != MAJOR {
            return Err(invalid("major", 8, "unsupported major version"));
        }
        let minor = c.u16("minor")?;
        let count = c.u32("section count")?;
        let total = c.u64("total length")?;
        if total > len {
            return Err(Error::Truncated {
                field: "container",
                offset: 0,
                need: total,
                have: len,
            });
        }
        if total < len {
            return Err(invalid("total length", 16, "bytes follow the container"));
        }
        within("max_count", u64::from(count), limits.max_count)?;
        let directory_len = u64::from(count) * ENTRY_LEN as u64;
        if directory_len > c.remaining() as u64 {
            return Err(Error::Truncated {
                field: "section directory",
                offset: c.offset(),
                need: directory_len,
                have: c.remaining() as u64,
            });
        }
        let bodies_start = HEADER_LEN as u64 + directory_len;

        // The sections are the container's one level of nesting.
        budget.nested(|budget| charge_directory(budget, u64::from(count), &limits))?;

        // The directory fits in the input, so `count` fits in a `usize`.
        let capacity = usize::try_from(count).unwrap_or(0);
        let mut sections = Vec::with_capacity(capacity);
        let mut seen = BTreeSet::new();
        let mut extents = Vec::with_capacity(capacity);
        for _ in 0..count {
            let at = c.offset();
            let id = c.u32("section id")?;
            let flags = c.u32("section flags")?;
            let offset = c.u64("section offset")?;
            let length = c.u64("section length")?;
            // Checked below, once the whole directory has passed.
            c.u32("section crc")?;
            if c.u32("section reserved")? != 0 {
                return Err(invalid("section reserved", at + 28, "not zero"));
            }
            if flags & !FLAG_REQUIRED != 0 {
                return Err(invalid("section flags", at + 4, "undefined flag bit"));
            }
            let required = flags & FLAG_REQUIRED != 0;
            check_section(&mut seen, id, required, at)?;
            within("max_alloc", length, limits.max_alloc)?;
            if offset < bodies_start {
                return Err(invalid("section offset", at + 8, "inside the directory"));
            }
            let end = offset
                .checked_add(length)
                .filter(|&end| end <= total)
                .ok_or_else(|| invalid("section length", at + 16, "ends outside the file"))?;
            let body = usize::try_from(offset)
                .ok()
                .zip(usize::try_from(end).ok())
                .and_then(|(from, to)| input.get(from..to))
                .ok_or_else(|| invalid("section offset", at + 8, "outside the file"))?;
            if length != 0 {
                extents.push((offset, end));
            }
            sections.push(Section {
                id,
                required,
                offset,
                body,
            });
        }
        check_cover(&mut extents, bodies_start, total)?;

        // The bodies are disjoint, so this reads no byte of the file twice.
        let mut entry = Cursor::new(input, 0);
        entry.take("header", HEADER_LEN)?;
        for section in &sections {
            let at = entry.offset();
            entry.take("section entry", 24)?;
            let crc = entry.u32("section crc")?;
            entry.u32("section reserved")?;
            if crc32c(section.body) != crc {
                return Err(invalid("section crc", at + 24, "CRC-32C mismatch"));
            }
        }
        Ok(Self { minor, sections })
    }

    /// Writes the container, bodies in directory order with no gaps.
    ///
    /// # Errors
    ///
    /// [`Error::Limit`] or [`Error::Invalid`] for anything [`Container::parse`] would refuse under `limits`.
    pub fn to_bytes(&self, limits: &Limits) -> Result<Vec<u8>> {
        let count = self.sections.len() as u64;
        Budget::new(limits).nested(|budget| charge_directory(budget, count, limits))?;
        let count = u32::try_from(count)
            .map_err(|_| invalid("section count", 12, "does not fit in 32 bits"))?;
        let bodies_start = HEADER_LEN as u64 + u64::from(count) * ENTRY_LEN as u64;
        let mut total = bodies_start;
        let mut seen = BTreeSet::new();
        for s in &self.sections {
            check_section(&mut seen, s.id, s.required, total)?;
            within("max_alloc", s.body.len() as u64, limits.max_alloc)?;
            total = total.saturating_add(s.body.len() as u64);
        }
        within("max_input", total, limits.max_input)?;

        let capacity = usize::try_from(total)
            .map_err(|_| invalid("total length", 16, "does not fit in memory"))?;
        let mut out = Vec::with_capacity(capacity);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&MAJOR.to_le_bytes());
        out.extend_from_slice(&self.minor.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&total.to_le_bytes());
        let mut offset = bodies_start;
        for s in &self.sections {
            let length = s.body.len() as u64;
            out.extend_from_slice(&s.id.to_le_bytes());
            out.extend_from_slice(&u32::from(s.required).to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
            out.extend_from_slice(&length.to_le_bytes());
            out.extend_from_slice(&crc32c(s.body).to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes());
            offset += length;
        }
        for s in &self.sections {
            out.extend_from_slice(s.body);
        }
        Ok(out)
    }
}
