//! x86 guest-virtual to guest-physical translation.
//!
//! The entry layouts and rules were checked against two vendor manuals, both read through `primarysource`:
//!
//! - Intel SDM, document 325462 (`sdm`), volume 3A chapter 5: §5.1.1 (modes, canonical widths), §5.1.3 (CR0.WP,
//!   CR4.PSE, EFER.NXE), §5.1.4 (CPUID gating), §5.3 (32-bit paging, PSE-36, tables 5-3 to 5-6), §5.4.1 and §5.4.2
//!   (PAE, tables 5-7 to 5-11), §5.5.4 (4-level and 5-level, tables 5-14 to 5-20), §5.6.1 (access rights), §5.7
//!   (page faults).
//! - AMD64 APM volume 2, publication 24593 rev. 3.46 (`apm-2`): §5.2.1 to §5.2.3 (legacy modes), §5.3.1 to §5.3.5
//!   (long mode, figures 5-19 to 5-34), §5.4.1 (entry fields), §5.5.3 (PAE PDPEs), §5.6 and §5.8 (protection).
//!
//! The manuals differ in two places the walk can see, selected by [`Vendor`]:
//!
//! - AMD requires bit 8 of a PML4E or PML5E to be zero (`apm-2` §5.3.3, figures 5-19 and 5-20); Intel ignores it
//!   (`sdm` §5.5.4, tables 5-14 and 5-15).
//! - A PAE PDPTE with a reserved bit: Intel loads all four PDPTEs when CR3 is written and that load fails with
//!   `#GP` (`sdm` §5.4.1); current AMD processors check the entry at the point of use and raise `#PF` (`apm-2`
//!   §5.5.3).
//!
//! Not modelled: SMEP, SMAP, protection keys, shadow stacks, HLAT, linear-address masking, upper-address ignore,
//! accessed/dirty updates, and a processor without PAT (which would reserve the PAT bit). A processor without
//! PSE-36 behaves as `max_phys_bits` 32 does for 32-bit paging. PAE PDPTEs are read from memory, not from the
//! registers the processor loaded them into.

use std::fmt;

use machinekit_core::{Cursor, Error, Limits};

use crate::GuestMemory;

/// The paging mode, as the caller derived it from CR0, CR4 and EFER.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagingMode {
    /// 32-bit paging; `pse` is CR4.PSE, which enables 4 MiB pages.
    Bits32 {
        /// CR4.PSE.
        pse: bool,
    },
    /// PAE paging.
    Pae,
    /// 4-level long mode.
    Long4,
    /// 5-level long mode.
    Long5,
}

/// Whose rules apply where the two manuals differ. See the module documentation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Vendor {
    /// Intel 64.
    #[default]
    Intel,
    /// AMD64.
    Amd,
}

/// The processor state a walk depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paging {
    /// Paging mode.
    pub mode: PagingMode,
    /// The CR3 value, flag bits included. Only the table address is used: bits 31:12 for 32-bit paging, 31:5
    /// for PAE, `max_phys_bits - 1`:12 in long mode (`sdm` §5.3, §5.4.1, §5.5.4).
    pub cr3: u64,
    /// MAXPHYADDR, 32 to 52.
    pub max_phys_bits: u8,
    /// EFER.NXE. Ignored for 32-bit paging.
    pub nxe: bool,
    /// CR0.WP.
    pub wp: bool,
    /// CPUID reports 1 GiB pages. Without them PS is reserved in a PDPTE (`sdm` §5.5.4).
    pub gbyte_pages: bool,
    /// The processor vendor.
    pub vendor: Vendor,
}

/// The access to check. The default is a supervisor read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Access {
    /// A write.
    pub write: bool,
    /// From user mode.
    pub user: bool,
    /// An instruction fetch.
    pub execute: bool,
}

/// A level of the paging hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Page-map level 5.
    Pml5,
    /// Page-map level 4.
    Pml4,
    /// Page-directory-pointer table.
    Pdpt,
    /// Page directory.
    Pd,
    /// Page table.
    Pt,
}

impl Level {
    /// Lowest address bit this level indexes.
    fn shift(self, narrow: bool) -> u32 {
        match self {
            Self::Pml5 => 48,
            Self::Pml4 => 39,
            Self::Pdpt => 30,
            Self::Pd if narrow => 22,
            Self::Pd => 21,
            Self::Pt => 12,
        }
    }
}

/// Why the processor would fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultReason {
    /// The present bit is clear.
    NotPresent,
    /// A reserved bit is set.
    ReservedBit,
    /// A user access to a supervisor page.
    Supervisor,
    /// A write to a read-only page.
    ReadOnly,
    /// A fetch from a no-execute page.
    NoExecute,
}

/// A page fault, attributed to the first entry that causes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageFault {
    /// The level of that entry.
    pub level: Level,
    /// Why.
    pub reason: FaultReason,
}

/// Why there is no translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslateError {
    /// The guest would take a page fault.
    Fault(PageFault),
    /// The source does not hold the table entry, so the answer is unknown.
    TableUnreadable {
        /// The level of the entry.
        level: Level,
        /// Its address.
        gpa: u64,
    },
    /// Intel PAE only: a present PDPTE has a reserved bit set, so loading CR3 raises `#GP` and there is no walk
    /// (`sdm` §5.4.1).
    BadPdpte {
        /// Which of the four.
        index: u8,
        /// Its value.
        entry: u64,
    },
    /// The address is not canonical, or does not fit a 32-bit mode.
    BadAddress(u64),
    /// Bad paging state, or a limit.
    Input(Error),
}

impl fmt::Display for TranslateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fault(p) => write!(f, "page fault at {:?}: {:?}", p.level, p.reason),
            Self::TableUnreadable { level, gpa } => {
                write!(f, "{level:?} entry at {gpa:#x} is not in the memory source")
            }
            Self::BadPdpte { index, entry } => {
                write!(
                    f,
                    "PDPTE {index} ({entry:#x}) has a reserved bit: loading CR3 faults"
                )
            }
            Self::BadAddress(gva) => write!(f, "address {gva:#x} is not valid in this mode"),
            Self::Input(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for TranslateError {}

impl From<Error> for TranslateError {
    fn from(e: Error) -> Self {
        Self::Input(e)
    }
}

/// One entry the walk visited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// Its level.
    pub level: Level,
    /// Its guest-physical address.
    pub entry_gpa: u64,
    /// Its value.
    pub entry: u64,
}

/// A successful translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapping {
    /// The guest-physical address. The source need not hold it.
    pub gpa: u64,
    /// 4 KiB, 2 MiB, 4 MiB or 1 GiB.
    pub page_size: u64,
    /// Writable at every level.
    pub writable: bool,
    /// User-accessible at every level.
    pub user: bool,
    /// Not marked no-execute at any level.
    pub executable: bool,
    /// The entries visited, top first. A recursive map repeats a table.
    pub steps: Vec<Step>,
}

const PRESENT: u64 = 1;
const WRITE: u64 = 1 << 1;
const USER: u64 = 1 << 2;
const LARGE: u64 = 1 << 7;
const NX: u64 = 1 << 63;
/// Bit 8 of an AMD PML4E or PML5E, must be zero.
const AMD_PML_MBZ: u64 = 1 << 8;

/// Bits `lo..hi`.
const fn bits(lo: u32, hi: u32) -> u64 {
    if lo >= hi {
        0
    } else {
        (u64::MAX >> (64 - (hi - lo))) << lo
    }
}

/// Translates `gva` (`sdm` §5.3, §5.4.2, §5.5.4; `apm-2` §5.2, §5.3).
///
/// The walk visits one entry per level (Intel PAE also checks the four PDPTEs first), so it ends even on a self-referencing
/// table; `limits.max_depth` bounds the number of levels.
///
/// # Errors
///
/// See [`TranslateError`].
pub fn translate<M: GuestMemory + ?Sized>(
    mem: &M,
    paging: &Paging,
    gva: u64,
    access: Access,
    limits: &Limits,
) -> Result<Mapping, TranslateError> {
    translate_traced(mem, paging, gva, access, limits, &mut Vec::new())
}

/// [`translate`], also appending each entry it reads on the walk to `trace`, so that a caller can show how far a
/// failed walk got. The Intel PAE load of the four PDPTEs is not traced.
///
/// # Errors
///
/// See [`TranslateError`].
pub fn translate_traced<M: GuestMemory + ?Sized>(
    mem: &M,
    paging: &Paging,
    gva: u64,
    access: Access,
    limits: &Limits,
    trace: &mut Vec<Step>,
) -> Result<Mapping, TranslateError> {
    use Level::{Pd, Pdpt, Pt};

    let (levels, m) = check_input(paging, gva, limits)?;
    let narrow = matches!(paging.mode, PagingMode::Bits32 { .. });
    let mut table = match paging.mode {
        PagingMode::Bits32 { .. } => paging.cr3 & bits(12, 32),
        PagingMode::Pae => paging.cr3 & bits(5, 32),
        PagingMode::Long4 | PagingMode::Long5 => paging.cr3 & bits(12, m),
    };
    if paging.mode == PagingMode::Pae && paging.vendor == Vendor::Intel {
        check_pdptes(mem, paging, table, m)?;
    }
    let mut steps = Vec::with_capacity(levels.len());
    let (mut writable, mut user, mut executable) = (true, true, true);
    let mut denied = None;

    for &level in levels {
        let shift = level.shift(narrow);
        let pae_pdpt = paging.mode == PagingMode::Pae && level == Pdpt;
        let (width, index) = if narrow {
            (4, (gva >> shift) & 0x3FF)
        } else if pae_pdpt {
            (8, (gva >> shift) & 3)
        } else {
            (8, (gva >> shift) & 0x1FF)
        };
        let entry_gpa = table + index * width;
        let entry = read_entry(mem, level, entry_gpa, narrow)?;
        let step = Step {
            level,
            entry_gpa,
            entry,
        };
        steps.push(step);
        trace.push(step);
        let fault = |reason| TranslateError::Fault(PageFault { level, reason });
        if entry & PRESENT == 0 {
            return Err(fault(FaultReason::NotPresent));
        }

        let large = entry & LARGE != 0
            && match paging.mode {
                PagingMode::Bits32 { pse } => pse && level == Pd,
                PagingMode::Pae => level == Pd,
                PagingMode::Long4 | PagingMode::Long5 => matches!(level, Pdpt | Pd),
            };
        let leaf = large || level == Pt;

        let reserved = reserved_bits(paging, level, large, m);
        if entry & reserved != 0 {
            return Err(fault(FaultReason::ReservedBit));
        }

        // A PAE PDPTE carries no permission bits (`sdm` §5.6.1). Elsewhere U/S and R/W must be set at every
        // level and XD clear at every level (`sdm` §5.6.1; `apm-2` §5.6, §5.8).
        if !pae_pdpt {
            let no_exec = !narrow && entry & NX != 0;
            writable &= entry & WRITE != 0;
            user &= entry & USER != 0;
            executable &= !no_exec;
            // Kept until the walk ends: a missing lower entry takes precedence over a permission.
            let reason = if access.user && entry & USER == 0 {
                Some(FaultReason::Supervisor)
            } else if access.write && entry & WRITE == 0 && (access.user || paging.wp) {
                Some(FaultReason::ReadOnly)
            } else if access.execute && no_exec {
                Some(FaultReason::NoExecute)
            } else {
                None
            };
            denied = denied.or(reason.map(|reason| PageFault { level, reason }));
        }

        if leaf {
            if let Some(p) = denied {
                return Err(TranslateError::Fault(p));
            }
            return Ok(Mapping {
                gpa: page_base(entry, shift, narrow, large, m) | (gva & bits(0, shift)),
                page_size: 1 << shift,
                writable,
                user,
                executable,
                steps,
            });
        }
        table = if narrow {
            entry & bits(12, 32)
        } else {
            entry & bits(12, m)
        };
    }
    unreachable!("the last level is always a leaf")
}

/// The load of the four PDPTE registers that Intel does when CR3 is written (`sdm` §5.4.1, table 5-8).
fn check_pdptes<M: GuestMemory + ?Sized>(
    mem: &M,
    paging: &Paging,
    table: u64,
    m: u32,
) -> Result<(), TranslateError> {
    let reserved = reserved_bits(paging, Level::Pdpt, false, m);
    for index in 0..4_u8 {
        let entry = read_entry(mem, Level::Pdpt, table + u64::from(index) * 8, false)?;
        if entry & PRESENT != 0 && entry & reserved != 0 {
            return Err(TranslateError::BadPdpte { index, entry });
        }
    }
    Ok(())
}

/// Checks the paging state and the address, and picks the levels and MAXPHYADDR.
fn check_input(
    paging: &Paging,
    gva: u64,
    limits: &Limits,
) -> Result<(&'static [Level], u32), TranslateError> {
    use Level::{Pd, Pdpt, Pml4, Pml5, Pt};

    let m = u32::from(paging.max_phys_bits);
    if !(32..=52).contains(&m) {
        return Err(Error::Invalid {
            field: "max_phys_bits",
            offset: 0,
            reason: "outside 32 to 52",
        }
        .into());
    }
    let (levels, va_bits): (&[Level], u32) = match paging.mode {
        PagingMode::Bits32 { .. } => (&[Pd, Pt], 32),
        PagingMode::Pae => (&[Pdpt, Pd, Pt], 32),
        PagingMode::Long4 => (&[Pml4, Pdpt, Pd, Pt], 48),
        PagingMode::Long5 => (&[Pml5, Pml4, Pdpt, Pd, Pt], 57),
    };
    if levels.len() as u64 > u64::from(limits.max_depth) {
        return Err(Error::Limit {
            limit: "max_depth",
            value: levels.len() as u64,
            max: limits.max_depth.into(),
        }
        .into());
    }
    let valid = if va_bits == 32 {
        gva >> 32 == 0
    } else {
        // Canonical: bits 63:47 (4-level) or 63:56 (5-level) are all equal (`sdm` §5.1.1; `apm-2` §5.3.1).
        let high = gva >> (va_bits - 1);
        high == 0 || high == u64::MAX >> (va_bits - 1)
    };
    if !valid {
        return Err(TranslateError::BadAddress(gva));
    }
    Ok((levels, m))
}

/// The bits that must be clear in a present entry at `level`: `sdm` §5.3 (32-bit), §5.4.1 and §5.4.2 (PAE), §5.5.4
/// (long mode); `apm-2` §5.2.2, §5.3 (figures), §5.4.1.
fn reserved_bits(paging: &Paging, level: Level, large: bool, m: u32) -> u64 {
    use Level::{Pdpt, Pml4, Pml5};

    let narrow = matches!(paging.mode, PagingMode::Bits32 { .. });
    let pae_pdpt = paging.mode == PagingMode::Pae && level == Pdpt;
    let shift = level.shift(narrow);
    let mut reserved = 0;
    if !narrow {
        let top = if paging.mode == PagingMode::Pae {
            63
        } else {
            52
        };
        reserved = bits(m, top);
        if pae_pdpt {
            reserved |= bits(1, 3) | bits(5, 9) | NX;
        } else {
            if !paging.nxe {
                reserved |= NX;
            }
            if matches!(level, Pml5 | Pml4) {
                reserved |= LARGE;
                if paging.vendor == Vendor::Amd {
                    reserved |= AMD_PML_MBZ;
                }
            }
            if level == Pdpt && !paging.gbyte_pages {
                reserved |= LARGE;
            }
            if large {
                // Bit 12 is PAT; the rest below the page boundary must be clear.
                reserved |= bits(13, shift);
            }
        }
    } else if large {
        // PSE-36: bits 13..21 hold address bits 32..40, as far as MAXPHYADDR reaches.
        reserved = bits(13 + m.min(40) - 32, 22);
    }
    reserved
}

/// The address of the page a leaf entry maps. A PSE-36 page takes address bits 39:32 from entry bits 20:13
/// (`sdm` §5.3, table 5-4).
const fn page_base(entry: u64, shift: u32, narrow: bool, large: bool, m: u32) -> u64 {
    if narrow && large {
        (entry & bits(22, 32)) | ((entry & bits(13, 21)) << 19)
    } else if narrow {
        entry & bits(12, 32)
    } else {
        entry & bits(shift, m)
    }
}

fn read_entry<M: GuestMemory + ?Sized>(
    mem: &M,
    level: Level,
    gpa: u64,
    narrow: bool,
) -> Result<u64, TranslateError> {
    let mut raw = [0; 8];
    let raw = &mut raw[..if narrow { 4 } else { 8 }];
    if !mem.read(gpa, raw)?.is_empty() {
        return Err(TranslateError::TableUnreadable { level, gpa });
    }
    let mut c = Cursor::new(raw, gpa);
    Ok(if narrow {
        c.u32("page-table entry")?.into()
    } else {
        c.u64("page-table entry")?
    })
}

#[cfg(test)]
mod tests;
