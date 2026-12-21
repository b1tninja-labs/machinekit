//! x64 `WHV_REGISTER_NAME` codes.
//!
//! Transcribed from a local copy of the Microsoft Learn page
//! `whp-whvvirtualprocessordatatypes.md` (`docs/notes-whp-state.md` section 1; anchor tag L).
//! The page gives no per-register value width or access rule, so neither is recorded.

use RegisterGroup::{
    Apic, Control, DebugRegister, EventInterrupt, ExtendedControl, FpVector, GeneralPurpose,
    HypervisorDefined, Msr, MsrCet, MsrFeature, MsrMtrr, MsrNestedSvm, MsrNestedVmx, NestedState,
    Segment, Synic, Table, VirtualControl,
};

/// The group a register name belongs to, as the notes group them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum RegisterGroup {
    GeneralPurpose,
    Segment,
    Table,
    Control,
    DebugRegister,
    ExtendedControl,
    VirtualControl,
    FpVector,
    Msr,
    MsrMtrr,
    MsrCet,
    MsrFeature,
    MsrNestedVmx,
    MsrNestedSvm,
    Apic,
    Synic,
    HypervisorDefined,
    NestedState,
    EventInterrupt,
}

/// One row of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegisterInfo {
    /// The enumerator value.
    pub code: u32,
    /// The enumerator name; the first one the page lists for the code.
    pub name: &'static str,
    /// A second name for the same code.
    pub alias: Option<&'static str>,
    /// The group.
    pub group: RegisterGroup,
}

/// A register code, known or not. An unknown code is carried unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegisterName(pub u32);

impl RegisterName {
    /// The table row, or `None` for a code the page does not list.
    #[must_use]
    pub fn info(self) -> Option<&'static RegisterInfo> {
        REGISTERS
            .binary_search_by_key(&self.0, |row| row.code)
            .ok()
            .map(|index| &REGISTERS[index])
    }

    /// The code for a name or an alias.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        REGISTERS
            .iter()
            .find(|row| row.name == name || row.alias == Some(name))
            .map(|row| Self(row.code))
    }
}

const fn r(
    code: u32,
    name: &'static str,
    alias: Option<&'static str>,
    group: RegisterGroup,
) -> RegisterInfo {
    RegisterInfo {
        code,
        name,
        alias,
        group,
    }
}

/// Every x64 code the page lists, in ascending code order.
pub const REGISTERS: &[RegisterInfo] = &[
    r(0x0000_0000, "WHvX64RegisterRax", None, GeneralPurpose),
    r(0x0000_0001, "WHvX64RegisterRcx", None, GeneralPurpose),
    r(0x0000_0002, "WHvX64RegisterRdx", None, GeneralPurpose),
    r(0x0000_0003, "WHvX64RegisterRbx", None, GeneralPurpose),
    r(0x0000_0004, "WHvX64RegisterRsp", None, GeneralPurpose),
    r(0x0000_0005, "WHvX64RegisterRbp", None, GeneralPurpose),
    r(0x0000_0006, "WHvX64RegisterRsi", None, GeneralPurpose),
    r(0x0000_0007, "WHvX64RegisterRdi", None, GeneralPurpose),
    r(0x0000_0008, "WHvX64RegisterR8", None, GeneralPurpose),
    r(0x0000_0009, "WHvX64RegisterR9", None, GeneralPurpose),
    r(0x0000_000A, "WHvX64RegisterR10", None, GeneralPurpose),
    r(0x0000_000B, "WHvX64RegisterR11", None, GeneralPurpose),
    r(0x0000_000C, "WHvX64RegisterR12", None, GeneralPurpose),
    r(0x0000_000D, "WHvX64RegisterR13", None, GeneralPurpose),
    r(0x0000_000E, "WHvX64RegisterR14", None, GeneralPurpose),
    r(0x0000_000F, "WHvX64RegisterR15", None, GeneralPurpose),
    r(0x0000_0010, "WHvX64RegisterRip", None, GeneralPurpose),
    r(0x0000_0011, "WHvX64RegisterRflags", None, GeneralPurpose),
    r(0x0000_0012, "WHvX64RegisterEs", None, Segment),
    r(0x0000_0013, "WHvX64RegisterCs", None, Segment),
    r(0x0000_0014, "WHvX64RegisterSs", None, Segment),
    r(0x0000_0015, "WHvX64RegisterDs", None, Segment),
    r(0x0000_0016, "WHvX64RegisterFs", None, Segment),
    r(0x0000_0017, "WHvX64RegisterGs", None, Segment),
    r(0x0000_0018, "WHvX64RegisterLdtr", None, Segment),
    r(0x0000_0019, "WHvX64RegisterTr", None, Segment),
    r(0x0000_001A, "WHvX64RegisterIdtr", None, Table),
    r(0x0000_001B, "WHvX64RegisterGdtr", None, Table),
    r(0x0000_001C, "WHvX64RegisterCr0", None, Control),
    r(0x0000_001D, "WHvX64RegisterCr2", None, Control),
    r(0x0000_001E, "WHvX64RegisterCr3", None, Control),
    r(0x0000_001F, "WHvX64RegisterCr4", None, Control),
    r(0x0000_0020, "WHvX64RegisterCr8", None, Control),
    r(0x0000_0021, "WHvX64RegisterDr0", None, DebugRegister),
    r(0x0000_0022, "WHvX64RegisterDr1", None, DebugRegister),
    r(0x0000_0023, "WHvX64RegisterDr2", None, DebugRegister),
    r(0x0000_0024, "WHvX64RegisterDr3", None, DebugRegister),
    r(0x0000_0025, "WHvX64RegisterDr6", None, DebugRegister),
    r(0x0000_0026, "WHvX64RegisterDr7", None, DebugRegister),
    r(0x0000_0027, "WHvX64RegisterXCr0", None, ExtendedControl),
    r(
        0x0000_0028,
        "WHvX64RegisterVirtualCr0",
        None,
        VirtualControl,
    ),
    r(
        0x0000_0029,
        "WHvX64RegisterVirtualCr3",
        None,
        VirtualControl,
    ),
    r(
        0x0000_002A,
        "WHvX64RegisterVirtualCr4",
        None,
        VirtualControl,
    ),
    r(
        0x0000_002B,
        "WHvX64RegisterVirtualCr8",
        None,
        VirtualControl,
    ),
    r(0x0000_1000, "WHvX64RegisterXmm0", None, FpVector),
    r(0x0000_1001, "WHvX64RegisterXmm1", None, FpVector),
    r(0x0000_1002, "WHvX64RegisterXmm2", None, FpVector),
    r(0x0000_1003, "WHvX64RegisterXmm3", None, FpVector),
    r(0x0000_1004, "WHvX64RegisterXmm4", None, FpVector),
    r(0x0000_1005, "WHvX64RegisterXmm5", None, FpVector),
    r(0x0000_1006, "WHvX64RegisterXmm6", None, FpVector),
    r(0x0000_1007, "WHvX64RegisterXmm7", None, FpVector),
    r(0x0000_1008, "WHvX64RegisterXmm8", None, FpVector),
    r(0x0000_1009, "WHvX64RegisterXmm9", None, FpVector),
    r(0x0000_100A, "WHvX64RegisterXmm10", None, FpVector),
    r(0x0000_100B, "WHvX64RegisterXmm11", None, FpVector),
    r(0x0000_100C, "WHvX64RegisterXmm12", None, FpVector),
    r(0x0000_100D, "WHvX64RegisterXmm13", None, FpVector),
    r(0x0000_100E, "WHvX64RegisterXmm14", None, FpVector),
    r(0x0000_100F, "WHvX64RegisterXmm15", None, FpVector),
    r(0x0000_1010, "WHvX64RegisterFpMmx0", None, FpVector),
    r(0x0000_1011, "WHvX64RegisterFpMmx1", None, FpVector),
    r(0x0000_1012, "WHvX64RegisterFpMmx2", None, FpVector),
    r(0x0000_1013, "WHvX64RegisterFpMmx3", None, FpVector),
    r(0x0000_1014, "WHvX64RegisterFpMmx4", None, FpVector),
    r(0x0000_1015, "WHvX64RegisterFpMmx5", None, FpVector),
    r(0x0000_1016, "WHvX64RegisterFpMmx6", None, FpVector),
    r(0x0000_1017, "WHvX64RegisterFpMmx7", None, FpVector),
    r(0x0000_1018, "WHvX64RegisterFpControlStatus", None, FpVector),
    r(
        0x0000_1019,
        "WHvX64RegisterXmmControlStatus",
        None,
        FpVector,
    ),
    r(0x0000_2000, "WHvX64RegisterTsc", None, Msr),
    r(0x0000_2001, "WHvX64RegisterEfer", None, Msr),
    r(0x0000_2002, "WHvX64RegisterKernelGsBase", None, Msr),
    r(0x0000_2003, "WHvX64RegisterApicBase", None, Msr),
    r(0x0000_2004, "WHvX64RegisterPat", None, Msr),
    r(0x0000_2005, "WHvX64RegisterSysenterCs", None, Msr),
    r(0x0000_2006, "WHvX64RegisterSysenterEip", None, Msr),
    r(0x0000_2007, "WHvX64RegisterSysenterEsp", None, Msr),
    r(0x0000_2008, "WHvX64RegisterStar", None, Msr),
    r(0x0000_2009, "WHvX64RegisterLstar", None, Msr),
    r(0x0000_200A, "WHvX64RegisterCstar", None, Msr),
    r(0x0000_200B, "WHvX64RegisterSfmask", None, Msr),
    r(0x0000_200C, "WHvX64RegisterInitialApicId", None, Msr),
    r(0x0000_200D, "WHvX64RegisterMsrMtrrCap", None, MsrMtrr),
    r(0x0000_200E, "WHvX64RegisterMsrMtrrDefType", None, MsrMtrr),
    r(0x0000_2010, "WHvX64RegisterMsrMtrrPhysBase0", None, MsrMtrr),
    r(0x0000_2011, "WHvX64RegisterMsrMtrrPhysBase1", None, MsrMtrr),
    r(0x0000_2012, "WHvX64RegisterMsrMtrrPhysBase2", None, MsrMtrr),
    r(0x0000_2013, "WHvX64RegisterMsrMtrrPhysBase3", None, MsrMtrr),
    r(0x0000_2014, "WHvX64RegisterMsrMtrrPhysBase4", None, MsrMtrr),
    r(0x0000_2015, "WHvX64RegisterMsrMtrrPhysBase5", None, MsrMtrr),
    r(0x0000_2016, "WHvX64RegisterMsrMtrrPhysBase6", None, MsrMtrr),
    r(0x0000_2017, "WHvX64RegisterMsrMtrrPhysBase7", None, MsrMtrr),
    r(0x0000_2018, "WHvX64RegisterMsrMtrrPhysBase8", None, MsrMtrr),
    r(0x0000_2019, "WHvX64RegisterMsrMtrrPhysBase9", None, MsrMtrr),
    r(0x0000_201A, "WHvX64RegisterMsrMtrrPhysBaseA", None, MsrMtrr),
    r(0x0000_201B, "WHvX64RegisterMsrMtrrPhysBaseB", None, MsrMtrr),
    r(0x0000_201C, "WHvX64RegisterMsrMtrrPhysBaseC", None, MsrMtrr),
    r(0x0000_201D, "WHvX64RegisterMsrMtrrPhysBaseD", None, MsrMtrr),
    r(0x0000_201E, "WHvX64RegisterMsrMtrrPhysBaseE", None, MsrMtrr),
    r(0x0000_201F, "WHvX64RegisterMsrMtrrPhysBaseF", None, MsrMtrr),
    r(0x0000_2040, "WHvX64RegisterMsrMtrrPhysMask0", None, MsrMtrr),
    r(0x0000_2041, "WHvX64RegisterMsrMtrrPhysMask1", None, MsrMtrr),
    r(0x0000_2042, "WHvX64RegisterMsrMtrrPhysMask2", None, MsrMtrr),
    r(0x0000_2043, "WHvX64RegisterMsrMtrrPhysMask3", None, MsrMtrr),
    r(0x0000_2044, "WHvX64RegisterMsrMtrrPhysMask4", None, MsrMtrr),
    r(0x0000_2045, "WHvX64RegisterMsrMtrrPhysMask5", None, MsrMtrr),
    r(0x0000_2046, "WHvX64RegisterMsrMtrrPhysMask6", None, MsrMtrr),
    r(0x0000_2047, "WHvX64RegisterMsrMtrrPhysMask7", None, MsrMtrr),
    r(0x0000_2048, "WHvX64RegisterMsrMtrrPhysMask8", None, MsrMtrr),
    r(0x0000_2049, "WHvX64RegisterMsrMtrrPhysMask9", None, MsrMtrr),
    r(0x0000_204A, "WHvX64RegisterMsrMtrrPhysMaskA", None, MsrMtrr),
    r(0x0000_204B, "WHvX64RegisterMsrMtrrPhysMaskB", None, MsrMtrr),
    r(0x0000_204C, "WHvX64RegisterMsrMtrrPhysMaskC", None, MsrMtrr),
    r(0x0000_204D, "WHvX64RegisterMsrMtrrPhysMaskD", None, MsrMtrr),
    r(0x0000_204E, "WHvX64RegisterMsrMtrrPhysMaskE", None, MsrMtrr),
    r(0x0000_204F, "WHvX64RegisterMsrMtrrPhysMaskF", None, MsrMtrr),
    r(
        0x0000_2070,
        "WHvX64RegisterMsrMtrrFix64k00000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2071,
        "WHvX64RegisterMsrMtrrFix16k80000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2072,
        "WHvX64RegisterMsrMtrrFix16kA0000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2073,
        "WHvX64RegisterMsrMtrrFix4kC0000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2074,
        "WHvX64RegisterMsrMtrrFix4kC8000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2075,
        "WHvX64RegisterMsrMtrrFix4kD0000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2076,
        "WHvX64RegisterMsrMtrrFix4kD8000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2077,
        "WHvX64RegisterMsrMtrrFix4kE0000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2078,
        "WHvX64RegisterMsrMtrrFix4kE8000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_2079,
        "WHvX64RegisterMsrMtrrFix4kF0000",
        None,
        MsrMtrr,
    ),
    r(
        0x0000_207A,
        "WHvX64RegisterMsrMtrrFix4kF8000",
        None,
        MsrMtrr,
    ),
    r(0x0000_207B, "WHvX64RegisterTscAux", None, Msr),
    r(0x0000_207C, "WHvX64RegisterBndcfgs", None, Msr),
    r(0x0000_207E, "WHvX64RegisterMCount", None, Msr),
    r(0x0000_207F, "WHvX64RegisterACount", None, Msr),
    r(0x0000_2084, "WHvX64RegisterSpecCtrl", None, Msr),
    r(0x0000_2085, "WHvX64RegisterPredCmd", None, Msr),
    r(0x0000_2087, "WHvX64RegisterTscVirtualOffset", None, Msr),
    r(0x0000_2088, "WHvX64RegisterTsxCtrl", None, Msr),
    r(0x0000_208B, "WHvX64RegisterXss", None, Msr),
    r(0x0000_208C, "WHvX64RegisterUCet", None, MsrCet),
    r(0x0000_208D, "WHvX64RegisterSCet", None, MsrCet),
    r(0x0000_208E, "WHvX64RegisterSsp", None, MsrCet),
    r(0x0000_208F, "WHvX64RegisterPl0Ssp", None, MsrCet),
    r(0x0000_2090, "WHvX64RegisterPl1Ssp", None, MsrCet),
    r(0x0000_2091, "WHvX64RegisterPl2Ssp", None, MsrCet),
    r(0x0000_2092, "WHvX64RegisterPl3Ssp", None, MsrCet),
    r(
        0x0000_2093,
        "WHvX64RegisterInterruptSspTableAddr",
        None,
        MsrCet,
    ),
    r(0x0000_2095, "WHvX64RegisterTscDeadline", None, Msr),
    r(0x0000_2096, "WHvX64RegisterTscAdjust", None, Msr),
    r(0x0000_2098, "WHvX64RegisterUmwaitControl", None, Msr),
    r(0x0000_2099, "WHvX64RegisterXfd", None, Msr),
    r(0x0000_209A, "WHvX64RegisterXfdErr", None, Msr),
    r(
        0x0000_20A0,
        "WHvX64RegisterMsrIa32MiscEnable",
        None,
        MsrFeature,
    ),
    r(
        0x0000_20A1,
        "WHvX64RegisterIa32FeatureControl",
        None,
        MsrFeature,
    ),
    r(
        0x0000_20A2,
        "WHvX64RegisterIa32VmxBasic",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20A3,
        "WHvX64RegisterIa32VmxPinbasedCtls",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20A4,
        "WHvX64RegisterIa32VmxProcbasedCtls",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20A5,
        "WHvX64RegisterIa32VmxExitCtls",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20A6,
        "WHvX64RegisterIa32VmxEntryCtls",
        None,
        MsrNestedVmx,
    ),
    r(0x0000_20A7, "WHvX64RegisterIa32VmxMisc", None, MsrNestedVmx),
    r(
        0x0000_20A8,
        "WHvX64RegisterIa32VmxCr0Fixed0",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20A9,
        "WHvX64RegisterIa32VmxCr0Fixed1",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20AA,
        "WHvX64RegisterIa32VmxCr4Fixed0",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20AB,
        "WHvX64RegisterIa32VmxCr4Fixed1",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20AC,
        "WHvX64RegisterIa32VmxVmcsEnum",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20AD,
        "WHvX64RegisterIa32VmxProcbasedCtls2",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20AE,
        "WHvX64RegisterIa32VmxEptVpidCap",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20AF,
        "WHvX64RegisterIa32VmxTruePinbasedCtls",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20B0,
        "WHvX64RegisterIa32VmxTrueProcbasedCtls",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20B1,
        "WHvX64RegisterIa32VmxTrueExitCtls",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20B2,
        "WHvX64RegisterIa32VmxTrueEntryCtls",
        None,
        MsrNestedVmx,
    ),
    r(
        0x0000_20B3,
        "WHvX64RegisterAmdVmHsavePa",
        None,
        MsrNestedSvm,
    ),
    r(0x0000_20B4, "WHvX64RegisterAmdVmCr", None, MsrNestedSvm),
    r(0x0000_3002, "WHvX64RegisterApicId", None, Apic),
    r(0x0000_3003, "WHvX64RegisterApicVersion", None, Apic),
    r(0x0000_3008, "WHvX64RegisterApicTpr", None, Apic),
    r(0x0000_300A, "WHvX64RegisterApicPpr", None, Apic),
    r(0x0000_300B, "WHvX64RegisterApicEoi", None, Apic),
    r(0x0000_300D, "WHvX64RegisterApicLdr", None, Apic),
    r(0x0000_300F, "WHvX64RegisterApicSpurious", None, Apic),
    r(0x0000_3010, "WHvX64RegisterApicIsr0", None, Apic),
    r(0x0000_3011, "WHvX64RegisterApicIsr1", None, Apic),
    r(0x0000_3012, "WHvX64RegisterApicIsr2", None, Apic),
    r(0x0000_3013, "WHvX64RegisterApicIsr3", None, Apic),
    r(0x0000_3014, "WHvX64RegisterApicIsr4", None, Apic),
    r(0x0000_3015, "WHvX64RegisterApicIsr5", None, Apic),
    r(0x0000_3016, "WHvX64RegisterApicIsr6", None, Apic),
    r(0x0000_3017, "WHvX64RegisterApicIsr7", None, Apic),
    r(0x0000_3018, "WHvX64RegisterApicTmr0", None, Apic),
    r(0x0000_3019, "WHvX64RegisterApicTmr1", None, Apic),
    r(0x0000_301A, "WHvX64RegisterApicTmr2", None, Apic),
    r(0x0000_301B, "WHvX64RegisterApicTmr3", None, Apic),
    r(0x0000_301C, "WHvX64RegisterApicTmr4", None, Apic),
    r(0x0000_301D, "WHvX64RegisterApicTmr5", None, Apic),
    r(0x0000_301E, "WHvX64RegisterApicTmr6", None, Apic),
    r(0x0000_301F, "WHvX64RegisterApicTmr7", None, Apic),
    r(0x0000_3020, "WHvX64RegisterApicIrr0", None, Apic),
    r(0x0000_3021, "WHvX64RegisterApicIrr1", None, Apic),
    r(0x0000_3022, "WHvX64RegisterApicIrr2", None, Apic),
    r(0x0000_3023, "WHvX64RegisterApicIrr3", None, Apic),
    r(0x0000_3024, "WHvX64RegisterApicIrr4", None, Apic),
    r(0x0000_3025, "WHvX64RegisterApicIrr5", None, Apic),
    r(0x0000_3026, "WHvX64RegisterApicIrr6", None, Apic),
    r(0x0000_3027, "WHvX64RegisterApicIrr7", None, Apic),
    r(0x0000_3028, "WHvX64RegisterApicEse", None, Apic),
    r(0x0000_3030, "WHvX64RegisterApicIcr", None, Apic),
    r(0x0000_3032, "WHvX64RegisterApicLvtTimer", None, Apic),
    r(0x0000_3033, "WHvX64RegisterApicLvtThermal", None, Apic),
    r(0x0000_3034, "WHvX64RegisterApicLvtPerfmon", None, Apic),
    r(0x0000_3035, "WHvX64RegisterApicLvtLint0", None, Apic),
    r(0x0000_3036, "WHvX64RegisterApicLvtLint1", None, Apic),
    r(0x0000_3037, "WHvX64RegisterApicLvtError", None, Apic),
    r(0x0000_3038, "WHvX64RegisterApicInitCount", None, Apic),
    r(0x0000_3039, "WHvX64RegisterApicCurrentCount", None, Apic),
    r(0x0000_303E, "WHvX64RegisterApicDivide", None, Apic),
    r(0x0000_303F, "WHvX64RegisterApicSelfIpi", None, Apic),
    r(0x0000_4000, "WHvRegisterSint0", None, Synic),
    r(0x0000_4001, "WHvRegisterSint1", None, Synic),
    r(0x0000_4002, "WHvRegisterSint2", None, Synic),
    r(0x0000_4003, "WHvRegisterSint3", None, Synic),
    r(0x0000_4004, "WHvRegisterSint4", None, Synic),
    r(0x0000_4005, "WHvRegisterSint5", None, Synic),
    r(0x0000_4006, "WHvRegisterSint6", None, Synic),
    r(0x0000_4007, "WHvRegisterSint7", None, Synic),
    r(0x0000_4008, "WHvRegisterSint8", None, Synic),
    r(0x0000_4009, "WHvRegisterSint9", None, Synic),
    r(0x0000_400A, "WHvRegisterSint10", None, Synic),
    r(0x0000_400B, "WHvRegisterSint11", None, Synic),
    r(0x0000_400C, "WHvRegisterSint12", None, Synic),
    r(0x0000_400D, "WHvRegisterSint13", None, Synic),
    r(0x0000_400E, "WHvRegisterSint14", None, Synic),
    r(0x0000_400F, "WHvRegisterSint15", None, Synic),
    r(0x0000_4010, "WHvRegisterScontrol", None, Synic),
    r(0x0000_4011, "WHvRegisterSversion", None, Synic),
    r(0x0000_4012, "WHvRegisterSiefp", None, Synic),
    r(0x0000_4013, "WHvRegisterSimp", None, Synic),
    r(0x0000_4014, "WHvRegisterEom", None, Synic),
    r(0x0000_5000, "WHvRegisterVpRuntime", None, HypervisorDefined),
    r(
        0x0000_5001,
        "WHvX64RegisterHypercall",
        None,
        HypervisorDefined,
    ),
    r(0x0000_5002, "WHvRegisterGuestOsId", None, HypervisorDefined),
    r(
        0x0000_5013,
        "WHvRegisterVpAssistPage",
        None,
        HypervisorDefined,
    ),
    r(
        0x0000_5017,
        "WHvRegisterReferenceTsc",
        None,
        HypervisorDefined,
    ),
    r(
        0x0000_501A,
        "WHvRegisterReferenceTscSequence",
        None,
        HypervisorDefined,
    ),
    r(
        0x0000_5050,
        "WHvX64RegisterNestedGuestState",
        None,
        NestedState,
    ),
    r(
        0x0000_5051,
        "WHvX64RegisterNestedCurrentVmGpa",
        None,
        NestedState,
    ),
    r(
        0x0000_5052,
        "WHvX64RegisterNestedVmxInvEpt",
        None,
        NestedState,
    ),
    r(
        0x0000_5053,
        "WHvX64RegisterNestedVmxInvVpid",
        None,
        NestedState,
    ),
    r(
        0x8000_0000,
        "WHvRegisterPendingInterruption",
        None,
        EventInterrupt,
    ),
    r(
        0x8000_0001,
        "WHvRegisterInterruptState",
        None,
        EventInterrupt,
    ),
    r(0x8000_0002, "WHvRegisterPendingEvent", None, EventInterrupt),
    r(
        0x8000_0003,
        "WHvRegisterPendingEvent1",
        None,
        EventInterrupt,
    ),
    r(
        0x8000_0004,
        "WHvX64RegisterDeliverabilityNotifications",
        Some("WHvRegisterDeliverabilityNotifications"),
        EventInterrupt,
    ),
    r(
        0x8000_0005,
        "WHvRegisterInternalActivityState",
        None,
        EventInterrupt,
    ),
    r(
        0x8000_0006,
        "WHvX64RegisterPendingDebugException",
        None,
        EventInterrupt,
    ),
    r(
        0x8000_0007,
        "WHvRegisterPendingEvent2",
        None,
        EventInterrupt,
    ),
    r(
        0x8000_0008,
        "WHvRegisterPendingEvent3",
        None,
        EventInterrupt,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_sorted() {
        assert_eq!(REGISTERS.len(), 254);
        assert!(REGISTERS.windows(2).all(|w| w[0].code < w[1].code));
    }

    #[test]
    fn every_name_round_trips() {
        let mut names = Vec::new();
        for row in REGISTERS {
            assert_eq!(RegisterName(row.code).info(), Some(row));
            for name in std::iter::once(row.name).chain(row.alias) {
                assert_eq!(RegisterName::from_name(name), Some(RegisterName(row.code)));
                names.push(name);
            }
        }
        assert_eq!(names.len(), 255);
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 255);
    }

    /// The note's runs of consecutive codes, written out apart from the table.
    #[test]
    fn runs_match_the_note() {
        let runs: &[(u32, u32, RegisterGroup)] = &[
            (0x0000, 0x0011, GeneralPurpose),
            (0x0012, 0x0019, Segment),
            (0x001A, 0x001B, Table),
            (0x001C, 0x0020, Control),
            (0x0021, 0x0026, DebugRegister),
            (0x0027, 0x0027, ExtendedControl),
            (0x0028, 0x002B, VirtualControl),
            (0x1000, 0x1019, FpVector),
            (0x2000, 0x200C, Msr),
            (0x200D, 0x200E, MsrMtrr),
            (0x2010, 0x201F, MsrMtrr),
            (0x2040, 0x204F, MsrMtrr),
            (0x2070, 0x207A, MsrMtrr),
            (0x207B, 0x207C, Msr),
            (0x207E, 0x207F, Msr),
            (0x2084, 0x2085, Msr),
            (0x2087, 0x2088, Msr),
            (0x208B, 0x208B, Msr),
            (0x208C, 0x2093, MsrCet),
            (0x2095, 0x2096, Msr),
            (0x2098, 0x209A, Msr),
            (0x20A0, 0x20A1, MsrFeature),
            (0x20A2, 0x20B2, MsrNestedVmx),
            (0x20B3, 0x20B4, MsrNestedSvm),
            (0x3002, 0x3003, Apic),
            (0x3008, 0x3008, Apic),
            (0x300A, 0x300B, Apic),
            (0x300D, 0x300D, Apic),
            (0x300F, 0x3028, Apic),
            (0x3030, 0x3030, Apic),
            (0x3032, 0x3039, Apic),
            (0x303E, 0x303F, Apic),
            (0x4000, 0x4014, Synic),
            (0x5000, 0x5002, HypervisorDefined),
            (0x5013, 0x5013, HypervisorDefined),
            (0x5017, 0x5017, HypervisorDefined),
            (0x501A, 0x501A, HypervisorDefined),
            (0x5050, 0x5053, NestedState),
            (0x8000_0000, 0x8000_0008, EventInterrupt),
        ];
        let expected: Vec<(u32, RegisterGroup)> = runs
            .iter()
            .flat_map(|&(lo, hi, group)| (lo..=hi).map(move |code| (code, group)))
            .collect();
        let actual: Vec<(u32, RegisterGroup)> =
            REGISTERS.iter().map(|row| (row.code, row.group)).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn the_shared_code_has_both_names() {
        let row = RegisterName(0x8000_0004).info().unwrap();
        assert_eq!(row.name, "WHvX64RegisterDeliverabilityNotifications");
        assert_eq!(row.alias, Some("WHvRegisterDeliverabilityNotifications"));
    }

    #[test]
    fn unknown_codes_are_kept() {
        for code in [0x002C, 0x200F, 0x0002_0000, u32::MAX] {
            let name = RegisterName(code);
            assert_eq!(name.info(), None);
            assert_eq!(name.0, code);
        }
        assert_eq!(RegisterName::from_name("WHvArm64RegisterX0"), None);
    }
}
