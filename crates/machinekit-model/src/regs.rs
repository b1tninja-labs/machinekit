//! The x86-64 register file of one virtual processor, as values.
//!
//! Sources, read through `primarysource` (`sdm` is Intel SDM 325462, `apm-2` is AMD APM volume 2, publication 24593):
//!
//! - Control registers and `CR8`: `sdm` §vol3.2.5. System flags of `RFLAGS`: `sdm` §vol3.2.3.
//! - Memory-management registers `GDTR`, `LDTR`, `IDTR`, `TR`: `sdm` §vol3.2.4.
//! - Segment registers with their hidden part, and the access-rights word: `sdm` §vol3.27.4.1.
//! - The 12-bit attribute form of the AMD VMCB: `apm-2` §vol2.15.5.1.
//! - Debug registers `DR6` and `DR7`: `sdm` §vol3.20.2.3 and §vol3.20.2.4.
//! - `EFER`: `apm-2` §vol2.3.1.7, `sdm` `§vol4.msr.IA32_EFER`.

/// The general-purpose registers, numbered as the instruction encoding numbers them.
///
/// The order is the one the WHP register names use (`docs/notes-whp-state.md` §1, read as a local copy).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gpr {
    /// `RAX`.
    Rax,
    /// `RCX`.
    Rcx,
    /// `RDX`.
    Rdx,
    /// `RBX`.
    Rbx,
    /// `RSP`.
    Rsp,
    /// `RBP`.
    Rbp,
    /// `RSI`.
    Rsi,
    /// `RDI`.
    Rdi,
    /// `R8`.
    R8,
    /// `R9`.
    R9,
    /// `R10`.
    R10,
    /// `R11`.
    R11,
    /// `R12`.
    R12,
    /// `R13`.
    R13,
    /// `R14`.
    R14,
    /// `R15`.
    R15,
}

impl Gpr {
    /// All sixteen, in encoding order.
    pub const ALL: [Gpr; 16] = [
        Gpr::Rax,
        Gpr::Rcx,
        Gpr::Rdx,
        Gpr::Rbx,
        Gpr::Rsp,
        Gpr::Rbp,
        Gpr::Rsi,
        Gpr::Rdi,
        Gpr::R8,
        Gpr::R9,
        Gpr::R10,
        Gpr::R11,
        Gpr::R12,
        Gpr::R13,
        Gpr::R14,
        Gpr::R15,
    ];
}

/// Bits of `CR0`.
pub mod cr0 {
    /// Protection enable.
    pub const PE: u64 = 1 << 0;
    /// Monitor coprocessor.
    pub const MP: u64 = 1 << 1;
    /// Emulation.
    pub const EM: u64 = 1 << 2;
    /// Task switched.
    pub const TS: u64 = 1 << 3;
    /// Extension type.
    pub const ET: u64 = 1 << 4;
    /// Numeric error.
    pub const NE: u64 = 1 << 5;
    /// Write protect.
    pub const WP: u64 = 1 << 16;
    /// Alignment mask.
    pub const AM: u64 = 1 << 18;
    /// Not write-through.
    pub const NW: u64 = 1 << 29;
    /// Cache disable.
    pub const CD: u64 = 1 << 30;
    /// Paging.
    pub const PG: u64 = 1 << 31;
    /// Every bit named above.
    pub const DEFINED: u64 = PE | MP | EM | TS | ET | NE | WP | AM | NW | CD | PG;
}

/// Bits of `CR4`.
pub mod cr4 {
    /// Physical address extension.
    pub const PAE: u64 = 1 << 5;
    /// 57-bit linear addresses.
    pub const LA57: u64 = 1 << 12;
    /// Process-context identifiers.
    pub const PCIDE: u64 = 1 << 17;
    /// Control-flow enforcement.
    pub const CET: u64 = 1 << 23;
    /// Flexible return and event delivery.
    pub const FRED: u64 = 1 << 32;
    /// Bits 0 to 14, 16 to 25, 27, 28 and 32: every bit `sdm` §vol3.2.5 names.
    pub const DEFINED: u64 = 0x7FFF | 0x03FF_0000 | (1 << 27) | (1 << 28) | FRED;
}

/// Bits of `RFLAGS`.
pub mod rflags {
    /// Bit 1 reads as one.
    pub const FIXED_ONE: u64 = 1 << 1;
    /// Interrupt enable.
    pub const IF: u64 = 1 << 9;
    /// Virtual-8086 mode.
    pub const VM: u64 = 1 << 17;
    /// Bits 3, 5, 15 and 63:22 (`sdm` §vol3.29.3.1.4).
    pub const RESERVED_ZERO: u64 = (1 << 3) | (1 << 5) | (1 << 15) | !0x3F_FFFF;
}

/// Bits of `EFER`.
pub mod efer {
    /// `SYSCALL` enable.
    pub const SCE: u64 = 1 << 0;
    /// Long mode enable.
    pub const LME: u64 = 1 << 8;
    /// Long mode active.
    pub const LMA: u64 = 1 << 10;
    /// No-execute enable.
    pub const NXE: u64 = 1 << 11;
    /// Bits `apm-2` §vol2.3.1.7 defines; Intel defines only `SCE`, `LME`, `LMA` and `NXE`.
    pub const DEFINED: u64 = SCE
        | LME
        | LMA
        | NXE
        | (1 << 12)
        | (1 << 13)
        | (1 << 14)
        | (1 << 15)
        | (1 << 17)
        | (1 << 18)
        | (1 << 20)
        | (1 << 21)
        | (1 << 24);
    /// Bits 7:1, which AMD reads as zero rather than requiring zero.
    pub const READ_AS_ZERO: u64 = 0xFE;
}

/// The attributes of a segment register's hidden part.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // one field per descriptor flag
pub struct SegmentAttributes {
    /// The 4-bit descriptor type.
    pub kind: u8,
    /// `S`: set for code or data, clear for a system segment.
    pub code_or_data: bool,
    /// Descriptor privilege level.
    pub dpl: u8,
    /// `P`.
    pub present: bool,
    /// Available to software.
    pub avl: bool,
    /// `L`: 64-bit code (meaningful for `CS`).
    pub long: bool,
    /// `D/B`: default operation size.
    pub db: bool,
    /// `G`: the descriptor limit was in 4 KiB units.
    pub granularity: bool,
    /// The VMX "segment unusable" bit; formats without it use `present` for a null segment.
    pub unusable: bool,
}

impl SegmentAttributes {
    /// Decode the VMX access-rights word (`sdm` §vol3.27.4.1). Reserved bits are dropped.
    #[must_use]
    pub fn from_vmx(word: u32) -> Self {
        Self {
            kind: (word & 0xF) as u8,
            code_or_data: word & (1 << 4) != 0,
            dpl: ((word >> 5) & 3) as u8,
            present: word & (1 << 7) != 0,
            avl: word & (1 << 12) != 0,
            long: word & (1 << 13) != 0,
            db: word & (1 << 14) != 0,
            granularity: word & (1 << 15) != 0,
            unusable: word & (1 << 16) != 0,
        }
    }

    /// Encode the VMX access-rights word.
    #[must_use]
    pub fn to_vmx(self) -> u32 {
        u32::from(self.kind & 0xF)
            | u32::from(self.code_or_data) << 4
            | u32::from(self.dpl & 3) << 5
            | u32::from(self.present) << 7
            | u32::from(self.avl) << 12
            | u32::from(self.long) << 13
            | u32::from(self.db) << 14
            | u32::from(self.granularity) << 15
            | u32::from(self.unusable) << 16
    }

    /// Decode the 12-bit VMCB form: descriptor bits 47:40 then 55:52 (`apm-2` §vol2.15.5.1).
    #[must_use]
    pub fn from_vmcb(word: u16) -> Self {
        let word = u32::from(word);
        Self::from_vmx((word & 0xFF) | ((word & 0xF00) << 4))
    }

    /// Encode the 12-bit VMCB form. `unusable` has no bit there.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)] // masked to 12 bits
    pub fn to_vmcb(self) -> u16 {
        let word = self.to_vmx();
        ((word & 0xFF) | ((word >> 4) & 0xF00)) as u16
    }
}

/// A segment register: the visible selector and the hidden base, limit and attributes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Segment {
    /// The visible selector.
    pub selector: u16,
    /// Linear base address.
    pub base: u64,
    /// In bytes, with granularity already applied.
    pub limit: u32,
    /// Type and flags of the hidden part.
    pub attributes: SegmentAttributes,
}

impl Segment {
    /// The requested privilege level in the selector.
    #[must_use]
    pub fn rpl(self) -> u8 {
        (self.selector & 3) as u8
    }

    /// The table indicator of the selector: set means the LDT.
    #[must_use]
    pub fn table_indicator(self) -> bool {
        self.selector & 4 != 0
    }
}

/// `GDTR` or `IDTR`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableRegister {
    /// Linear base address.
    pub base: u64,
    /// Table limit in bytes.
    pub limit: u16,
}

/// The register file of one virtual processor.
///
/// `Default` is all zeros, which is not a state a processor can be in; [`crate::validate::x64`] says why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registers {
    /// Indexed by [`Gpr`].
    pub gpr: [u64; 16],
    /// Instruction pointer.
    pub rip: u64,
    /// Flags.
    pub rflags: u64,
    /// `ES`.
    pub es: Segment,
    /// `CS`.
    pub cs: Segment,
    /// `SS`.
    pub ss: Segment,
    /// `DS`.
    pub ds: Segment,
    /// `FS`.
    pub fs: Segment,
    /// `GS`.
    pub gs: Segment,
    /// `LDTR`.
    pub ldtr: Segment,
    /// `TR`.
    pub tr: Segment,
    /// `GDTR`.
    pub gdtr: TableRegister,
    /// `IDTR`.
    pub idtr: TableRegister,
    /// `CR0`.
    pub cr0: u64,
    /// `CR2`, the page-fault address.
    pub cr2: u64,
    /// `CR3`.
    pub cr3: u64,
    /// `CR4`.
    pub cr4: u64,
    /// The task-priority class, bits 3:0.
    pub cr8: u64,
    /// `DR0` to `DR3`.
    pub dr: [u64; 4],
    /// Debug status.
    pub dr6: u64,
    /// Debug control.
    pub dr7: u64,
    /// `EFER`.
    pub efer: u64,
}

impl Registers {
    /// A general-purpose register.
    #[must_use]
    pub fn gpr(&self, register: Gpr) -> u64 {
        self.gpr[register as usize]
    }

    /// Set a general-purpose register.
    pub fn set_gpr(&mut self, register: Gpr, value: u64) {
        self.gpr[register as usize] = value;
    }

    /// Long mode is active (`EFER.LMA`).
    #[must_use]
    pub fn long_mode(&self) -> bool {
        self.efer & efer::LMA != 0
    }

    /// The processor runs 64-bit code: long mode with `CS.L`.
    #[must_use]
    pub fn in_64_bit_code(&self) -> bool {
        self.long_mode() && self.cs.attributes.long
    }
}
