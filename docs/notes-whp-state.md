# Notes: WHP and TLFS state, as the local Learn copies state it

Read 2026-12-20 by a research session. Nothing was run, no WHP call was made, nothing was downloaded. Every statement is tag **L**
(local file, not in `primarysource`; see `sources.md`). Local copies on the authoring machine
(`R\` below). WHP pages are dated `updated_at: 2026-06-11`, TLFS pages `2025-12-16` (the `HvCallRestorePartitionTime` page
`2026-10-07`). Copy what a row depends on before closing it.

Pages read in full: `R\whp-whvsetvirtualprocessorstate.md`, `whp-whvgetvirtualprocessorstate.md`,
`whp-whvvirtualprocessordatatypes.md`, `whp-whvpartitionpropertydatatypes.md`, `whp-whvgetcapability.md`,
`whp-whvreadgparange.md`, `whp-whvtranslategva.md`, `whp-whvresetpartition.md`, `whp-whvgetpartitioncounters.md`, the four
`whp-whv{get,set}virtualprocessorinterruptcontrollerstate{,2}.md`, `whp-whvgetvirtualprocessorxsavestate.md`,
`whp-whv{suspend,resume}partitiontime.md`, the four `whp-whv*partitionmigration.md`, `tlfs-datatypes-hv_vp_state_page_type.md`,
`tlfs-timers.md`, `tlfs-datatypes-hv_partition_privilege_mask.md`, `tlfs-datatypes-hv_synic_event_flags.md`,
`tlfs-datatypes-hv_timer_message_payload.md`, `tlfs-datatypes-hv_message.md`, `tlfs-hypercalls-hvcallrestorepartitiontime.md`,
`tlfs-vp-properties.md` and `tlfs-datatypes-hv_vp_assist_page.md`. Read for the SynIC register section only:
`tlfs-inter-partition-communication.md` (lines 127 to 247), `tlfs-virtual-interrupts.md` (APIC part), `tlfs-partition-properties.md`.
No TLFS page is titled "SynIC", "synthetic timers" or "reference TSC"; their content is in `tlfs-inter-partition-communication.md`
and `tlfs-timers.md`.

## 1. x64 `WHV_REGISTER_NAME` (source: `R\whp-whvvirtualprocessordatatypes.md`, heading "Syntax", `_AMD64_` branch)

255 enumerator lines, 254 distinct codes (`WHvX64RegisterDeliverabilityNotifications` and `WHvRegisterDeliverabilityNotifications`
are both `0x80000004`). The Arm64 branch of the same enum is out of scope here. Codes are hex.

| Group | Name(s) | Code(s) |
|---|---|---|
| General purpose | `WHvX64RegisterRax` Rcx Rdx Rbx Rsp Rbp Rsi Rdi | `0000` to `0007`, in that order |
| General purpose | `R8` to `R15` (`WHvX64RegisterR8` ... `R15`) | `0008` to `000F` |
| General purpose | `Rip`, `Rflags` | `0010`, `0011` |
| Segment | `Es`, `Cs`, `Ss`, `Ds`, `Fs`, `Gs`, `Ldtr`, `Tr` | `0012`, `0013`, `0014`, `0015`, `0016`, `0017`, `0018`, `0019` |
| Table | `Idtr`, `Gdtr` | `001A`, `001B` |
| Control | `Cr0`, `Cr2`, `Cr3`, `Cr4`, `Cr8` | `001C`, `001D`, `001E`, `001F`, `0020` |
| Debug | `Dr0`, `Dr1`, `Dr2`, `Dr3`, `Dr6`, `Dr7` | `0021` to `0024`, `0025`, `0026` |
| Extended control | `XCr0` | `0027` |
| Virtual control | `VirtualCr0`, `VirtualCr3`, `VirtualCr4`, `VirtualCr8` | `0028`, `0029`, `002A`, `002B` |
| FP / vector | `Xmm0` to `Xmm15` | `1000` to `100F` |
| FP / vector | `FpMmx0` to `FpMmx7` | `1010` to `1017` |
| FP / vector | `FpControlStatus`, `XmmControlStatus` | `1018`, `1019` |
| MSR | `Tsc`, `Efer`, `KernelGsBase`, `ApicBase`, `Pat` | `2000`, `2001`, `2002`, `2003`, `2004` |
| MSR | `SysenterCs`, `SysenterEip`, `SysenterEsp` | `2005`, `2006`, `2007` |
| MSR | `Star`, `Lstar`, `Cstar`, `Sfmask` | `2008`, `2009`, `200A`, `200B` |
| MSR | `InitialApicId` | `200C` |
| MSR (MTRR) | `MsrMtrrCap`, `MsrMtrrDefType` | `200D`, `200E` |
| MSR (MTRR) | `MsrMtrrPhysBase0` to `9`, `A` to `F` | `2010` to `201F` |
| MSR (MTRR) | `MsrMtrrPhysMask0` to `9`, `A` to `F` | `2040` to `204F` |
| MSR (MTRR) | `MsrMtrrFix64k00000`, `Fix16k80000`, `Fix16kA0000` | `2070`, `2071`, `2072` |
| MSR (MTRR) | `Fix4kC0000`, `C8000`, `D0000`, `D8000`, `E0000`, `E8000`, `F0000`, `F8000` | `2073` to `207A` |
| MSR | `TscAux`, `Bndcfgs` | `207B`, `207C` |
| MSR | `MCount`, `ACount` | `207E`, `207F` |
| MSR | `SpecCtrl`, `PredCmd` | `2084`, `2085` |
| MSR | `TscVirtualOffset`, `TsxCtrl` | `2087`, `2088` |
| MSR | `Xss` | `208B` |
| MSR (CET) | `UCet`, `SCet`, `Ssp`, `Pl0Ssp`, `Pl1Ssp`, `Pl2Ssp`, `Pl3Ssp`, `InterruptSspTableAddr` | `208C`, `208D`, `208E`, `208F`, `2090`, `2091`, `2092`, `2093` |
| MSR | `TscDeadline`, `TscAdjust` | `2095`, `2096` |
| MSR | `UmwaitControl`, `Xfd`, `XfdErr` | `2098`, `2099`, `209A` |
| MSR (feature / nested) | `MsrIa32MiscEnable`, `Ia32FeatureControl` | `20A0`, `20A1` |
| MSR (nested VMX) | `Ia32VmxBasic`, `PinbasedCtls`, `ProcbasedCtls`, `ExitCtls`, `EntryCtls`, `Misc`, `Cr0Fixed0`, `Cr0Fixed1`, `Cr4Fixed0`, `Cr4Fixed1`, `VmcsEnum`, `ProcbasedCtls2`, `EptVpidCap`, `TruePinbasedCtls`, `TrueProcbasedCtls`, `TrueExitCtls`, `TrueEntryCtls` (all prefixed `WHvX64RegisterIa32Vmx`) | `20A2` to `20B2`, in that order |
| MSR (nested SVM) | `AmdVmHsavePa`, `AmdVmCr` | `20B3`, `20B4` |
| APIC | `ApicId`, `ApicVersion` | `3002`, `3003` |
| APIC (x2APIC list) | `ApicTpr`, `ApicPpr`, `ApicEoi`, `ApicLdr`, `ApicSpurious` | `3008`, `300A`, `300B`, `300D`, `300F` |
| APIC | `ApicIsr0` to `Isr7` | `3010` to `3017` |
| APIC | `ApicTmr0` to `Tmr7` | `3018` to `301F` |
| APIC | `ApicIrr0` to `Irr7` | `3020` to `3027` |
| APIC | `ApicEse`, `ApicIcr` | `3028`, `3030` |
| APIC | `ApicLvtTimer`, `LvtThermal`, `LvtPerfmon`, `LvtLint0`, `LvtLint1`, `LvtError` | `3032` to `3037` |
| APIC | `ApicInitCount`, `ApicCurrentCount`, `ApicDivide`, `ApicSelfIpi` | `3038`, `3039`, `303E`, `303F` |
| SynIC | `WHvRegisterSint0` to `Sint15` | `4000` to `400F` |
| SynIC | `Scontrol`, `Sversion`, `Siefp`, `Simp`, `Eom` | `4010`, `4011`, `4012`, `4013`, `4014` |
| Hypervisor-defined | `WHvRegisterVpRuntime` | `5000` |
| Hypervisor-defined | `WHvX64RegisterHypercall` | `5001` |
| Hypervisor-defined | `WHvRegisterGuestOsId` | `5002` |
| Hypervisor-defined | `WHvRegisterVpAssistPage` | `5013` |
| Hypervisor-defined | `WHvRegisterReferenceTsc`, `WHvRegisterReferenceTscSequence` | `5017`, `501A` |
| Nested state | `WHvX64RegisterNestedGuestState`, `NestedCurrentVmGpa`, `NestedVmxInvEpt`, `NestedVmxInvVpid` | `5050`, `5051`, `5052`, `5053` |
| Event / interrupt | `WHvRegisterPendingInterruption`, `InterruptState`, `PendingEvent`, `PendingEvent1` | `80000000`, `80000001`, `80000002`, `80000003` |
| Event / interrupt | `DeliverabilityNotifications` (two names, one code) | `80000004` |
| Event / interrupt | `WHvRegisterInternalActivityState`, `WHvX64RegisterPendingDebugException` | `80000005`, `80000006` |
| Event / interrupt | `WHvRegisterPendingEvent2`, `PendingEvent3` | `80000007`, `80000008` |

Value types in the same page's `WHV_REGISTER_VALUE` union (heading "Syntax"): `Reg128` (`WHV_UINT128`, 16-byte aligned), `Reg64`,
`Reg32`, `Reg16`, `Reg8`, and the structs in section 2.1. Which union member a given register name uses is **not stated per register**
on the page; the width follows from the named struct where one exists and is otherwise presumed.

Not on x64 in this page (contrast, do not assume): the Arm64 branch has the partition-wide hypervisor CPUID registers
(`WHvRegisterHypervisorVersion 0x100`, `PrivilegesAndFeaturesInfo 0x200`, `FeaturesInfo 0x201`, `ImplementationLimitsInfo 0x202`,
`HardwareFeaturesInfo 0x203`, `CpuManagementFeaturesInfo 0x204`) and guest-crash registers (`0x210` to `0x215`), and the Arm64
`WHvRegisterVpRuntime`/`GuestOsId`/etc. codes differ. The x64 enum has **no** guest-crash, `HV_X64_MSR_TIME_REF_COUNT`, synthetic
timer (`STIMER0..3_CONFIG/COUNT`), `HV_X64_MSR_VP_INDEX` or unhalted-timer register. Their state therefore travels only in
`SynicTimerState` (section 2.3) or is not covered at all (gap G6).

## 2. Register value structs and state blobs

### 2.1 Register value structs (source: `R\whp-whvvirtualprocessordatatypes.md`)

Layouts **given** (C definitions on the page):

| Type | Size / layout from the page |
|---|---|
| `WHV_UINT128` | union of `{UINT64 Low64; UINT64 High64}` and `UINT32 Dword[4]`; 16 bytes, `DECLSPEC_ALIGN(16)` |
| `WHV_X64_FP_REGISTER` | `UINT64 Mantissa`; then 15-bit `BiasedExponent`, 1-bit `Sign`, 48 reserved; overlays a `WHV_UINT128` |
| `WHV_X64_FP_CONTROL_STATUS_REGISTER` | `FpControl u16`, `FpStatus u16`, `FpTag u8`, `Reserved u8`, `LastFpOp u16`, then `LastFpRip u64` or (`LastFpEip u32`, `LastFpCs u16`, `Reserved2 u16`); 16 bytes via `AsUINT128` |
| `WHV_X64_XMM_CONTROL_STATUS_REGISTER` | `LastFpRdp u64` or (`LastFpDp u32`, `LastFpDs u16`, `Reserved u16`); `XmmStatusControl u32`; `XmmStatusControlMask u32` |
| `WHV_X64_SEGMENT_REGISTER` | `Base u64`, `Limit u32`, `Selector u16`, `Attributes u16` (bit fields: type 4, non-system 1, DPL 2, present 1, reserved 4, available 1, long 1, default 1, granularity 1) |
| `WHV_X64_TABLE_REGISTER` | `Pad u16[3]`, `Limit u16`, `Base u64` |
| `WHV_X64_INTERRUPT_STATE_REGISTER` | `u64`: `InterruptShadow` bit 0, `NmiMasked` bit 1, rest reserved |
| `WHV_X64_PENDING_INTERRUPTION_REGISTER` | `u64`: pending 1, type 3 (`WHV_X64_PENDING_INTERRUPTION_TYPE`, enum not on this page), deliver-error-code 1, instruction length 4, nested-event 1, reserved 6, vector 16; then `ErrorCode u32` |
| `WHV_DELIVERABILITY_NOTIFICATIONS_REGISTER` | `u64`: `NmiNotification` 1, `InterruptNotification` 1, `InterruptPriority` 4, reserved 42, `Sint` 16 |
| `WHV_INTERNAL_ACTIVITY_REGISTER` | `u64`: `StartupSuspend`, `HaltSuspend`, `IdleSuspend`, reserved 61 |
| `WHV_X64_PENDING_EXCEPTION_EVENT` | 128-bit: pending 1, type 3 (must be 0), reserved 4, deliver-error-code 1, reserved 7, vector 16, `ErrorCode u32`, `ExceptionParameter u64` |
| `WHV_X64_PENDING_EXT_INT_EVENT` | 128-bit: pending 1, type 3 (must be 5), reserved 4, vector 8, reserved 48, `Reserved2 u64` |
| `WHV_X64_PENDING_EVENT_TYPE` | `Exception 0`, `ExtInt 5`, `SvmNestedExit 7`, `VmxNestedExit 8` |

Layouts **named but not given on any page read** (the union lists them; no definition): `WHV_X64_PENDING_DEBUG_EXCEPTION`,
`WHV_X64_NESTED_GUEST_STATE`, `WHV_X64_NESTED_INVEPT_REGISTER`, `WHV_X64_NESTED_INVVPID_REGISTER`,
`WHV_X64_PENDING_SVM_NESTED_EXIT_EVENT0..3`, `WHV_X64_PENDING_VMX_NESTED_EXIT_EVENT0..2`, `WHV_X64_PENDING_INTERRUPTION_TYPE`.
Also not defined on the pages read: `WHV_PROCESSOR_FEATURES_BANKS`, `WHV_SYNTHETIC_PROCESSOR_FEATURES_BANKS`,
`WHV_PROCESSOR_PERFMON_FEATURES`, `WHV_MSR_ACTION_ENTRY`, `WHV_MSR_ACTION`. The register page does not say which registers hold
architectural versus hypervisor-internal state, nor which are read-only.

### 2.2 `WHV_VIRTUAL_PROCESSOR_STATE_TYPE`, x64 (source: `R\whp-whvgetvirtualprocessorstate.md`, `...set...state.md`, heading "Syntax")

| Code | Name | Size rule from the pages | Layout from the pages |
|---|---|---|---|
| `0x0000` | `SynicMessagePage` | Not stated | Not given on the WHP page. TLFS gives the SIM page as 16 slots of 256 bytes (`HV_MESSAGE`, `HV_MESSAGE_SIZE 256`), so 4096 bytes is **implied** by the TLFS (16 x 256), but the WHP pages do not say the blob is exactly that. |
| `0x0001` | `SynicEventFlagPage` | Not stated | Not given on the WHP page. TLFS gives the SIEF page as 16 elements of `HV_SYNIC_EVENT_FLAGS` (256 bytes each: `UINT8 Flags[256]`, `HV_EVENT_FLAGS_COUNT 256*8`, bit n in byte n/8, LSB first), implying 4096 bytes. Same caveat. |
| `0x0002` | `SynicTimerState` | Not stated | **Not given anywhere read.** Presumably the four synthetic timers (config, count, expiry bookkeeping), but no page says so. |
| `0x1000` | `InterruptControllerState2` | Not stated. Get: too-small buffer gives `WHV_E_INSUFFICIENT_BUFFER` with the needed size in `BytesWritten`. | "Local APIC state ... in the standard external state format", includes the processor priority register. Byte layout **not given**. Needs local APIC emulation in the partition. |
| `0x1001` | `XsaveState` | Same size-query protocol | "The processor extended (xsave) state". No layout, no statement that it is the architectural XSAVE area format, no component list, no statement of compaction. The sibling `WHvGetVirtualProcessorXsaveState` page says only "the XSAVE state". |
| `0x1002` | `NestedState` | Same size-query protocol | "Nested virtualization state". Nothing else. |

Rules on the pages (paraphrased):
- Get: "To determine the required buffer size, call the function with a buffer that is too small" and read `BytesWritten` from the
  `WHV_E_INSUFFICIENT_BUFFER` return; `E_INVALIDARG` for an invalid type (`whp-whvgetvirtualprocessorstate.md`, "Return Value", "Remarks").
- Set: the page says the size "must match the size of the state" exactly; unlike get there is no size-query path
  (`whp-whvsetvirtualprocessorstate.md`, "Remarks", "BufferSizeInBytes").
- The page does not say the state is valid only while the VP is not running for the new `Set`; the legacy `Set...ControllerState`
  page returns `WHV_E_INVALID_VP_STATE` "if the virtual processor is currently running"
  (`whp-whvsetvirtualprocessorinterruptcontrollerstate.md`, "Return Value"). Whether that carries to the new call is **not stated**.
- Minimum Windows: 10 20H2 for x64 (state calls); the deprecated Xsave and IC2 calls are 1809 / 2004.

Arm64 state types (not in scope; listed to avoid confusion): `InterruptControllerState 0x80000000`, `SynicMessagePage 0x80000002`,
`SynicEventFlagPage 0x80000003`, `SynicTimerState 4`, `GlobalInterruptState 0xC0000006`, `SveState 0x80000007`; flag bits
`PFN (1<<31)` and `ANY_VP (1<<30)` are named and not explained on these pages.

### 2.3 Legacy and deprecated state calls (sources: the five `whp-*controllerstate*` and `*xsavestate*` pages)

| Call | Status | Layout statement |
|---|---|---|
| `WHvGet/SetVirtualProcessorInterruptControllerState` | deprecated; use state type `0x1000` | No layout. Per the sibling page the legacy format "packs the interrupt-request, in-service, and trigger-mode vectors differently" and has no PPR (`...controllerstate2.md`, "Remarks"). |
| `WHvGet/SetVirtualProcessorInterruptControllerState2` | deprecated; use state type `0x1000` | "standard external state format". Set returns `E_POINTER` for NULL or a too-small size; also syncs `CR8` when the supplied TPR differs, because "TPR is not part of the hypervisor's interrupt controller state" (`...state2.md` (set), "Remarks"). |
| `WHvGet/SetVirtualProcessorXsaveState` | deprecated; use state type `0x1001` | No layout. |

The `0x1000` type is documented as equal to the `2` call's format only by the supersede wording; the pages do not literally say the
blobs are byte-identical.

### 2.4 SynIC and synthetic-timer register content (TLFS; these are the semantics behind registers `0x4000..0x4014`)

From `R\tlfs-inter-partition-communication.md`, "SynIC Registers":
- `SCONTROL` bit 0 Enable, bits 63:1 RsvdP; reset value 0.
- `SVERSION` read-only 32-bit version.
- `SIEFP` and `SIMP`: bit 0 Enable, 11:1 RsvdP (preserve), 63:12 base GPA page; reset value 0 (disabled).
- `SINTx`: bits 7:0 vector (valid 16 to 255), 16 Masked, 17 AutoEOI, 18 Polling, other bits RsvdP; default `0x10000` (masked).
- `EOM`: write-only trigger; reads return zero.
- SIM and SIEF pages: "Upon virtual processor creation and reset" cleared to zero. Pages are overlay pages at a GPA; whether the
  hypervisor's copy or guest RAM is the backing store is **not stated**, hence the WHP state types `0x0000` and `0x0001`.
- Message queues (per VP, per SINT) are "empty upon creation or reset"; messages queued but not yet in a slot are internal
  hypervisor state with **no documented export** (see G5).

From `R\tlfs-timers.md`, "Synthetic Timer Registers": four timers per VP; `CONFIG` bits 0 Enabled, 1 Periodic, 2 Lazy,
3 AutoEnable, 11:4 ApicVector, 12 DirectMode, 19:16 SINTx; `COUNT` is 100 ns units, absolute expiry for one-shot, period for
periodic; reset value of CONFIG 0. MSR addresses are `0x400000B0..B7` (not WHP register names; see section 1).

## 3. Migration, time and reset semantics

All quotes under 15 words; others are paraphrase. Format: statement, then file and heading.

### 3.1 Reference time, reference TSC

- Reference counter "initialized to zero when the partition is created"; counts only while at least one VP is not suspended;
  guests cannot write it (x64 write gives #GP). `tlfs-timers.md`, "Reference Counter", "Register Behavior".
- Reference TSC page: `HV_REFERENCE_TSC_PAGE` is 4096 bytes: `TscSequence u32` (volatile), `Reserved1 u32`, `TscScale u64`,
  `TscOffset i64`, `Reserved2 u64[509]`. `tlfs-timers.md`, "Partition Reference Time Stamp Counter Page".
- Formula: `ReferenceTime = ((VirtualTsc * TscScale) >> 64) + TscOffset` (high 64 of a 128-bit product). Same file,
  "Partition Reference TSC Mechanism".
- Register layout: bit 0 Enable, 11:1 RsvdP, 63:12 GPA page; reset value 0 (disabled). Same file, "Register Layout".
- Migration: scale "is used to adjust the Virtual TSC value across migration events"; `TscSequence` is incremented when scale or
  offset change during save/restore or live migration, and "0x0" means the facility is not reliable and the guest must fall back
  to the counter MSR. Same file, "Partition Reference TSC Mechanism".
- Not wall clock: the reference time "will appear to stop" while a guest is saved until restored. Same file, "Partition Reference
  Time Enlightenment".
- `HvCallRestorePartitionTime` (x64, hypercall code `0x0103`): partition passes `TscSequence`, `ReferenceTime`, `Tsc`; the
  hypervisor sets every VP's TSC (all VTLs) to `Tsc` and the reference counter so it reads `ReferenceTime` at that TSC, also
  adjusts `IA32_TSC_ADJUST`; the resulting `TscSequence` "may differ" from the input. Needs `AccessPartitionReferenceCounter` and
  `AccessPartitionReferenceTsc`; not for the root or hardware-isolated partitions; availability CPUID `0x40000004`
  RestoreTimeOnResume. `tlfs-hypercalls-hvcallrestorepartitiontime.md`, whole page. This is a **guest-side** call, not a monitor
  API; WHP has no documented equivalent other than the property in 3.2.

### 3.2 WHP time control

- `WHvSuspendPartitionTime`: "No virtual processor may be running"; time resumes on `WHvResumePartitionTime` or on
  `WHvRunVirtualProcessor`. `whp-whvsuspendpartitiontime.md`, "Remarks". Returns only `S_OK` on the page.
- `WHvResumePartitionTime`: resumes time suspended by the above. `whp-whvresumepartitiontime.md`, "Remarks".
- `WHvPartitionPropertyCodeReferenceTime = 0x100B` is a `UINT64 ReferenceTime` member of `WHV_PARTITION_PROPERTY`
  (`whp-whvpartitionpropertydatatypes.md`, "Syntax"). The page gives **no semantics**: not whether it is get-only, settable after
  setup, or in which unit. The TLFS has the matching `HvPartitionPropertyReferenceTime 0x00030005` and
  `HvPartitionPropertyTimeFreeze 0x00030003` codes (`tlfs-datatypes-hv_partition_property_code.md`, "Time properties") without
  descriptions in the files read. Other time-related properties: `ProcessorClockFrequency 0x1007`, `InterruptClockFrequency 0x1008`.
- Partition properties other than a few exit-related ones can only be set "prior to calling `WHvSetupPartition`"
  (`whp-whvpartitionpropertydatatypes.md`, "Remarks"; that text names the processor-related ones).
- Clock frequency capabilities: `WHvCapabilityCodeProcessorClockFrequency 0x1004` and `InterruptClockFrequency 0x1005` return
  `UINT64` (`whp-whvgetcapability.md`, enum and `WHV_CAPABILITY` union); unit not stated on the page.

### 3.3 Partition migration (WHP to WHP)

- Start serializes "state, properties, virtual processors, doorbells, and virtual PCI devices" with handles into a Win32 handle;
  the partition then enters a migrating state in which operations "that would invalidate the already-serialized state" are
  blocked. `whp-whvstartpartitionmigration.md`, "Remarks".
- Sequence: source Start, destination Accept, source Complete, destination `WHvSetupPartition`. Same page, "Remarks".
- Accept: the new partition accepts only `WHvSetupPartition` and `WHvDeletePartition` until completion; parse failure gives
  `E_INVALIDARG`; unsupported migration version gives `ERROR_NOT_SUPPORTED`; bad handles `ERROR_INVALID_DATA`; calling Setup
  before the source completes gives `ERROR_INVALID_STATE`. `whp-whvacceptpartitionmigration.md`, "Return Value", "Remarks".
- Complete: "freezes partition time", prepares VPs and virtual PCI devices, closes the source handle; fails with `ERROR_INVALID_STATE`
  if a virtual PCI device still has MMIO mapped; afterwards only `WHvDeletePartition` is allowed on the source.
  `whp-whvcompletepartitionmigration.md`, "Remarks".
- Cancel: allowed until Complete; also triggered by deleting the partition. `whp-whvcancelpartitionmigration.md`, "Remarks".
- The serialized form is opaque; no format version number, magic or size is stated. Does the guest memory travel? The pages do
  not say. Memory is mapped by the caller (`WHvMapGpaRange`), and "partition's state" is not defined to include RAM contents.

### 3.4 Reset

- `WHvResetPartition` (x64 from Windows 11 21H2): returns each VP to its state "immediately after the partition was set up";
  restores register state to initial values; clears pending suspend, cancel and dispatch-notification state; blocks all VPs and
  "freezes partition time", thawed when a VP next runs; VP count and configured properties are preserved; GPA mappings and backing
  memory are untouched. Wrong state gives `ERROR_INVALID_STATE`. `whp-whvresetpartition.md`, "Remarks", "Return Value".
- The page does not say whether SynIC pages, synthetic timers, reference TSC page registration or the local APIC are reset,
  although the TLFS says the SynIC registers and pages are zeroed on "processor reset" (`tlfs-inter-partition-communication.md`,
  "SIM Page", "SCONTROL Register"). The two are not linked on any page read.
- TLFS VP reset: synthetic timer config registers are 0 "when a virtual processor is created and reset". `tlfs-timers.md`,
  "Synthetic Timer Configuration Register".

### 3.5 Memory-side accessors

- `WHvReadGpaRange`: max `WHV_READ_WRITE_GPA_RANGE_MAX_SIZE` = 16 bytes; nonzero size; `E_INVALIDARG` if `InputVtl` "does not refer to the
  current VTL"; `E_ACCESSDENIED` if unmapped; meant for operand emulation, not bulk copy ("back the guest physical memory with a
  host mapping"); makes non-resident pages resident and retries. `whp-whvreadgparange.md`, "Parameters", "Return Value", "Remarks".
  Consequence: a memory image export goes through the host mapping, not this call.
- `WHvTranslateGva`: walks the page table "currently active for the virtual processor"; flags `Validate{Read,Write,Execute}` (1, 2, 4),
  `PrivilegeExempt` (8), `SetPageTableBits` (0x10); result codes 0 to 8 (success, not present, privilege, invalid flags,
  GPA unmapped, no read, no write, illegal overlay, intercept). Success of the call means only that the result struct is valid.
  `whp-whvtranslategva.md`, "Syntax", "Return Value". Paging mode and level count the walker supports are **not stated**.
- `WHvGetPartitionCounters`: only set `WHvPartitionCounterSetMemory`; three `UINT64`: mapped 4K, 2M, 1G page counts (24 bytes).
  `whp-whvgetpartitioncounters.md`, "Syntax". Unknown set gives `WHV_E_UNKNOWN_PROPERTY`.
- `HV_VP_STATE_PAGE_TYPE` (TLFS, `tlfs-datatypes-hv_vp_state_page_type.md`): `HvVpStatePageRegisters 0`, `InterceptMessage 1`,
  `HvVpVtlStatePageGhcb 2` (SEV only). This is a **hypercall-level** mapped-page concept for the root partition (`HvCallMapVpStatePage`
  exists in the folder); no WHP call exposes it, and it does not contribute to a monitor's save format.

### 3.6 Partition privileges and capabilities relevant to state

- `HV_PARTITION_PRIVILEGE_MASK` (`tlfs-datatypes-hv_partition_privilege_mask.md`, "Syntax"): the first word holds
  `AccessVpRunTimeReg`, `AccessPartitionReferenceCounter`, `AccessSynicRegs`, `AccessSyntheticTimerRegs`, `AccessIntrCtrlRegs`,
  `AccessHypercallMsrs`, `AccessVpIndex`, `AccessResetReg`, `AccessStatsReg`, `AccessPartitionReferenceTsc`, `AccessGuestIdleReg`,
  `AccessFrequencyRegs`, (reserved), `AccessReenlightenmentControls`, then 18 reserved bits; second word hypercall privileges
  (`CreatePartitions` ... `StartVirtualProcessor`). Defect on the page: the C block repeats the name `Reserved` and lacks
  semicolons, so the exact bit positions **cannot be taken from the text** (the table beneath names `AccessSyntheticTimerMsrs`
  and lists `PostMessages` twice). Do not derive a bit table from this page; use CPUID `0x40000003` evidence from a capture.
- `WHvGetCapability` returns the host's capabilities, not a VM's: `Features` bits (`PartialUnmap`, `LocalApicEmulation`, `Xsave`,
  `DirtyPageTracking`, `SpeculationControl`, `ApicRemoteRead`, `IdleSuspend`, `VirtualPciDeviceSupport`, `IommuSupport`,
  `VpHotAddRemove`, `DeviceAccessTracking`), `ProcessorVendor` (`Amd 0`, `Intel 1`, `Hygon 2`), processor and xsave feature bitmaps.
  `whp-whvgetcapability.md`, "Syntax". Processor values are "retrieved by querying the corresponding properties of the root
  partition" (same page, "Parameters"). So the capability set is the natural **target profile** input to `validate --target`.
- `WHvPartitionPropertyCodeLocalApicEmulationMode 0x1005`: `None 0`, `XApic 1`, `X2Apic 2`. A state blob of type `0x1000` is only
  obtainable if emulation is on.

## 4. Gaps that need a measured capture

Each gap is a question the pages leave open. "Capture" means: by `hvworker` (not by `machinekit`), with the owner's go-ahead
(`own.live`), save the blob from a live partition and record bytes; then promote the tag L to measured.

| Id | Gap | What to capture, minimum |
|---|---|---|
| G1 | Size and layout of `InterruptControllerState2` (`0x1000`): total size, field order, whether it matches the Intel/AMD APIC register page, where PPR/ISR/IRR/TMR/timer counters live, xAPIC versus x2APIC differences | One blob per VP from an xAPIC and an x2APIC partition, with the register view (`WHvX64RegisterApic*` at `0x3002..0x303F`) read in the same quiescent moment; also the `BytesWritten` from a zero-length call |
| G2 | `XsaveState` (`0x1001`): size per feature set, standard versus compacted format, header at 512, component order, whether XFD/AMX state is in it | Blobs with different `ProcessorXsaveFeatures` (`0x1006`) settings; compare with `CPUID.0xD` sizes of the same VP |
| G3 | `SynicMessagePage` and `SynicEventFlagPage` blob sizes and whether they are exactly the 4096-byte SIM and SIEF contents | Zero-length call for `BytesWritten`; a blob with `Simp`/`Siefp` enabled and one disabled; one with a queued message |
| G4 | `SynicTimerState` (`0x0002`) layout: four timers, what is stored (config, count, expiry, pending message), units, relation to `STIMER*_CONFIG/COUNT` | Blob with timers armed one-shot, periodic, direct; with the VP idle and busy; also the effect of `WHvSuspendPartitionTime` |
| G5 | Hypervisor-internal per-SINT message queues (the TLFS describes them; no WHP state type exports them) | Test: fill a SINT slot, post another via `WHvPostVirtualProcessorSynicMessage`, take state, restore on a fresh partition, see whether the queued message survives. If not, a hand-off must drain first |
| G6 | Registers the x64 enum lacks: `HV_X64_MSR_TIME_REF_COUNT`, synthetic-timer MSRs, `VP_INDEX`, guest-crash MSRs, `SVERSION` semantics, unhalted timer | Not capturable through register names; determine by a guest-side read plus a state-blob diff |
| G7 | `NestedState` (`0x1002`) layout and whether it is nonempty without nested virtualization; types `WHV_X64_NESTED_*`, `WHV_X64_PENDING_*_NESTED_EXIT_EVENT*`, `WHV_X64_PENDING_DEBUG_EXCEPTION` | Blob from a partition with property `NestedVirtualization 0x0004` on and off |
| G8 | Which union member and width each register name uses, and which registers are read-only, partition-wide or hypervisor-internal (`VpRuntime`, `ReferenceTscSequence`, `InternalActivityState`, `ApicEoi`, `ApicSelfIpi`, `ApicCurrentCount`) | A get of every name in section 1 on a quiescent VP, recording the `HRESULT` and which union member is meaningful, then a set round trip on a throwaway partition |
| G9 | Order and atomicity of restore: whether registers, APIC state, xsave, SynIC and timers can be set in any order, and whether `WHvSetVirtualProcessorState` needs the VP stopped or time suspended | Round trip on a fresh partition with each ordering; record failures |
| G10 | Reference time and TSC: how `WHvPartitionPropertyCodeReferenceTime` behaves (get, set, before or after setup, unit), what `TscSequence`, `TscScale`, `TscOffset` read after restore, whether `TscVirtualOffset` (`0x2087`), `TscAdjust`, `Tsc` registers are enough to keep guest time monotonic | Sample reference time and `WHvX64RegisterTsc` over a suspend/resume of time and a state restore; compare to the guest's own reference TSC page |
| G11 | Reset scope of `WHvResetPartition`: SynIC, timers, APIC, reference-TSC registration, whether the next setup state equals a freshly created VP | State blobs and registers before and after reset on a partition that has run |
| G12 | Migration blob: format, version field, whether RAM travels, which of the properties of section 3.3 are included, whether it is usable outside WHP | Not capturable as a documented format; the handle is a pipe. Treat as opaque and out of scope for `mkstate`, as `formats.md` section 2 already says |
| G13 | `WHvTranslateGva` coverage: paging modes (PAE, 4-level, 5-level, large pages) and what happens in real mode and with EPT overlay | A set of cases on a throwaway partition; compare with an independent walk over a memory dump (M3) |
| G14 | The partition privilege and feature words a given WHP partition actually presents (CPUID `0x40000003`, `0x40000004`) and the TLFS mask's real bit positions (page text is defective, section 3.6) | `WHvGetVirtualProcessorCpuidOutput` or the Arm64-style registers' x64 analogue is not named in the enum; use CPUID exits or `CpuidResultList` readback; record per leaf |
| G15 | Capability profile: the values `WHvGetCapability` returns on the source and target hosts (`Features`, vendor, feature banks, xsave features, clock frequencies) for the compatibility matrix | One read per host, no partition needed |

Items G1 to G4 and G8 to G11 gate the M2 mapping rows in `ROADMAP.md`; until they are measured, a `plan` can list the state types
and their order but cannot validate a blob's size or content.

### 4.1 Layout evidence looked for, for the three blobs that stay opaque (2026-12-27)

Searched in `primarysource` for a byte layout of `SynicTimerState`, `InterruptControllerState2` and `NestedState`. None was
found, so none of the three has a codec; they stay bytes and `machinekit-convert` reports them. Gaps G1, G4 and G7 are
unchanged.

| Looked in | What it gives |
|---|---|
| `msdocs:whp-whvgetvirtualprocessorstate` | One sentence of content per type, and the size query. No size, no field |
| `msdocs:whp-whvgetvirtualprocessorinterruptcontrollerstate2`, `whp-whvsetvirtualprocessorinterruptcontrollerstate2` §Remarks, and the deprecated `whp-whvgetvirtualprocessorinterruptcontrollerstate` | A "standard external state format" that is named and not defined; it includes PPR, unlike the legacy format; TPR is synchronised with `CR8` on set. It is not said to be the APIC register page |
| `msdocs` TLFS pages (`tlfs-timers`, `tlfs-virtual-interrupts`), `hvspec` `tlfs-6.0b` §12, §13.3, §19 | The guest-visible timer MSRs, APIC and SynIC behaviour. No saved-state structure; no hit for `HvCallGetVpState` |
| `linuxsrc` (imported files, `torvalds@v6.6`) | No `include/hyperv` file and no `mshv` driver; its `drivers/hv` files are the guest VMBus driver. So no `hv_synthetic_timers_state` or interrupt-controller state struct to compare with |
| `qemusrc` (imported files, v11.2.0) | No `target/i386` file, so no WHPX source |
| `linuxdoc`, `linuxhv`, `qemuspecs`, `openspecs`, `edk2src`, `zim` | Nothing on these blobs. `linuxdoc:virt/kvm/api` describes KVM's own LAPIC and nested-state structures, which say nothing about WHP's |
| `sdkheaders` | Not searched: it refuses until the owner accepts the publisher's terms |

Nothing was fetched or imported for this: the Linux and QEMU read tools can fetch a file by name, and were not used that way. The leads
in `reference-survey.md` (QEMU `whpx-apic.c` writing an APIC register page, the flat `hv_local_interrupt_controller_state`
in `mshv-bindings`, Linux `hv_synthetic_timers_state`) remain tag **W**. They disagree about what an interrupt-controller
structure looks like, so neither is taken as the WHP blob. The two ways forward are an owner decision to import those files,
which would give an inferred correspondence, or a capture from a live partition (`own.live`), which would measure it.
