# ROADMAP

The obligation matrix. A row is `[ok]` only when the test it names exists and has passed. Every row is `[open]` at
scaffold time (2026-12-20); the scaffold's own `name()` test proves nothing about the product and has no row.

Status words: `[open]` not built, `[unread]` built but the anchor could not be read cleanly, `[ok]` done.
Anchor tags: **P** = in `primarysource` (ref given), **L** = a local file on the owner's disk, not in `primarysource`
(path given in `docs/sources.md`), **U** = unconfirmed, from memory, **G** = needs Ghidra evidence (`own.ghidra`),
**D** = a document in this repository.

## M0: container, bounds, first inspect

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [ok] | Every reader takes a `Limits` (bytes, counts, depth, total allocation) and fails with a named error rather than allocating past it | D `docs/architecture.md` §Bounds | `machinekit-core` `limits::tests`; `machinekit-model` `tests/codec.rs::the_container_directory_counts_towards_the_total`, `tests/profile.rs::bounded_by_the_limits`; `machinekit-mem` `sparse::tests`; `machinekit-whp` `plan::tests`, `props::tests`; `machinekit-kvm` `tests/kvm.rs`; `machinekit-chain` `json::tests::limits_are_applied` |
| [ok] | A byte cursor that never panics on any input and reports offset and field name in every error | D `docs/architecture.md` §Bounds | `cursor::never_panics_and_names_the_field` |
| [ok] | `mkstate` container: magic, version, section table, per-section CRC-32C, little-endian, sections addressed by id | D `docs/formats.md` §mkstate | `container::layout`, `container::roundtrip`, `container::crc32c_known_answers` |
| [ok] | The container parser refuses truncation, overlapping sections, section counts past the limit, unknown *required* sections; skips unknown *optional* ones | D `docs/formats.md` §mkstate | `container::hostile` (refusals), `container::roundtrip` (unknown optional) |
| [ok] | `machinekit inspect <file>` prints the section table of a synthetic fixture and exits non-zero on a corrupt one | D `docs/architecture.md` §CLI | `cli::inspect_fixture` |
| [ok] | No file with a listed VM-state, disk-image or binary extension is in the workspace tree (outside `target/` and `.git/`); the check is by extension only, not content | `AGENTS.md` | `fixtures::none_vendored` |

## M1: architectural state model

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [ok] | x86-64 register file: GPRs, RIP, RFLAGS, segment registers with hidden parts, CR0/2/3/4/8, DR0-3/6/7, GDTR/IDTR/LDTR/TR, EFER | P Intel SDM 325462 vol. 1 §3.4; vol. 3 §2.2.1, §2.3, §2.4, §2.5, §3.4.3, §20.2.3-20.2.4, §27.4.1; AMD APM 24593 vol. 2 §3.1.7, §15.5.1 | `machinekit-model` `tests/x64.rs::regs`, `tests/x64.rs::every_field_is_carried` |
| [ok] | MSR table and set: unique ascending indices, found by index, each with a name, a width of 32 or 64 and a saved flag; a listed entry is classed Hyper-V when its index is synthetic and architectural otherwise; an unlisted index in `0x40000000..0x400000FF` is classed Hyper-V and one outside is unknown; listed Hyper-V entries above that page reach `0x4000109F`; a set keeps unknown and repeated entries. The entry-by-entry check is the next row | P APM 24593 Appendix A; SDM vol. 4 MSR tables; P `msdocs:tlfs-hypercall-interface`, `tlfs-vp-properties`, `tlfs-timers`, `tlfs-inter-partition-communication`, `tlfs-6.0b§19` (appendix C; the table's entries above `0x400000FF` come from it) | `machinekit-model` `tests/msr.rs` |
| [ok] | The index, name, width and architectural or synthetic class of **every** MSR table entry checked, in both directions, against a written-out list taken from the sources. The list also states every saved flag, which is this project's choice and not a source's claim: an entry the sources mark read-only or write-only is not saved, and the list gives the reason for each other entry that is not saved. `SYSENTER_CS` is 32 bits as in the Intel VMCS; the AMD VMCB holds it in 64 | P APM 24593 Table A-1, §2.6.2.5, Table B-2; Intel SDM 325462 §27.4.1 and vol. 4 (`IA32_TSC_ADJUST`, `IA32_MISC_ENABLE`, `IA32_TSC_DEADLINE`); P `tlfs-6.0b§19`, `§16.6`, `msdocs:tlfs-timers` | `machinekit-model` `tests/msr_table.rs` |
| [ok] | XSAVE area: legacy 512 B region, header, component offsets from CPUID leaf 0xD, compacted vs standard form; refuses a size the header contradicts | P Intel SDM vol. 1 §13.2, §13.4, §13.8; AMD APM 24593 §11.5.3 | `machinekit-model` `tests/xsave.rs` |
| [ok] | Local APIC register page (`0xFEE00000` layout): IRR/ISR/TMR vectors, TPR/PPR, LVTs, timer, ICR | P Intel SDM vol. 3 §13.4, §13.4.3, §13.5, §13.6.1, §13.8, §13.9; AMD APM 24593 §16.3-16.6 | `machinekit-model` `tests/lapic.rs` |
| [open] | The WHP `InterruptControllerState2` blob that carries the APIC page | P `msdocs:whp-whvgetvirtualprocessorinterruptcontrollerstate2` (no byte layout given; `docs/notes-whp-state.md`); U layout lead from QEMU `whpx-apic.c` (`docs/reference-survey.md`, second pass) | `none: evidence first` |
| [ok] | I/O APIC: 24 redirection entries (Remote IRR per entry), ID, version, arbitration ID, and a device-model pending-line word that is only carried (not an 82093AA register); legacy 8259 pair; 8254 channels; RTC/CMOS bytes | P `x86platform` 82093AA §3, 8259A, 82C54, M48T86, 200-series PCH vol. 2 §25.1.2, §29.1.3-29.1.6, §30.1 | `machinekit-model` `tests/chipset.rs` |
| [ok] | SynIC: SCONTROL/SVERSION/SIEFP/SIMP/EOM, SINT0-15, message page, event-flag page; synthetic timer config/count per VP, stored count first | P `tlfs-6.0b§11.5`, `§11.8`, `§11.9`, `§11.10`, `§12.5`; P `msdocs:whp-whvgetvirtualprocessorstate` for `SynicMessagePage`, `SynicEventFlagPage`, `SynicTimerState` (timer blob layout not given) | `machinekit-model` `tests/synic.rs` |
| [ok] | Partition-wide Hyper-V state: guest OS id, hypercall page MSR, reference TSC page MSR, partition privileges, hypervisor-version registers, the last two read only under the `Hv#1` interface | P `tlfs-6.0b§2.4`, `§2.6`, `§3.13`, `§4.2`, `§7.8`, `§12.7`; P `msdocs:whp-whvvirtualprocessordatatypes` register list | `machinekit-model` `tests/hv.rs` |
| [unread] | VMBus state model: offered channels (relid, interface type and instance GUID), open/closed, ring GPADL handles, GPADL table (id, ranges), monitor pages, connection version | As implemented by Linux v6.6 `hyperv.h`, `connection.c` (summarised web read); P `linuxhv:vmbus` (guest side); P `tlfs-6.0b§11.10` (monitor page); U how the host holds this state | `machinekit-model` `tests/vmbus.rs` |
| [ok] | A validator that returns every inconsistency found (not the first): e.g. CR0.PG with no CR3 mapping, EFER.LMA without LME, APIC base MSR vs LAPIC enable | P Intel SDM vol. 3 §29.3.1, §2.5, §3.4.5, §13.4.3, §13.12.5.1; AMD APM 24593 §15.5.1 | `machinekit-model` `tests/validate.rs` |

## M2: WHP mapping (pure, no WHP calls)

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [ok] | Register-name table: the known `WHV_REGISTER_NAME` x64 codes by name; each code that has a model field (the register file, `EFER` and the mapped MSRs, 120 codes) maps to it and back; every other code, known or unknown, is kept with its 16 bytes and written back, not dropped | P `msdocs:whp-whvvirtualprocessordatatypes`; L `WinHvPlatformDefs.h` (SDK 10.0.26100.0) | `machinekit-whp` `regmap::tests`, `regnames::tests`; name-to-field correspondence is inferred |
| [ok] | Every known x64 register code either maps to a model field or has a typed reason to be kept as bytes (`regmap::kept_reason`), never both; no reason of the kind "MSR not listed" names an index that the model's MSR table lists. `WHvRegisterVpRuntime` and `WHvRegisterVpAssistPage` map to their MSRs; VP runtime is read-only and is reported as not exported | P `msdocs:whp-whvvirtualprocessordatatypes`, `msdocs:tlfs-vp-properties`; P Intel SDM 325462 vol. 4; AMD APM 24593 §15.30 | `machinekit-whp` `regmap::tests`; name-to-MSR correspondence is inferred |
| [open] | A check that the name table holds every x64 code of the SDK header | L `WinHvPlatformDefs.h` (SDK 10.0.26100.0) | `none: no test compares the table with the header` |
| [ok] | State-type table: `SynicMessagePage 0`, `SynicEventFlagPage 1`, `SynicTimerState 2`, `InterruptControllerState2 0x1000`, `XsaveState 0x1001`, `NestedState 0x1002` with buffer-size discovery (`WHV_E_INSUFFICIENT_BUFFER` returns the size) | P `msdocs:whp-whvgetvirtualprocessorstate` | `machinekit-whp` `statetypes::tests` |
| [ok] | `plan_import`: from a state, the ordered list of set operations an importer must perform (partition properties before setup; registers (guest OS id before the hypercall MSR, TSC adjust before TSC); per-VP state; TSC deadline; memory map; time resume), refusing properties that cannot be set after `WHvSetupPartition` | P `msdocs:whp-whvsetuppartition`; L `docs/notes-whp-state.md` | `machinekit-whp` `plan::tests`; the order of operations after setup is this project's, no page states one; the TSC deadline and adjust order assumes WHP writes behave like processor MSR writes, and captured `TSC_ADJUST` is not preserved |
| [ok] | Partition properties captured and checked: processor count, feature banks, xsave features, synthetic feature banks, local APIC mode, CPUID result list | P `msdocs:whp-whvpartitionpropertydatatypes`, `msdocs:whp-whvgetcapability` | `machinekit-whp` `props::tests` |
| [ok] | Model of the WHP migration group (`Start`/`Accept`/`Complete`/`Cancel`, the destination calls `WHvSetupPartition` last) as a state machine with the documented error codes, so a driver can be tested without a partition | P `msdocs:whp-whvstartpartitionmigration`, `whp-whvacceptpartitionmigration`, `whp-whvcompletepartitionmigration`, `whp-whvcancelpartitionmigration` | `machinekit-whp` `migration_fsm::tests` |
| [open] | Decision recorded and tested: whether the WHP migration group is usable by two *different* processes of `hvworker` and what it serialises (the pages say it serialises "the partition's state, properties, virtual processors, doorbells, and virtual PCI devices" and says nothing of the format) | P `msdocs:whp-whvstartpartitionmigration`; `own.live` | `none: needs a live measurement` |

## M3: memory

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [ok] | `GuestMemory` trait: read a guest-physical range, report holes; flat-dump and sparse-range implementations | D `docs/architecture.md` §Memory | `machinekit-mem` `flat::tests`, `sparse::tests` |
| [ok] | Guest-virtual translation: 32-bit/PSE-36, PAE, 4- and 5-level; 4 KiB to 1 GiB pages; NX, U/S, R/W, CR0.WP, reserved bits and Intel/AMD differences; a fault names the level | P Intel SDM 325462 vol. 3 §5.3-5.6; AMD APM 24593 §5.2-5.6 | `machinekit-mem` `translate::tests` |
| [ok] | Translation matches answers worked out by hand on synthetic table sets in each mode | P as above | `machinekit-mem` `tests/mem.rs::translate_oracle` |
| [open] | Walk reports the same answer as `WHvTranslateGva` | P `msdocs:whp-whvtranslategva`; `own.live` | `none: needs a live partition` |
| [ok] | `machinekit mem read/translate` over a flat dump | D `docs/architecture.md` §CLI | `machinekit` `tests/cli.rs::mem` |
| [open] | `machinekit mem walk` | D `docs/architecture.md` §CLI does not say what it prints | `none: needs a definition` |
| [open] | Kernel-structure listing (process list, module list) from a Windows guest image using symbols; Linux guest by `System.map`/BTF | `symsrvkit`, `pekit` fit checks; U structure layouts vary by build | `none: designed after M3 translate` |
| [open] | Live read of a WHP partition's memory (`WHvReadGpaRange`) behind the same trait | P `msdocs:whp-whvreadgparange`; `own.live` | `none: needs a live partition` |

## M4: VHDX chain and checkpoint tree

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [open] | Open an AVHDX chain through `vhdkit` with a caller opener; verify each child's parent locator against the parent's GUID | P `openspecs:MS-VHDX§2.6.2.6.3`, `§2.6.2.1` | `chain::guids` (to be written) |
| [open] | Report every missing, reordered or mismatching link by name; never open a path the caller did not supply | P `openspecs:MS-VHDX§2.6.2.6.3` | `chain::broken` (to be written) |
| [open] | `chain.vhdkit`: path dependency on `vhdkit`, recorded here before the first `use` | D `AGENTS.md` | `none: a line in this file` |
| [ok] | Checkpoint-tree model from the management view: `Parent` relation, `VirtualSystemType` `Snapshot:Realized` etc., `SnapshotDataRoot`, `GuestStateFile`, `IsSaved`; input is a JSON export the caller supplies, never a live WMI call | P `msdocs:msvm-virtualsystemsettingdata§properties` | `machinekit-chain` `tests/tree.rs::model`; the `Parent` object-path syntax and the JSON that PowerShell writes are unconfirmed |
| [ok] | A state file is associated with a checkpoint only by an explicit key the format provides; with none known, report "unassociated", do not guess from file names | D `docs/formats.md` | `machinekit-chain` `tests/tree.rs::no_guess` |

## M5: diff, validate, compatibility

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [ok] | `diff a b`: field-level, stable ordering, ignores declared volatile fields (time stamps, counters), `--json` | D `docs/architecture.md` §Diff | `machinekit-model` `tests/diff.rs::fields`, `machinekit` `tests/diff.rs` |
| [ok] | The compatibility matrix as data over caller-supplied source and target profiles (vendor, CPU features, synthetic features, devices, VMBus offers, generation, version); `validate --target` runs it (row below) | D `docs/compatibility.md` | `machinekit-model` `tests/compat.rs::matrix` |
| [ok] | `validate <file>`: every finding of the state validator and, with `--target`, of the matrix; exit 1 on a blocker, 2 on usage or unreadable input; a missing fact is a blocker or a printed `unknown`; `--json` | D `docs/architecture.md` §CLI, `docs/compatibility.md` §Method | `machinekit` `tests/validate.rs` |
| [ok] | A refusal always names the first blocker and lists all; a profile that cannot be met is a refusal, never a downgrade | D `docs/compatibility.md` | `machinekit-model` `tests/compat.rs::refuse` |
| [unread] | CPUID/feature comparison between source and target: a guest-visible leaf the target cannot present identically is a blocker | P `msdocs:whp-whvgetcapability`; P `tlfs-6.0b§2.4` | `machinekit-model` `tests/compat.rs::cpuid`; that every difference matters is unconfirmed |
| [unread] | VMBus relid and instance-GUID comparison: a target that offers a different set or relid is a blocker unless the guest is told by rescind/offer; offers are matched by instance GUID and sub-channel index, and a sub-channel needs its primary | P `linuxhv:hibernation` (a Linux guest matches by class and instance GUID and accepts new relids on re-offer); U for a transfer with no re-offer | `machinekit-model` `tests/compat.rs::vmbus` |
| [ok] | `Msvm_ProcessorSettingData` `LimitProcessorFeatures` and `LimitCPUID` honoured as compatibility inputs | P `msdocs:msvm-processorsettingdata§properties` | `machinekit-model` `tests/compat.rs::limits`; that a changed setting blocks is this project's rule |
| [ok] | Cross-vendor refusal (the management docs state migration between processors of different vendors is unsupported) | P `msdocs:msvm-processorsettingdata§properties` | `machinekit-model` `tests/compat.rs::vendor` |

## M6: hvworker integration

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [open] | The integration note is reviewed by the `hvworker` owner and each of its proposals is accepted, changed or dropped | D `docs/hvworker-integration.md` | `none: a review, recorded here` |
| [open] | Export from a quiesced `hvworker` guest (VPs stopped, partition time suspended) into `mkstate`, registers + MSRs + xsave + LAPIC + SynIC + memory ranges + device state | P `msdocs:whp-whvsuspendpartitiontime`; D `docs/hvworker-integration.md` | `none: needs hvworker M6 and a live run` |
| [open] | Import into a fresh `hvworker` partition and resume; test guests continue where they stopped | D `docs/hvworker-integration.md` | `none: needs a live run` |
| [open] | The device state `hvworker` holds (virtio queues, VMBus channels, IC engine state) is captured by a trait each device implements, versioned per device | D `docs/hvworker-integration.md` | `none: lives in hvworker` |

## M7: Hyper-V saved state (Tier B)

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [open] | Saved-state CPU and memory via Microsoft's VM Saved State Dump Provider API (SDK headers `vmsavedstatedump.h`, `vmsavedstatedumpdefs.h`): registers, hidden segment state, physical memory chunks, GVA to GPA; no MSRs, APIC, chipset, SynIC or VMBus. Needs an owner-supplied file; the adapter lives outside this `forbid(unsafe)` workspace; `ApplyPendingSavedStateFileReplayLog` is never called (opens read-write); whether `LoadSavedStateFile` is read-only is to be measured first | L SDK 10.0.26100.0 headers; D `docs/reference-survey.md` §0 | `none: needs own.lab and a measurement` |
| [open] | Establish, with evidence, the container layout of a saved-state file produced by the host's vmms (header, section directory, version) | G; no `primarysource` page | `none: evidence first` |
| [open] | Establish the memory-image layout and whether it is separate from the device/CPU state | G | `none: evidence first` |
| [open] | Establish the CPU and chipset device state encodings, and which parts are Hyper-V version specific | G | `none: evidence first` |
| [open] | Read-only parse of a saved-state file the owner supplies; every claim in `docs/formats.md` for it moves from `G` to a cited analysis note | G | `none: evidence first` |
| [open] | Writing a saved-state file Hyper-V accepts. **No promise**: recorded so that the answer is "not attempted" rather than silence | G | `none: not attempted` |

## M8: per-family crates (own.crates)

Each family is a crate that depends on `machinekit-core` only, never on another family; conversion between families goes
through the core model in `machinekit-model` or the `convert` crate. A family's crate is created when its first row lands.

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [ok] | `machinekit-core`: `Limits`, byte cursor, errors, `mkstate` container; no family code, no dependency | D `docs/architecture.md` | `machinekit-core` `limits::tests`, `cursor::tests`, `tests/cursor.rs`, `tests/container.rs`, `tests/boundaries.rs::core_has_no_dependency`, `tests/boundaries.rs::core_has_no_family_code` (a scan for family names, not a proof) |
| [ok] | `machinekit-whp`: WHP partition state (registers; the six x64 state types with their codes and size rules, three blobs decoded (rows below) and the rest opaque bytes; properties; migration state machine), pure | P `msdocs:whp-*`; L `docs/notes-whp-state.md` | `machinekit-whp` `regmap::tests`, `regnames::tests`, `statetypes::tests`, `plan::tests`, `props::tests`, `migration_fsm::tests`; `machinekit-core` `tests/boundaries.rs::whp_is_pure` |
| [ok] | `machinekit-whp`: the `SynicMessagePage` and `SynicEventFlagPage` blobs decode to the model's pages and encode back byte for byte; any size but 4096 is refused by the state type's name. That a WHP blob is that page is **inferred** | P `msdocs:tlfs-inter-partition-communication` §sim-page and §sief-page, `msdocs:tlfs-datatypes-hv_message`, `msdocs:tlfs-datatypes-hv_synic_event_flags`; `msdocs:whp-whvgetvirtualprocessorstate` (names the pages, gives no size) | `machinekit-whp` `blobs::tests` |
| [ok] | `machinekit-whp`: the `XsaveState` blob is read as an XSAVE area (header checked, standard or compacted, components only against caller-supplied CPUID) and encodes back byte for byte; under 576 bytes is refused by name. That the blob is an XSAVE area is **inferred**, and which format WHP returns is not known | P Intel SDM 325462 vol. 1 §13.4 to §13.4.3; `msdocs:whp-whvgetvirtualprocessorstate` ("processor extended (xsave) state", no layout) | `machinekit-whp` `blobs::tests` |
| [open] | The inferred correspondences of the two rows above, measured on blobs from a live partition | `docs/notes-whp-state.md` G2, G3; `own.live` | `none: needs a live partition` |
| [open] | `machinekit-whp`: decode `SynicTimerState` | P `msdocs:whp-whvgetvirtualprocessorstate` (no layout given) | `none: evidence first; carried as bytes` |
| [open] | `machinekit-whp`: decode `InterruptControllerState2` | P `msdocs:whp-whvgetvirtualprocessorinterruptcontrollerstate2` (no byte layout given) | `none: evidence first; carried as bytes` |
| [open] | `machinekit-whp`: decode `NestedState` | P `msdocs:whp-whvgetvirtualprocessorstate` (no layout given) | `none: evidence first; carried as bytes` |
| [open] | `machinekit-hyperv-vmrs`: Hyper-V saved state via the dump-provider route; the adapter calling `vmsavedstatedump.dll` is `unsafe` and lives **outside** this workspace in its own package, behind a trait the workspace defines | L SDK headers; D `docs/reference-survey.md` | `none: needs own.lab (the owner supplies the file)` |
| [open] | `machinekit-xen`: Xen HVM save records (`hvm_save_header`, CPU, PIC, IOAPIC, LAPIC, LAPIC regs, PIT, RTC, HPET, …) | U Xen public headers and migration-stream spec, cite only (`own.refs`) | `xen::tests` (to be written) |
| [open] | `machinekit-qemu`: QEMU VMState stream (sections, version ids, subsections) | U; the migration sources and docs are not imported into `primarysource` (checked 2026-12-24); cite only (`own.refs`) | `qemu::tests` (to be written) |
| [ok] | `machinekit-kvm`: x86-64 KVM state structs (`KVM_GET_REGS/SREGS/SREGS2/DEBUGREGS/FPU/MSRS/CPUID2/LAPIC/XSAVE/XCRS/VCPU_EVENTS/MP_STATE/IRQCHIP/PIT/PIT2`) decoded from caller bytes and mapped to the model; what does not map is reported | P `linuxdoc:arch/x86/include/uapi/asm/kvm.h`, `linuxdoc:virt/kvm/api` (v6.6), as implemented by, cite only (`own.refs`); the PIC, PIT and I/O APIC ID readings are assumed and reported as such | `machinekit-kvm` `tests/kvm.rs` |
| [ok] | `machinekit-mem`: `GuestMemory`, flat and sparse sources, guest-virtual translation. `machinekit-chain`: the checkpoint tree from a caller-supplied JSON export. As in `docs/architecture.md` | D `docs/architecture.md` | `machinekit-mem` `flat::tests`, `sparse::tests`, `translate::tests`, `tests/mem.rs`; `machinekit-chain` `json::tests`, `tests/tree.rs`; `machinekit-core` `tests/boundaries.rs::memory_and_chain_depend_on_core_only` |
| [ok] | `machinekit-mem`: ELF-core reader behind `GuestMemory` (`ElfCoreMemory`): both classes and byte orders, guest-physical ranges from `PT_LOAD`, extended header count; refuses truncation, overlap, overflow and over-limit input by name; bytes past `p_filesz` are holes (this project's choice; the gABI's zero fill is for loaded programs). Notes are not read | P `gabi§4.eheader`, `§5.pheader`, `x86-64-psabi§4.1.2` (both drafts); that `p_paddr` is the guest-physical address is assumed | `machinekit-mem` `tests/elf.rs` |
| [open] | What QEMU, Xen and kdump put in `p_paddr`, `p_filesz` and `p_memsz`, and whether any writes `PT_LOAD` ranges that overlap (the ELF-core reader refuses them); then a run on a file from each | U; no producer's source is imported into `primarysource` (checked 2026-12-27), and no file from one has been read | `none: evidence first` |
| [open] | `machinekit-mem`: LiME reader | U; no layout source found in `primarysource` (searched 2026-12-27) | `none: evidence first` |
| [open] | `machinekit-mem`: Windows crash-dump reader | U; no layout found in `primarysource` `msdocs` (searched 2026-12-27); the `sdkheaders` collection was not searched, its terms being unaccepted | `none: evidence first` |
| [open] | `machinekit-chain`: the VHDX/AVHDX chain over `vhdkit` | D `docs/architecture.md` | `none: not built; see the M4 chain rows` |
| [ok] | The CLI (`crates/machinekit`) selects the families that have a crate with Cargo features (`whp`, `kvm`, `mem`, `chain`; default: `whp`, `mem`, `chain`); `hyperv-vmrs`, `xen` and `qemu` have no crate and no feature. A request for a family this build cannot serve (`machinekit <family> ...`), or a `.vmrs` input, is refused by family name with exit 2, not as a parse error. No command calls `whp`, `kvm` or `chain` yet; content is never sniffed | D `docs/architecture.md` | `machinekit` `tests/cli.rs::features` |
| [ok] | `machinekit-convert` (library): a WHP import source, KVM structures or an `mkstate` file, through the neutral model, to `mkstate` bytes or WHP register values; what the model or the target cannot hold is an entry of a typed report; KVM, Xen, QEMU and `.vmrs` targets are refused as unsupported. From a WHP source the two SynIC pages (blob kinds 3 and 4) and the XSAVE area are carried, on the inference above. Limits are applied to the whole input before it is converted, and a structure a KVM input lacks is reported. No state blob, partition property or memory is written for WHP; the register correspondence is inferred and the KVM chipset readings are assumed, as in their family rows | D `docs/architecture.md` §Conversion; `own.general` | `machinekit-convert` `tests/convert.rs` |
| [ok] | `machinekit convert <in> --to mkstate <out> [--force] [--json]`: `mkstate` in, canonical `mkstate` out, under the reader limits; the loss report printed; never writes over the input, replaces another file only with `--force`, writes nothing on failure; exit 0, 1 for an output written with a loss, 2 otherwise. No other source or target has a file form here. The exit 1 path is tested on a made-up report, since no `mkstate` input loses anything; on Windows the same-file check compares size and times | D `docs/architecture.md` §CLI | `machinekit` `tests/convert.rs`, `convert::tests` |
| [ok] | A dependency check: no family crate depends on another family crate (a test over the crate manifests) | D `docs/architecture.md` | `machinekit-whp` `tests/layout.rs::no_cross_family` |
| [open] | hvworker depends only on `machinekit-core` and `machinekit-whp` (and, for export, a sink); nothing else is pulled in | D `docs/hvworker-integration.md` | `none: lives in hvworker` |

## Owner decisions

These are the owner's. Where a default was needed to keep the plan coherent it is named, and no answer makes any
behaviour unsafe.

| Status | Decision | Default until answered |
|---|---|---|
| [answered 2026-12-24] | `own.general`: is machinekit a general VM-state tool, or a feature of one monitor? | **General** (the owner's decision, 2026-12-24): a standalone tool for several hypervisors and snapshot formats, potentially migrating machine state between them; not folded into the monitor. The Hyper-V to WHP hand-off is one use. `own.publish` is unaffected and still open. |
| [open] | `own.ghidra`: may a session analyse the saved-state code paths in `vmwp`, `vmms` and `vid` in the existing Ghidra project `hyperv` (read-only, already analysed with symbols), and may a session import further binaries? | No. M7 does not start. M0 to M6 are unaffected. |
| [answered 2026-12-23] | `own.sdm`: the Intel SDM, AMD APM and chipset datasheets are not in `primarysource`. May the owner supply them, or are architectural claims to stay tagged U? | Moot: these documents are now in `primarysource`; architectural rows cite them. The TLFS followed (`hvspec`, `tlfs-6.0b`). |
| [open] | `own.live`: may a session read a live WHP partition (a partition `hvworker` created for the purpose, never an existing VM)? | No live access. |
| [answered 2026-12-20] | `own.lab`: will the owner produce a saved-state file of a throwaway VM, created and saved by the owner, for analysis? | **Approved in principle** (the owner's reply, 2026-12-20): the OWNER creates and saves the throwaway VM and supplies the file path. No session creates, saves, resumes or touches a VM. The file stays outside every repository. |
| [open] | `own.format`: the interchange format is machinekit's own (`mkstate`), versioned by this project. Accepted, or should hvworker's own snapshot format lead and machinekit follow? | `mkstate`, with hvworker as the first producer. |
| [open] | `own.scope`: is a cold hand-off (clean shutdown, move VHDX and configuration) an acceptable first answer for hvworker to Hyper-V? | Yes; it needs no state format. |
| [open] | `own.publish`: stay `publish = false`; crate name `machinekit` is free on crates.io (checked 2026-12-20, not reserved). | Unpublished. |
| [open] | `own.pybind`: a Python binding later, as for the other kits? | None. |
| [open] | `own.hvrepo`: where do the export/import hooks live: in `hvworker` (a `hvworker-state` crate) or here behind a trait? | In `hvworker`, behind the trait this project defines. |
| [answered 2026-12-20] | `own.ps`: ask `primarysource` to admit the WHP Learn pages and the Hyper-V TLFS so rows can cite P instead of L? | **Approved in principle** (the owner's reply, 2026-12-20): admit TLFS, WHP and dump-provider pages to `primarysource`. This project does not edit `primarysource`; the request is `docs/primarysource-request.md`. As of 2026-12-23 the TLFS and WHP pages are served; the dump-provider pages are not. |
| [answered 2026-12-20] | `own.refs`: open-source layouts (Xen HVM save records, KVM `api.rst`, QEMU VMState) as tagged 'as implemented by' sources for M1 in place of the SDM, and dissect.hypervisor as a design reference only (licence unconfirmed)? | **Approved** (the owner's reply, 2026-12-20): M1 may cite Xen, KVM and QEMU layouts as 'as implemented by' sources; cite only, no clone, no download. |
| [answered 2026-12-20] | `own.crates`: structure by family: one crate (and where useful an optional Cargo feature) per machine format or snapshot family, so each is usable alone and hvworker pulls only what it needs. | **Decided** (the owner's reply, 2026-12-20): see `docs/architecture.md`. |
