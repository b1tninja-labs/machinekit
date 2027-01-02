# Formats and state: what is known

Every statement carries a tag. **P** = in `primarysource` (ref), **L** = local file on the owner's disk, not in
`primarysource` (see `sources.md`), **U** = unconfirmed, from memory, **G** = would need Ghidra evidence, **D** = defined by
this project. A row in `ROADMAP.md` anchored on a U or G statement is not `[ok]` until the tag is promoted.

## 1. The files of a Hyper-V virtual machine

| File | What we can say | Tag |
|---|---|---|
| Virtual hard disk `.vhdx`, differencing `.avhdx` | Format is `[MS-VHDX]`; a differencing file has a parent locator (type GUID `B04AEFB7-D19E-4A81-B789-25B8E9445913`) and a "has parent" flag. | P `openspecs:MS-VHDX§2.6.2.6.3`, `§2.6.2.1` |
| That a checkpoint's disk is the `.avhdx` extension | Habit of the management stack. The extension is not defined by the specification. | U |
| VM configuration | The management API names a *configuration data root*, a *configuration file* relative to it, a *snapshot data root*, a *suspend data root*, a *swap file data root*, a *guest state data root* and *guest state file*, and a *recovery file*. `IsSaved` says the configuration "has a reference to a saved state file" and "does not indicate the presence of such a file". | P `msdocs:msvm-virtualsystemsettingdata§properties` |
| `.vmcx` | A configuration definition file in the version-8 era layout; the owner's host exports `.vmcx` definitions (observed by `hyperward`, `docs/real-host-verification.md`). Its container layout is not documented. | L `D:\code\hyperward\docs\real-host-verification.md` (extension only); layout G |
| `.vmrs` (runtime state), `.vmgs` (guest state) | The names are from memory. The management API's *guest state file* and *suspend data root* are the documented concepts they correspond to; the mapping is not documented. | U; layout G |
| Saved-state memory image | Whether the memory is in the same file as CPU and device state, and its compression, are unknown. | G |
| Hosting on SMB | Saved-state files may live on SMB 3 shares ("virtual machine configuration files, virtual machine saved-state files, and virtual hard-disk files"). This says nothing about layout. | P `openspecs:MS-HVRS§1` |

### Checkpoints (snapshots)

- A checkpoint has its own settings object: `Description` is "Snapshot settings for the virtual machine"; `Parent` is the
  object path of the settings it derives from (so the checkpoint tree is a parent relation); `CreationTime` is the time the
  snapshot was taken. P `msdocs:msvm-virtualsystemsettingdata§properties`.
- `VirtualSystemType` distinguishes `Microsoft:Hyper-V:System:Realized`, `...:Planned`, `...:Snapshot:Realized`,
  `...:Snapshot:Recovery`, `...:Snapshot:Planned`, `...:Snapshot:Missing` and three replica snapshot kinds. P same ref.
- `UserSnapshotType` 2 disable, 3 production with fallback to test, 4 production without fallback, 5 test, where "Test" is
  "Snapshot that contains memory and device information for test and development purpose". So a *standard* checkpoint is
  the one with machine state; a *production* checkpoint is a data-consistent disk snapshot and has none. P same ref.
  (Consequence for this project: only standard checkpoints and saved states carry machine state to inspect.)
- Job types include Snapshot (70), Apply (71), Delete (72), Clear Snapshot State (73). P `msdocs:msvm-concretejob§properties`.
- How a state file is tied to its checkpoint inside the files (a GUID, a path in the configuration) is not documented. G.
  `ROADMAP.md` row `tree::no_guess` forbids guessing it from file names.

## 2. State a WHP partition exposes (the part that is documented)

All L, from the Learn copies listed in `sources.md`.

| Item | Detail |
|---|---|
| Registers | `WHvGetVirtualProcessorRegisters` / `Set...`, names in `WHV_REGISTER_NAME` (general, segment, control, MSR-backed, SynIC `Sint0..15`, `Scontrol`, `Sversion`, `Siefp`, `Simp`, `Eom`, hypercall, guest OS id, VP assist page, reference TSC, and the hypervisor CPUID-leaf registers). |
| State blobs (x64) | `WHvVirtualProcessorStateTypeSynicMessagePage 0`, `SynicEventFlagPage 1`, `SynicTimerState 2`, `InterruptControllerState2 0x1000` (local APIC), `XsaveState 0x1001`, `NestedState 0x1002`. A too-small buffer returns `WHV_E_INSUFFICIENT_BUFFER` with the needed size. Introduced as the replacement for the deprecated `...XsaveState` and `...InterruptControllerState` calls. |
| Local APIC | Needs APIC emulation configured for the partition. The `2` form is "the standard external state format" and includes the processor priority register; the legacy form packs IRR/ISR/TMR differently. The byte layout is *named but not given*. |
| Time | `WHvSuspendPartitionTime` (no VP may be running; time resumes on `WHvResumePartitionTime` or `WHvRunVirtualProcessor`). |
| Memory | `WHvReadGpaRange`, `WHvMapGpaRange`, `WHvQueryGpaRangeDirtyBitmap` (flag `TrackDirtyPages`), `WHvTranslateGva`. |
| Partition properties | Processor count, feature banks, xsave features, synthetic processor feature banks, local APIC mode, CPUID result list and others; all except a few exit-related ones must be set before `WHvSetupPartition`. |
| Whole-partition migration | `WHvStartPartitionMigration`, `WHvAcceptPartitionMigration`, `WHvCompletePartitionMigration`, `WHvCancelPartitionMigration`: serialise "state, properties, virtual processors, doorbells, and virtual PCI devices" through a handle passed to a second process; the destination calls `WHvSetupPartition` last. The serialised form is opaque; an unsupported migration version returns `ERROR_NOT_SUPPORTED`. Minimum Windows 10 20H2. This is a WHP-to-WHP path, not a Hyper-V file. |
| Not included | Anything the monitor emulates: its own devices, VMBus offers and channels, integration components, the contents of guest RAM beyond what it maps. Those are `hvworker`'s state, not the platform's. |

## 3. State the guest sees that the monitor decides (platform tables)

| Table | Who produces it for `hvworker` | Tag |
|---|---|---|
| CPUID leaves incl. `0x40000000..0x40000006` | partition properties and CPUID result list | L |
| MSR set incl. synthetic MSRs | WHP-handled plus monitor-handled (exit) | L |
| ACPI (RSDP, XSDT, FADT, MADT, DSDT incl. `Device(VMBS)`, MCFG) | the monitor | D |
| MP tables, e820 / memory map | the monitor | D |
| SMBIOS | not recorded for hvworker | U |
| Hyper-V's own: what vmwp presents (ACPI, SMBIOS, firmware) | G |

For handing a guest over, these tables must come out **byte-identical** or the guest must be told to re-read them; most
guests read them once at boot, so a running guest keeps pointers into them (`compatibility.md`).

## 4. `mkstate`: the interchange container (defined here, D)

Proposed layout, to be fixed by the M0 rows and then versioned:

- 8-byte magic `MKSTATE\0`, `u16` major, `u16` minor, `u32` section count, `u64` total length; little-endian everywhere.
- A section directory of fixed-size entries: `u32` id, `u32` flags (bit 0 = required), `u64` offset, `u64` length,
  `u32` CRC-32C of the body, `u32` reserved zero.
- Section ids (draft): 1 manifest (producer, time, host/worker version, generation, architecture), 2 partition properties,
  3 per-VP registers, 4 per-VP state blobs (typed as in §2), 5 MSR list, 6 memory map, 7 memory pages (raw or
  run-length zero), 8 platform tables, 9 chipset device state, 10 VMBus state, 11 per-device state (keyed by device GUID),
  12 disk references (VHDX paths, parent GUIDs, never the data).
- The memory section may be an external file named by the manifest so a multi-GiB image is not copied.
- Parsers refuse: a section outside the file, overlapping sections, a count or length past `Limits`, a required unknown
  section, a CRC mismatch. They skip unknown optional sections and preserve them on conversion.
- There is no alignment padding: every byte after the directory belongs to exactly one body, and a reader refuses one
  that belongs to none. Bodies may be in any order. A reader checks the whole directory before it computes a CRC.

### Sections this project writes (`machinekit_model::codec`)

| id | Body | Payload version |
|---|---|---|
| 3 | per-VP register files | 1 |
| 4 | per-VP state blobs | 1 |
| 5 | per-VP MSR lists | 1 |

These three are written with the required flag, and a reader refuses one without it, or with another payload version.
A section with no record is not written, and a reader refuses one: it would be lost by writing the state again. Every
other section is kept as bytes, with its flag, and written again.

Each body is `u16` payload version, `u16` zero, `u32` record count, then the records, with nothing after the last.
Zero fields are checked.

- Section 3 record (472 bytes): `u32` VP index, `u32` zero; `u64` RAX, RCX, RDX, RBX, RSP, RBP, RSI, RDI, R8 to R15, RIP,
  RFLAGS; eight segments ES, CS, SS, DS, FS, GS, LDTR, TR, each `u16` selector, `u16` zero, `u32` access rights in the
  VMX form (reserved bits zero), `u64` base, `u32` limit, `u32` zero; GDTR then IDTR, each `u64` base, `u16` limit and
  six zero bytes; `u64` CR0, CR2, CR3, CR4, CR8, DR0 to DR3, DR6, DR7, EFER.
- Section 4 record: `u32` VP index, `u32` kind, `u64` length, then the bytes. Records ascend by (VP, kind). Kind 1 is
  the 4096-byte xAPIC register page; kind 2 is an XSAVE area, stored unchecked because checking it needs CPUID data.
  Kind 3 is a 4096-byte SynIC message page and kind 4 a 4096-byte SynIC event-flag page; the reader keeps both as
  bytes. These kind numbers are this project's, not WHP's state type numbers. Other kinds are kept.
- Section 5 record: `u32` VP index, `u32` count, then per MSR `u32` index, `u32` zero, `u64` value. Order and repeated
  indices are kept. Records of sections 3 and 5 ascend by VP index.

The name and shape are a decision for the owner (`own.format`); until then `mkstate` is a working name.

## 5. Compatibility profile (defined here, D)

UTF-8, one directive a line, words separated by ASCII white space; blank lines and lines starting with `#` are
skipped. The first other line is `machinekit-profile 1 source` or `machinekit-profile 1 target`. Numbers are decimal or
`0x` hex; a GUID is 32 hex digits, hyphens ignored.

- Both roles: `vendor intel|amd|other:<24 hex>`, `host_signature <u32>`, `generation 1|2`,
  `limit_processor_features true|false`, `limit_cpuid true|false`, `cpuid <leaf> <subleaf> <eax> <ebx> <ecx> <edx>`,
  `synthetic_feature <name>`, `device <kind> <id>`, `offer <relid> <interface> <instance> [<sub-channel index>]`,
  `none synthetic_feature|device|offer`.
- Source only: `version <major>.<minor>`.
- Target only: `supports_version <major>.<minor>` (repeatable), `reoffered <instance>` (repeatable),
  `none supports_version`.

A sub-channel has its primary channel's interface and instance GUIDs and an index of its own; the index is 0, a primary
channel, when left out. The sharing is as Linux v6.6 expects it (`linuxsrc:include/linux/hyperv.h@ffc253263a13`
§`struct vmbus_channel`, `drivers/hv/channel_mgmt.c` §`vmbus_process_offer`). The comparison matches offers by instance
and index, and refuses a sub-channel whose primary is not listed. `reoffered <instance>` covers the instance's
sub-channels.

An absent directive is unknown; `none` says a list is known to be empty. Unknown directives, extra words and repeated
values are errors, except that a repeated `cpuid` leaf or `offer` is kept and reported by the comparison. Input and
collections are bounded by `Limits`.

## 6. KVM structures read by `machinekit-kvm` (x86-64)

There is no container. Each input is the raw buffer one `KVM_GET_*` call filled, little-endian, at exactly the size of
its structure: `kvm_regs` 144, `kvm_sregs` 312, `kvm_sregs2` 320, `kvm_debugregs` 128, `kvm_fpu` 416,
`kvm_lapic_state` 1024, `kvm_xcrs` 392, `kvm_vcpu_events` 64, `kvm_mp_state` 4, `kvm_irqchip` 520, `kvm_pit_state` 72,
`kvm_pit_state2` 112. `kvm_msrs` is 8 + 16 x `nmsrs` and `kvm_cpuid2` is 8 + 40 x `nent`. `kvm_xsave` is 4096 bytes or
more, with component offsets from the host's CPUID leaf 0xD. Layouts are as implemented by Linux v6.6.

## 7. Checkpoint export read by `machinekit-chain` (defined here, D)

One UTF-8 JSON document, byte order mark optional: an array with one object per `Msvm_VirtualSystemSettingData`
instance, or a single such object. Members are the class's property names, spelled as on the class page: the strings
`InstanceID`, `ElementName`, `VirtualSystemIdentifier`, `VirtualSystemType`, `Parent`, `CreationTime` (kept as written),
`SnapshotDataRoot`, `GuestStateDataRoot` and `GuestStateFile`; the boolean `IsSaved`; the number `UserSnapshotType`. A
property may be absent or `null`, other members are ignored, and no path is opened. The names and `VirtualSystemType`
strings are from `msdocs:msvm-virtualsystemsettingdata`. `Parent` is documented as an object path; the only form read is
one ending `Msvm_VirtualSystemSettingData.InstanceID="..."` with `\\` and `\"` escaped (unconfirmed). The shape is meant
to match `ConvertTo-Json` of those properties, which has not been observed (unconfirmed).
