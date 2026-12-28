//! The model stored as `mkstate` sections (`docs/formats.md` §4, "Sections this project writes").
//!
//! Sections 3, 4 and 5 are decoded. Every other section the container accepts is kept as bytes with its required flag
//! and written again. All integers are little-endian. Each decoded body starts with `u16` payload version, `u16` zero and
//! `u32` record count, and its records are in ascending virtual processor order. A section with no record is neither
//! written nor accepted.

use std::collections::BTreeMap;

use machinekit_core::container::{Container, Section};
use machinekit_core::{Budget, Cursor, Error, Limits, Result};

use crate::lapic::LapicPage;
use crate::msr::{MsrSet, MsrValue};
use crate::regs::{Gpr, Registers, Segment, SegmentAttributes, TableRegister};

/// Section id of the register files.
pub const SECTION_REGISTERS: u32 = 3;
/// Section id of the state blobs.
pub const SECTION_BLOBS: u32 = 4;
/// Section id of the MSR lists.
pub const SECTION_MSRS: u32 = 5;
/// Blob kind of the xAPIC register page.
pub const BLOB_LAPIC: u32 = 1;
/// Blob kind of an XSAVE area.
pub const BLOB_XSAVE: u32 = 2;
/// Blob kind of a synthetic interrupt message page ([`crate::synic::MessagePage`]). Not decoded by this module:
/// it stays in [`VpState::blobs`].
pub const BLOB_SYNIC_MESSAGE_PAGE: u32 = 3;
/// Blob kind of a synthetic interrupt event-flag page ([`crate::synic::EventFlagPage`]). As above.
pub const BLOB_SYNIC_EVENT_FLAG_PAGE: u32 = 4;
/// The payload version of sections 3, 4 and 5.
pub const PAYLOAD_VERSION: u16 = 1;

const MSR_ENTRY_LEN: u64 = 16;

/// A state blob of a kind this version does not decode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blob {
    /// Blob kind.
    pub kind: u32,
    /// Its contents.
    pub bytes: Vec<u8>,
}

/// What is known about one virtual processor. At least one part is present.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VpState {
    /// Virtual processor index.
    pub index: u32,
    /// The register file.
    pub registers: Option<Registers>,
    /// The MSRs.
    pub msrs: Option<MsrSet>,
    /// The local APIC page.
    pub lapic: Option<LapicPage>,
    /// The XSAVE area as bytes; checking it needs CPUID data ([`crate::xsave`]).
    pub xsave: Option<Vec<u8>>,
    /// Blobs of other kinds, in ascending kind order.
    pub blobs: Vec<Blob>,
}

/// A section this module does not decode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpaqueSection {
    /// Section id.
    pub id: u32,
    /// The required flag.
    pub required: bool,
    /// The body.
    pub body: Vec<u8>,
}

/// The contents of one `mkstate` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineState {
    /// Container minor version.
    pub minor: u16,
    /// Virtual processors in ascending index order.
    pub vps: Vec<VpState>,
    /// The other sections, in directory order.
    pub sections: Vec<OpaqueSection>,
}

fn invalid(field: &'static str, offset: u64, reason: &'static str) -> Error {
    Error::Invalid {
        field,
        offset,
        reason,
    }
}

fn count_within(value: u64, limits: &Limits) -> Result<()> {
    if value > limits.max_count {
        return Err(Error::Limit {
            limit: "max_count",
            value,
            max: limits.max_count,
        });
    }
    Ok(())
}

fn zero16(c: &mut Cursor<'_>, field: &'static str) -> Result<()> {
    let at = c.offset();
    if c.u16(field)? != 0 {
        return Err(invalid(field, at, "not zero"));
    }
    Ok(())
}

fn zero32(c: &mut Cursor<'_>, field: &'static str) -> Result<()> {
    let at = c.offset();
    if c.u32(field)? != 0 {
        return Err(invalid(field, at, "not zero"));
    }
    Ok(())
}

/// Takes `len` bytes, `len` being a length field of the input.
fn take_len<'a>(c: &mut Cursor<'a>, field: &'static str, len: u64) -> Result<&'a [u8]> {
    // A length that does not fit in `usize` is longer than any input.
    c.take(field, usize::try_from(len).unwrap_or(usize::MAX))
}

fn copy(bytes: &[u8], budget: &mut Budget) -> Result<Vec<u8>> {
    let mut out = budget.vec::<u8>(bytes.len() as u64)?;
    out.extend_from_slice(bytes);
    Ok(out)
}

/// The virtual processors found so far.
struct Vps {
    map: BTreeMap<u32, VpState>,
    limits: Limits,
}

impl Vps {
    fn get(&mut self, index: u32, budget: &mut Budget) -> Result<&mut VpState> {
        if !self.map.contains_key(&index) {
            count_within(self.map.len() as u64 + 1, &self.limits)?;
            // Once for the map and once for the vector it becomes.
            budget.charge_items::<VpState>(2)?;
        }
        Ok(self.map.entry(index).or_insert_with(|| VpState {
            index,
            ..VpState::default()
        }))
    }
}

/// Reads the body header, refuses a count of zero, calls `record` once per record and refuses bytes after the last.
fn records<'a>(
    section: &Section<'a>,
    limits: &Limits,
    mut record: impl FnMut(&mut Cursor<'a>) -> Result<()>,
) -> Result<()> {
    if !section.required {
        return Err(invalid(
            "section flags",
            section.offset,
            "a state section must be required",
        ));
    }
    let mut c = Cursor::new(section.body, section.offset);
    let at = c.offset();
    if c.u16("payload version")? != PAYLOAD_VERSION {
        return Err(invalid("payload version", at, "unsupported"));
    }
    zero16(&mut c, "payload reserved")?;
    let at = c.offset();
    let count = c.u32("record count")?;
    if count == 0 {
        return Err(invalid("record count", at, "a section with no record"));
    }
    count_within(u64::from(count), limits)?;
    for _ in 0..count {
        record(&mut c)?;
    }
    if c.remaining() != 0 {
        return Err(invalid(
            "section length",
            c.offset(),
            "bytes follow the last record",
        ));
    }
    Ok(())
}

/// Refuses a record that is not after the one before it.
fn ascending<T: Ord + Copy>(last: &mut Option<T>, next: T, at: u64) -> Result<()> {
    if last.is_some_and(|last| next <= last) {
        return Err(invalid("record order", at, "not ascending"));
    }
    *last = Some(next);
    Ok(())
}

fn read_segment(c: &mut Cursor<'_>) -> Result<Segment> {
    let selector = c.u16("segment selector")?;
    zero16(c, "segment reserved")?;
    let at = c.offset();
    let word = c.u32("segment attributes")?;
    let attributes = SegmentAttributes::from_vmx(word);
    if attributes.to_vmx() != word {
        return Err(invalid("segment attributes", at, "reserved bit set"));
    }
    let base = c.u64("segment base")?;
    let limit = c.u32("segment limit")?;
    zero32(c, "segment reserved")?;
    Ok(Segment {
        selector,
        base,
        limit,
        attributes,
    })
}

fn read_table(c: &mut Cursor<'_>) -> Result<TableRegister> {
    let base = c.u64("table base")?;
    let limit = c.u16("table limit")?;
    zero16(c, "table reserved")?;
    zero32(c, "table reserved")?;
    Ok(TableRegister { base, limit })
}

fn read_registers(c: &mut Cursor<'_>) -> Result<Registers> {
    let mut r = Registers::default();
    for register in Gpr::ALL {
        r.set_gpr(register, c.u64("gpr")?);
    }
    r.rip = c.u64("rip")?;
    r.rflags = c.u64("rflags")?;
    for segment in [
        &mut r.es,
        &mut r.cs,
        &mut r.ss,
        &mut r.ds,
        &mut r.fs,
        &mut r.gs,
        &mut r.ldtr,
        &mut r.tr,
    ] {
        *segment = read_segment(c)?;
    }
    r.gdtr = read_table(c)?;
    r.idtr = read_table(c)?;
    for value in [&mut r.cr0, &mut r.cr2, &mut r.cr3, &mut r.cr4, &mut r.cr8] {
        *value = c.u64("control register")?;
    }
    for value in &mut r.dr {
        *value = c.u64("debug register")?;
    }
    r.dr6 = c.u64("dr6")?;
    r.dr7 = c.u64("dr7")?;
    r.efer = c.u64("efer")?;
    Ok(r)
}

fn write_registers(out: &mut Vec<u8>, r: &Registers) -> Result<()> {
    let mut put = |value: u64| out.extend_from_slice(&value.to_le_bytes());
    for register in Gpr::ALL {
        put(r.gpr(register));
    }
    put(r.rip);
    put(r.rflags);
    for s in [r.es, r.cs, r.ss, r.ds, r.fs, r.gs, r.ldtr, r.tr] {
        let word = s.attributes.to_vmx();
        if SegmentAttributes::from_vmx(word) != s.attributes {
            return Err(invalid("segment attributes", 0, "type or DPL out of range"));
        }
        out.extend_from_slice(&s.selector.to_le_bytes());
        out.extend_from_slice(&[0; 2]);
        out.extend_from_slice(&word.to_le_bytes());
        out.extend_from_slice(&s.base.to_le_bytes());
        out.extend_from_slice(&s.limit.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
    }
    for t in [r.gdtr, r.idtr] {
        out.extend_from_slice(&t.base.to_le_bytes());
        out.extend_from_slice(&t.limit.to_le_bytes());
        out.extend_from_slice(&[0; 6]);
    }
    let [dr0, dr1, dr2, dr3] = r.dr;
    for value in [
        r.cr0, r.cr2, r.cr3, r.cr4, r.cr8, dr0, dr1, dr2, dr3, r.dr6, r.dr7, r.efer,
    ] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    Ok(())
}

/// A section body being written.
struct Body {
    bytes: Vec<u8>,
    count: u32,
}

impl Body {
    fn new() -> Self {
        let mut bytes = PAYLOAD_VERSION.to_le_bytes().to_vec();
        bytes.extend_from_slice(&[0; 6]);
        Self { bytes, count: 0 }
    }

    fn start_record(&mut self, vp: u32) -> Result<()> {
        self.count = self
            .count
            .checked_add(1)
            .ok_or_else(|| invalid("record count", 4, "does not fit in 32 bits"))?;
        self.u32(vp);
        Ok(())
    }

    fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn blob(&mut self, vp: u32, kind: u32, bytes: &[u8]) -> Result<()> {
        self.start_record(vp)?;
        self.u32(kind);
        self.u64(bytes.len() as u64);
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    /// The body, or `None` if it has no record.
    fn finish(mut self) -> Option<Vec<u8>> {
        self.bytes[4..8].copy_from_slice(&self.count.to_le_bytes());
        (self.count != 0).then_some(self.bytes)
    }
}

impl MachineState {
    /// Reads a whole container and decodes it.
    ///
    /// # Errors
    ///
    /// Whatever [`Container::parse`] returns, or [`Error::Truncated`], [`Error::Limit`] or [`Error::Invalid`] for a
    /// state section that is not as `docs/formats.md` §4 says.
    pub fn from_bytes(input: &[u8], limits: &Limits) -> Result<Self> {
        let mut budget = Budget::new(limits);
        let container = Container::parse_with(input, &mut budget)?;
        let mut vps = Vps {
            map: BTreeMap::new(),
            limits: *limits,
        };
        let mut sections = budget.vec::<OpaqueSection>(container.sections.len() as u64)?;
        for section in &container.sections {
            match section.id {
                SECTION_REGISTERS => read_register_section(section, &mut vps, &mut budget)?,
                SECTION_BLOBS => read_blob_section(section, &mut vps, &mut budget)?,
                SECTION_MSRS => read_msr_section(section, &mut vps, &mut budget)?,
                id => sections.push(OpaqueSection {
                    id,
                    required: section.required,
                    body: copy(section.body, &mut budget)?,
                }),
            }
        }
        Ok(Self {
            minor: container.minor,
            vps: vps.map.into_values().collect(),
            sections,
        })
    }

    /// Writes the state as a container: sections 3, 4 and 5 (each only if it has a record), then the others.
    ///
    /// The result is read back under `limits` before it is returned, so nothing is written that
    /// [`MachineState::from_bytes`] would refuse.
    ///
    /// # Errors
    ///
    /// [`Error::Limit`], or [`Error::Invalid`] for virtual processors or blobs out of order, a virtual processor with
    /// no state, a decoded section id or blob kind given as opaque, or segment attributes the format cannot hold.
    pub fn to_bytes(&self, limits: &Limits) -> Result<Vec<u8>> {
        let mut registers = Body::new();
        let mut blobs = Body::new();
        let mut msrs = Body::new();
        let mut last = None;
        for vp in &self.vps {
            ascending(&mut last, vp.index, 0)?;
            if vp.registers.is_none()
                && vp.msrs.is_none()
                && vp.lapic.is_none()
                && vp.xsave.is_none()
                && vp.blobs.is_empty()
            {
                return Err(invalid("virtual processor", 0, "has no state"));
            }
            if let Some(r) = &vp.registers {
                registers.start_record(vp.index)?;
                registers.u32(0);
                write_registers(&mut registers.bytes, r)?;
            }
            if let Some(set) = &vp.msrs {
                let count = u32::try_from(set.entries().len())
                    .map_err(|_| invalid("msr count", 0, "does not fit in 32 bits"))?;
                msrs.start_record(vp.index)?;
                msrs.u32(count);
                for &MsrValue { index, value } in set.entries() {
                    msrs.u32(index);
                    msrs.u32(0);
                    msrs.u64(value);
                }
            }
            // Kinds below the two decoded ones go first, so records stay in ascending kind order.
            let low = vp.blobs.iter().take_while(|b| b.kind < BLOB_LAPIC).count();
            let (first, rest) = vp.blobs.split_at(low);
            for blob in first {
                blobs.blob(vp.index, blob.kind, &blob.bytes)?;
            }
            if let Some(page) = &vp.lapic {
                blobs.blob(vp.index, BLOB_LAPIC, page.as_bytes())?;
            }
            if let Some(area) = &vp.xsave {
                blobs.blob(vp.index, BLOB_XSAVE, area)?;
            }
            for blob in rest {
                if matches!(blob.kind, BLOB_LAPIC | BLOB_XSAVE) {
                    return Err(invalid("blob kind", 0, "has a field of its own"));
                }
                blobs.blob(vp.index, blob.kind, &blob.bytes)?;
            }
        }

        let bodies = [
            (SECTION_REGISTERS, registers.finish()),
            (SECTION_BLOBS, blobs.finish()),
            (SECTION_MSRS, msrs.finish()),
        ];
        let mut sections: Vec<Section<'_>> = bodies
            .iter()
            .filter_map(|(id, body)| Some(Section::new(*id, true, body.as_deref()?)))
            .collect();
        for s in &self.sections {
            if matches!(s.id, SECTION_REGISTERS | SECTION_BLOBS | SECTION_MSRS) {
                return Err(invalid("section id", 0, "a decoded section given as bytes"));
            }
            sections.push(Section::new(s.id, s.required, &s.body));
        }
        let out = Container {
            minor: self.minor,
            sections,
        }
        .to_bytes(limits)?;
        Self::from_bytes(&out, limits)?;
        Ok(out)
    }
}

fn read_register_section(section: &Section<'_>, vps: &mut Vps, budget: &mut Budget) -> Result<()> {
    let limits = vps.limits;
    let mut last = None;
    records(section, &limits, |c| {
        let at = c.offset();
        let index = c.u32("vp index")?;
        ascending(&mut last, index, at)?;
        zero32(c, "record reserved")?;
        let registers = read_registers(c)?;
        vps.get(index, budget)?.registers = Some(registers);
        Ok(())
    })
}

fn read_blob_section(section: &Section<'_>, vps: &mut Vps, budget: &mut Budget) -> Result<()> {
    let limits = vps.limits;
    let mut last = None;
    records(section, &limits, |c| {
        let at = c.offset();
        let index = c.u32("vp index")?;
        let kind = c.u32("blob kind")?;
        ascending(&mut last, (index, kind), at)?;
        let len = c.u64("blob length")?;
        let bytes = take_len(c, "blob", len)?;
        let vp = vps.get(index, budget)?;
        match kind {
            BLOB_LAPIC => {
                budget.charge(bytes.len() as u64)?;
                vp.lapic = Some(LapicPage::from_bytes(bytes, &limits)?);
            }
            BLOB_XSAVE => vp.xsave = Some(copy(bytes, budget)?),
            _ => {
                count_within(vp.blobs.len() as u64 + 1, &limits)?;
                // Twice, for the growth of the vector.
                budget.charge_items::<Blob>(2)?;
                vp.blobs.push(Blob {
                    kind,
                    bytes: copy(bytes, budget)?,
                });
            }
        }
        Ok(())
    })
}

fn read_msr_section(section: &Section<'_>, vps: &mut Vps, budget: &mut Budget) -> Result<()> {
    let limits = vps.limits;
    let mut last = None;
    records(section, &limits, |c| {
        let at = c.offset();
        let index = c.u32("vp index")?;
        ascending(&mut last, index, at)?;
        let count = u64::from(c.u32("msr count")?);
        count_within(count, &limits)?;
        let start = c.offset();
        let mut entries = Cursor::new(take_len(c, "msr entries", count * MSR_ENTRY_LEN)?, start);
        // Twice, for the growth of the vector.
        budget.charge_items::<MsrValue>(count * 2)?;
        let mut set = MsrSet::new();
        for _ in 0..count {
            let msr = entries.u32("msr index")?;
            zero32(&mut entries, "msr reserved")?;
            set.push(msr, entries.u64("msr value")?);
        }
        vps.get(index, budget)?.msrs = Some(set);
        Ok(())
    })
}
