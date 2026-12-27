//! The XSAVE area: legacy region, header and extended region.
//!
//! Sources, read in `primarysource`:
//!
//! - Intel SDM 325462 §vol1.13.2 (CPUID leaf `0DH` sub-leaves), §vol1.13.4 to §vol1.13.4.3 (area, legacy region,
//!   header, standard and compacted formats), §vol1.13.5.1 and §vol1.13.5.2 (x87 and SSE fields), §vol1.13.8.1 and
//!   §vol1.13.8.2 (what `XRSTOR` faults on).
//! - AMD APM 24593 §vol2.11.5.3 (same legacy and header offsets; components at the CPUID offsets).
//!
//! Component offsets are never assumed: the caller supplies the CPUID data of the processor that wrote the area.
//! That the WHP `XsaveState` blob is such an area is **unconfirmed** (`docs/notes-whp-state.md`, G2); this module
//! does not claim it.

use machinekit_core::{Budget, Cursor, Error, Limits, Result};

/// Length of the legacy (`FXSAVE` image) region.
pub const LEGACY_LEN: usize = 512;
/// Length of the XSAVE header.
pub const HEADER_LEN: usize = 64;
/// Where the extended region starts.
pub const EXTENDED_OFFSET: usize = LEGACY_LEN + HEADER_LEN;

const COMPACTED: u64 = 1 << 63;
/// State components are numbered 0 to 62.
const COMPONENTS: u8 = 63;

/// The registers one CPUID sub-leaf returned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuidRegs {
    /// `EAX`.
    pub eax: u32,
    /// `EBX`.
    pub ebx: u32,
    /// `ECX`.
    pub ecx: u32,
    /// `EDX`.
    pub edx: u32,
}

/// What CPUID leaf `0DH`, sub-leaf `index` (2 to 62), says about one state component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Component {
    /// Component number.
    pub index: u8,
    /// Bytes it needs (`EAX`).
    pub size: u32,
    /// Offset in the standard format (`EBX`); meaningless for a supervisor component.
    pub standard_offset: u32,
    /// `ECX` bit 0: managed only through `IA32_XSS`, so only in the compacted format.
    pub supervisor: bool,
    /// `ECX` bit 1: starts on a 64-byte boundary in the compacted format.
    pub aligned_64: bool,
}

/// The extended state components of one processor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XsaveCpuid {
    components: [Option<Component>; COMPONENTS as usize],
}

impl XsaveCpuid {
    /// Build from `(sub-leaf, registers)` pairs of CPUID leaf `0DH`.
    ///
    /// Sub-leaves 0 and 1 are ignored, as is a sub-leaf whose `EAX` is zero (component not supported).
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] for a sub-leaf above 62, a repeated sub-leaf, or a user component whose offset is
    /// inside the legacy region or header.
    pub fn from_subleaves(subleaves: impl IntoIterator<Item = (u32, CpuidRegs)>) -> Result<Self> {
        let mut components = [None; COMPONENTS as usize];
        for (subleaf, regs) in subleaves {
            if subleaf < 2 || regs.eax == 0 {
                continue;
            }
            let bad = |reason| Error::Invalid {
                field: "cpuid 0dh sub-leaf",
                offset: u64::from(subleaf),
                reason,
            };
            let index = u8::try_from(subleaf)
                .ok()
                .filter(|i| *i < COMPONENTS)
                .ok_or_else(|| bad("no such state component"))?;
            let supervisor = regs.ecx & 1 != 0;
            if !supervisor && (regs.ebx as usize) < EXTENDED_OFFSET {
                return Err(bad("user component inside the legacy region or header"));
            }
            let slot = &mut components[usize::from(index)];
            if slot.is_some() {
                return Err(bad("repeated"));
            }
            *slot = Some(Component {
                index,
                size: regs.eax,
                standard_offset: regs.ebx,
                supervisor,
                aligned_64: regs.ecx & 2 != 0,
            });
        }
        Ok(Self { components })
    }

    /// The description of component `index`, if the processor has it.
    #[must_use]
    pub fn component(&self, index: u8) -> Option<Component> {
        self.components.get(usize::from(index)).copied().flatten()
    }
}

/// Which layout the extended region uses (`XCOMP_BV` bit 63).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Each component at its CPUID offset.
    Standard,
    /// Components of `XCOMP_BV` packed in order.
    Compacted,
}

/// Where one extended component lies in the area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    /// Component number.
    pub index: u8,
    /// Offset from the start of the area.
    pub offset: usize,
    /// Length in bytes.
    pub len: usize,
}

/// The 64-byte XSAVE header, checked as far as it can be without CPUID data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XsaveHeader {
    /// Components that are not in their initial state.
    pub xstate_bv: u64,
    /// The raw `XCOMP_BV`, format bit included.
    pub xcomp_bv: u64,
}

impl XsaveHeader {
    /// Reads the header of an area that starts at the first byte of `bytes`.
    ///
    /// The extended region is not looked at, so its length is not checked; [`XsaveArea::parse`] does that.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`] if `bytes` is shorter than the legacy region and header, or [`Error::Invalid`] for a
    /// header `XRSTOR` would fault on.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut cursor = Cursor::new(bytes, 0);
        cursor.take("xsave legacy region", LEGACY_LEN)?;
        let xstate_bv = cursor.u64("XSTATE_BV")?;
        let xcomp_bv = cursor.u64("XCOMP_BV")?;
        let reserved = cursor.take("xsave header reserved", HEADER_LEN - 16)?;

        if xstate_bv & COMPACTED != 0 {
            return Err(invalid("XSTATE_BV", 512, "bit 63 is not a state component"));
        }
        if xcomp_bv & COMPACTED != 0 {
            if reserved.iter().any(|&b| b != 0) {
                return Err(invalid("xsave header reserved", 528, "not zero"));
            }
            if xstate_bv & !xcomp_bv != 0 {
                return Err(invalid("XSTATE_BV", 512, "sets a bit XCOMP_BV does not"));
            }
        } else if xcomp_bv != 0 || reserved[..8].iter().any(|&b| b != 0) {
            // The standard form of XRSTOR faults on any nonzero byte of 23:8.
            return Err(invalid("XCOMP_BV", 520, "header bytes 23:8 not zero"));
        }
        Ok(Self {
            xstate_bv,
            xcomp_bv,
        })
    }

    /// Standard or compacted.
    #[must_use]
    pub fn format(self) -> Format {
        if self.xcomp_bv & COMPACTED == 0 {
            Format::Standard
        } else {
            Format::Compacted
        }
    }
}

/// A validated XSAVE area. The bytes are kept as given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XsaveArea {
    bytes: Vec<u8>,
    xstate_bv: u64,
    xcomp_bv: u64,
    placed: Vec<Placed>,
    required: usize,
}

fn invalid(field: &'static str, offset: u64, reason: &'static str) -> Error {
    Error::Invalid {
        field,
        offset,
        reason,
    }
}

fn check(limit: &'static str, value: u64, max: u64) -> Result<()> {
    if value > max {
        return Err(Error::Limit { limit, value, max });
    }
    Ok(())
}

impl XsaveArea {
    /// Check `bytes` against its own header and the processor's component table.
    ///
    /// The area may be longer than the header requires (software sizes it for every enabled component), never
    /// shorter.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`] if the area is shorter than the header requires, [`Error::Limit`], or
    /// [`Error::Invalid`] for a header `XRSTOR` would fault on, a component CPUID does not describe, a supervisor
    /// component in the standard format, or overlapping CPUID offsets.
    pub fn parse(bytes: &[u8], cpuid: &XsaveCpuid, limits: &Limits) -> Result<Self> {
        let len = bytes.len() as u64;
        check("max_input", len, limits.max_input)?;
        let XsaveHeader {
            xstate_bv,
            xcomp_bv,
        } = XsaveHeader::parse(bytes)?;
        let compacted = xcomp_bv & COMPACTED != 0;
        let present = if compacted {
            xcomp_bv & !COMPACTED
        } else {
            xstate_bv
        };

        let mut budget = Budget::new(limits);
        let wanted = u64::from((present >> 2).count_ones());
        check("max_count", wanted, limits.max_count)?;
        let mut placed = budget.vec::<Placed>(wanted)?;
        let mut required = EXTENDED_OFFSET as u64;
        let mut next = EXTENDED_OFFSET as u64;
        for index in (2..COMPONENTS).filter(|i| present & (1 << i) != 0) {
            let component = cpuid
                .component(index)
                .ok_or_else(|| invalid("state component", 512, "not described by CPUID"))?;
            let start = if compacted {
                if component.aligned_64 {
                    next.next_multiple_of(64)
                } else {
                    next
                }
            } else if component.supervisor {
                return Err(invalid(
                    "state component",
                    512,
                    "supervisor component in the standard format",
                ));
            } else {
                u64::from(component.standard_offset)
            };
            // At most 61 components of at most u32::MAX bytes each: no u64 overflow.
            next = start + u64::from(component.size);
            required = required.max(next);
            check("max_alloc", required, limits.max_alloc)?;
            placed.push(Placed {
                index,
                offset: usize::try_from(start)
                    .map_err(|_| invalid("state component", 512, "beyond the address space"))?,
                len: component.size as usize,
            });
        }
        let mut ranges = budget.vec::<(usize, usize)>(wanted)?;
        ranges.extend(placed.iter().map(|p| (p.offset, p.len)));
        ranges.sort_unstable();
        if ranges.windows(2).any(|w| w[1].0 - w[0].0 < w[0].1) {
            return Err(invalid("state component", 512, "CPUID offsets overlap"));
        }

        if len < required {
            return Err(Error::Truncated {
                field: "xsave extended region",
                offset: 0,
                need: required,
                have: len,
            });
        }
        let mut copy = budget.vec::<u8>(len)?;
        copy.extend_from_slice(bytes);
        Ok(Self {
            bytes: copy,
            xstate_bv,
            xcomp_bv,
            placed,
            // `required <= len`, so it fits.
            required: usize::try_from(required).unwrap_or(bytes.len()),
        })
    }

    /// The whole area, unchanged.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Components that are not in their initial state.
    #[must_use]
    pub fn xstate_bv(&self) -> u64 {
        self.xstate_bv
    }

    /// The raw `XCOMP_BV`, format bit included.
    #[must_use]
    pub fn xcomp_bv(&self) -> u64 {
        self.xcomp_bv
    }

    /// Standard or compacted.
    #[must_use]
    pub fn format(&self) -> Format {
        if self.xcomp_bv & COMPACTED == 0 {
            Format::Standard
        } else {
            Format::Compacted
        }
    }

    /// The smallest length this header allows.
    #[must_use]
    pub fn required_len(&self) -> usize {
        self.required
    }

    /// The extended components that have room in the area, by component number.
    #[must_use]
    pub fn placed(&self) -> &[Placed] {
        &self.placed
    }

    /// The bytes of extended component `index` (2 and up).
    #[must_use]
    pub fn component_bytes(&self, index: u8) -> Option<&[u8]> {
        let p = self.placed.iter().find(|p| p.index == index)?;
        self.bytes.get(p.offset..p.offset + p.len)
    }

    fn field<const N: usize>(&self, offset: usize) -> [u8; N] {
        let mut out = [0; N];
        // Only called with offsets inside the legacy region, which `parse` required.
        out.copy_from_slice(&self.bytes[offset..offset + N]);
        out
    }

    /// x87 control word.
    #[must_use]
    pub fn fcw(&self) -> u16 {
        u16::from_le_bytes(self.field(0))
    }

    /// x87 status word.
    #[must_use]
    pub fn fsw(&self) -> u16 {
        u16::from_le_bytes(self.field(2))
    }

    /// Abridged x87 tag word: bit `j` set if `STj` is not empty.
    #[must_use]
    pub fn ftw(&self) -> u8 {
        self.field::<1>(4)[0]
    }

    /// x87 opcode.
    #[must_use]
    pub fn fop(&self) -> u16 {
        u16::from_le_bytes(self.field(6))
    }

    /// Bytes 15:8, the x87 instruction pointer (its split into offset and selector depends on `REX.W`).
    #[must_use]
    pub fn fip(&self) -> u64 {
        u64::from_le_bytes(self.field(8))
    }

    /// Bytes 23:16, the x87 data pointer.
    #[must_use]
    pub fn fdp(&self) -> u64 {
        u64::from_le_bytes(self.field(16))
    }

    /// `MXCSR`.
    #[must_use]
    pub fn mxcsr(&self) -> u32 {
        u32::from_le_bytes(self.field(24))
    }

    /// `MXCSR_MASK`.
    #[must_use]
    pub fn mxcsr_mask(&self) -> u32 {
        u32::from_le_bytes(self.field(28))
    }

    /// The 16-byte slot of `STj`/`MMj`, `j` below 8.
    #[must_use]
    pub fn st(&self, j: usize) -> Option<[u8; 16]> {
        (j < 8).then(|| self.field(32 + 16 * j))
    }

    /// `XMMj`, `j` below 16.
    #[must_use]
    pub fn xmm(&self, j: usize) -> Option<[u8; 16]> {
        (j < 16).then(|| self.field(160 + 16 * j))
    }
}
