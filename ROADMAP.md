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
| [open] | Every reader takes a `Limits` (bytes, counts, depth, total allocation) and fails with a named error rather than allocating past it | D `docs/architecture.md` §Bounds | partial: `machinekit-core` `limits::tests` cover the `mkstate` reader; other crates do not use `Budget` yet |
| [ok] | A byte cursor that never panics on any input and reports offset and field name in every error | D `docs/architecture.md` §Bounds | `cursor::never_panics_and_names_the_field` |
| [ok] | `mkstate` container: magic, version, section table, per-section CRC-32C, little-endian, sections addressed by id | D `docs/formats.md` §mkstate | `container::roundtrip` |
| [ok] | The container parser refuses truncation, overlapping sections, section counts past the limit, unknown *required* sections; skips unknown *optional* ones | D `docs/formats.md` §mkstate | `container::hostile` |
| [ok] | `machinekit inspect <file>` prints the section table of a synthetic fixture and exits non-zero on a corrupt one | D `docs/architecture.md` §CLI | `cli::inspect_fixture` |
| [ok] | Fixtures are synthesised in a temp directory by the test; no VM file, image or Microsoft binary is vendored | `AGENTS.md` | `fixtures::none_vendored` |

## M1: architectural state model

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [ok] | x86-64 register file: GPRs, RIP, RFLAGS, segment registers with hidden parts, CR0/2/3/4/8, DR0-3/6/7, GDTR/IDTR/LDTR/TR, EFER | P Intel SDM 325462 vol. 3 §3.2, §2.5, §27.4.1, §20.2.3-20.2.4; AMD APM 24593 §15.5.1, §2.3.1.7 | `machinekit-model` `tests/x64.rs::x64::regs` |
| [unread] | MSR set: a table of MSR index, name, width, which are architectural, which Hyper-V synthetic (`0x40000000..0x400000FF`), which are saved | P APM 24593 Appendix A; SDM vol. 4 MSR tables; U Hyper-V synthetic MSR numbers (TLFS not read) | `machinekit-model` `tests/msr.rs` |
| [ok] | XSAVE area: legacy 512 B region, header, component offsets from CPUID leaf 0xD, compacted vs standard form; refuses a size the header contradicts | P Intel SDM vol. 1 §13.2, §13.4, §13.8; AMD APM 24593 §11.5.3 | `machinekit-model` `tests/xsave.rs` |
| [ok] | Local APIC register page (`0xFEE00000` layout): IRR/ISR/TMR vectors, TPR/PPR, LVTs, timer, ICR | P Intel SDM vol. 3 §13.4, §13.5, §13.8; AMD APM 24593 §16.3-16.5 | `machinekit-model` `tests/lapic.rs` |
| [open] | The WHP `InterruptControllerState2` blob that carries the APIC page | L `whp-whvgetvirtualprocessorinterruptcontrollerstate2.md`; layout undocumented (`docs/notes-whp-state.md`) | `none: evidence first` |
| [ok] | I/O APIC: 24 redirection entries, ID, version, IRR; legacy 8259 pair; 8254 channels; RTC/CMOS bytes | P `x86platform` 82093AA §3, 8259A, 82C54, M48T86, 200-series PCH vol. 2 | `machinekit-model` `tests/chipset.rs` |
| [open] | SynIC: SCONTROL/SVERSION/SIEFP/SIMP/EOM, SINT0-15, message page, event-flag page; synthetic timer config/count per VP | L TLFS 6.0b; L WHP state types `SynicMessagePage`, `SynicEventFlagPage`, `SynicTimerState` (whp-whvgetvirtualprocessorstate.md) | `synic::state` (to be written) |
| [open] | Partition-wide Hyper-V state: guest OS id, hypercall page MSR, reference TSC page MSR, partition privileges, hypervisor-version registers | L TLFS 6.0b §2.4, §4.2.2; L whp-whvvirtualprocessordatatypes.md register list | `hv::partition` (to be written) |
| [open] | VMBus state model: offered channels (relid, interface type and instance GUID), open/closed, ring GPADL handles, GPADL table (id, ranges), monitor pages, connection version | L TLFS; observed behaviour of guest drivers, not an external spec | `vmbus::state` (to be written) |
| [ok] | A validator that returns every inconsistency found (not the first): e.g. CR0.PG with no CR3 mapping, EFER.LMA without LME, APIC base MSR vs LAPIC enable | P Intel SDM vol. 3 §29.3.1, §2.5, §3.4.5.3, §13.4.3, §13.12.5.1; AMD APM 24593 §15.5.1 | `machinekit-model` `tests/validate.rs` |

## M2: WHP mapping (pure, no WHP calls)

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [open] | Register-name table: every `WHV_REGISTER_NAME` x64 code to a model field and back; unknown codes are kept, not dropped | L whp-whvvirtualprocessordatatypes.md; L `WinHvPlatformDefs.h` (SDK 10.0.26100.0) | partial: `machinekit-whp` `regnames::tests` (table, groups, unknown codes kept); mapping to model fields to be written |
| [ok] | State-type table: `SynicMessagePage 0`, `SynicEventFlagPage 1`, `SynicTimerState 2`, `InterruptControllerState2 0x1000`, `XsaveState 0x1001`, `NestedState 0x1002` with buffer-size discovery (`WHV_E_INSUFFICIENT_BUFFER` returns the size) | L whp-whvgetvirtualprocessorstate.md | `machinekit-whp` `statetypes::tests` |
| [open] | `plan_import`: from a state, the ordered list of set operations an importer must perform (partition properties before setup; registers; per-VP state; memory map; time resume), refusing properties that cannot be set after `WHvSetupPartition` | L whp-whvsetuppartition.md; L `docs/notes-whp-state.md` | `whp::plan` (to be written) |
| [open] | Partition properties captured and checked: processor count, feature banks, xsave features, synthetic feature banks, local APIC mode, CPUID result list | L whp-whvpartitionpropertydatatypes.md; L whp-whvgetcapability.md | `whp::props` (to be written) |
| [ok] | Model of the WHP migration group (`Start`/`Accept`/`Complete`/`Cancel`, the destination calls `WHvSetupPartition` last) as a state machine with the documented error codes, so a driver can be tested without a partition | L whp-whvstartpartitionmigration.md and siblings | `machinekit-whp` `migration_fsm::tests` |
| [open] | Decision recorded and tested: whether the WHP migration group is usable by two *different* processes of `hvworker` and what it serialises (the pages say it serialises "the partition's state, properties, virtual processors, doorbells, and virtual PCI devices" and says nothing of the format) | L whp-whvstartpartitionmigration.md; `own.live` | `none: needs a live measurement` |

## M3: memory

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [ok] | `GuestMemory` trait: read a guest-physical range, report holes; flat-dump and sparse-range implementations | D `docs/architecture.md` §Memory | `machinekit-mem` `flat::tests`, `sparse::tests` |
| [ok] | Guest-virtual translation: 32-bit/PSE-36, PAE, 4- and 5-level; 4 KiB to 1 GiB pages; NX, U/S, R/W, CR0.WP, reserved bits and Intel/AMD differences; a fault names the level | P Intel SDM 325462 vol. 3 §5.3-5.6; AMD APM 24593 §5.2-5.6 | `machinekit-mem` `translate::tests` |
| [ok] | Translation matches answers worked out by hand on synthetic table sets in each mode | P as above | `machinekit-mem` `tests/mem.rs::translate_oracle` |
| [open] | Walk reports the same answer as `WHvTranslateGva` | L whp-whvtranslategva.md; `own.live` | `none: needs a live partition` |
| [ok] | `machinekit mem read/translate` over a flat dump | D `docs/architecture.md` §CLI | `machinekit` `tests/cli.rs::mem` |
| [open] | `machinekit mem walk` | D `docs/architecture.md` §CLI does not say what it prints | `none: needs a definition` |
| [open] | Kernel-structure listing (process list, module list) from a Windows guest image using symbols; Linux guest by `System.map`/BTF | `symsrvkit`, `pekit` fit checks; U structure layouts vary by build | `none: designed after M3 translate` |
| [open] | Live read of a WHP partition's memory (`WHvReadGpaRange`) behind the same trait | L whp-whvreadgparange.md; `own.live` | `none: needs a live partition` |

## M4: VHDX chain and checkpoint tree

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [open] | Open an AVHDX chain through `vhdkit` with a caller opener; verify each child's parent locator against the parent's GUID | P `openspecs:MS-VHDX§2.6.2.6.3`, `§2.6.2.1` | `chain::guids` (to be written) |
| [open] | Report every missing, reordered or mismatching link by name; never open a path the caller did not supply | P `openspecs:MS-VHDX§2.6.2.6.3` | `chain::broken` (to be written) |
| [open] | `chain.vhdkit`: path dependency on `vhdkit`, recorded here before the first `use` | D `AGENTS.md` | `none: a line in this file` |
| [open] | Checkpoint-tree model from the management view: `Parent` relation, `VirtualSystemType` `Snapshot:Realized` etc., `SnapshotDataRoot`, `GuestStateFile`, `IsSaved`; input is a JSON export the caller supplies, never a live WMI call | P `msdocs:msvm-virtualsystemsettingdata§properties` | `tree::model` (to be written) |
| [open] | A state file is associated with a checkpoint only by an explicit key the format provides; with none known, report "unassociated", do not guess from file names | D `docs/formats.md` | `tree::no_guess` (to be written) |

## M5: diff, validate, compatibility

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [open] | `diff a b`: field-level, stable ordering, ignores declared volatile fields (time stamps, counters), `--json` | D `docs/architecture.md` §Diff | `diff::fields` (to be written) |
| [open] | `validate --target <profile>`: the compatibility matrix as data (CPU features, synthetic features, devices, VMBus interfaces, relids, generation, version) | D `docs/compatibility.md` | `compat::matrix` (to be written) |
| [open] | A refusal always names the first blocker and lists all; a profile that cannot be met is a refusal, never a downgrade | D `docs/compatibility.md` | `compat::refuse` (to be written) |
| [open] | CPUID/feature comparison between source and target: a guest-visible leaf the target cannot present identically is a blocker | L whp-whvgetcapability.md; L TLFS §2.4 | `compat::cpuid` (to be written) |
| [open] | VMBus relid and instance-GUID comparison: a target that offers a different set or relid is a blocker unless the guest is told by rescind/offer | L TLFS | `compat::vmbus` (to be written) |
| [open] | `Msvm_ProcessorSettingData` `LimitProcessorFeatures` and `LimitCPUID` honoured as compatibility inputs | P `msdocs:msvm-processorsettingdata§properties` | `compat::limits` (to be written) |
| [open] | Cross-vendor refusal (the management docs state migration between processors of different vendors is unsupported) | P `msdocs:msvm-processorsettingdata§properties` | `compat::vendor` (to be written) |

## M6: hvworker integration

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [open] | The integration note is reviewed by the `hvworker` owner and each of its proposals is accepted, changed or dropped | D `docs/hvworker-integration.md` | `none: a review, recorded here` |
| [open] | Export from a quiesced `hvworker` guest (VPs stopped, partition time suspended) into `mkstate`, registers + MSRs + xsave + LAPIC + SynIC + memory ranges + device state | L whp-whvsuspendpartitiontime.md; D `docs/hvworker-integration.md` | `none: needs hvworker M6 and a live run` |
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
| [open] | `machinekit-core`: `Limits`, byte cursor, errors, `mkstate` container; no family code, no dependency | D `docs/architecture.md` | `core::tests` (to be written) |
| [open] | `machinekit-whp`: WHP partition state (registers, the six x64 state blobs, properties, migration state machine), pure | L `docs/notes-whp-state.md` | `whp::tests` (to be written) |
| [open] | `machinekit-hyperv-vmrs`: Hyper-V saved state via the dump-provider route; the adapter calling `vmsavedstatedump.dll` is `unsafe` and lives **outside** this workspace in its own package, behind a trait the workspace defines | L SDK headers; D `docs/reference-survey.md` | `none: needs own.lab (the owner supplies the file)` |
| [open] | `machinekit-xen`: Xen HVM save records (`hvm_save_header`, CPU, PIC, IOAPIC, LAPIC, LAPIC regs, PIT, RTC, HPET, …) | U Xen public headers and migration-stream spec, cite only (`own.refs`) | `xen::tests` (to be written) |
| [open] | `machinekit-qemu`: QEMU VMState stream (sections, version ids, subsections) | U QEMU migration docs, cite only (`own.refs`) | `qemu::tests` (to be written) |
| [open] | `machinekit-kvm`: KVM state structs (`KVM_GET_REGS/SREGS/LAPIC/IRQCHIP/PIT2/XSAVE/MSRS…`) | U Linux `api.rst`, cite only (`own.refs`) | `kvm::tests` (to be written) |
| [open] | `machinekit-mem`, `machinekit-chain`: as in `docs/architecture.md` (memory formats; VHDX chain) | D `docs/architecture.md` | `none: see M3, M4` |
| [open] | `machinekit-cli` selects families with Cargo features (`whp`, `hyperv-vmrs`, `xen`, `qemu`, `kvm`, `mem`, `chain`; default: `whp`, `mem`, `chain`); a family not compiled in is reported by name, not as a parse error | D `docs/architecture.md` | `cli::features` (to be written) |
| [open] | A dependency check: no family crate depends on another family crate (a test over `cargo metadata`) | D `docs/architecture.md` | `layout::no_cross_family` (to be written) |
| [open] | hvworker depends only on `machinekit-core` and `machinekit-whp` (and, for export, a sink); nothing else is pulled in | D `docs/hvworker-integration.md` | `none: lives in hvworker` |

## Owner decisions

These are the owner's. Where a default was needed to keep the plan coherent it is named, and no answer makes any
behaviour unsafe.

| Status | Decision | Default until answered |
|---|---|---|
| [open] | `own.ghidra`: may a session analyse the saved-state code paths in `vmwp`, `vmms` and `vid` in the existing Ghidra project `hyperv` (read-only, already analysed with symbols), and may a session import further binaries? | No. M7 does not start. M0 to M6 are unaffected. |
| [answered 2026-12-23] | `own.sdm`: the Intel SDM, AMD APM and chipset datasheets are not in `primarysource`. May the owner supply them, or are architectural claims to stay tagged U? | Moot: these documents are now in `primarysource`; architectural rows cite them. The TLFS is still not there. |
| [open] | `own.live`: may a session read a live WHP partition (a partition `hvworker` created for the purpose, never an existing VM)? | No live access. |
| [answered 2026-12-20] | `own.lab`: will the owner produce a saved-state file of a throwaway VM, created and saved by the owner, for analysis? | **Approved in principle** (the owner's reply, 2026-12-20): the OWNER creates and saves the throwaway VM and supplies the file path. No session creates, saves, resumes or touches a VM. The file stays outside every repository. |
| [open] | `own.format`: the interchange format is machinekit's own (`mkstate`), versioned by this project. Accepted, or should hvworker's own snapshot format lead and machinekit follow? | `mkstate`, with hvworker as the first producer. |
| [open] | `own.scope`: is a cold hand-off (clean shutdown, move VHDX and configuration) an acceptable first answer for hvworker to Hyper-V? | Yes; it needs no state format. |
| [open] | `own.publish`: stay `publish = false`; crate name `machinekit` is free on crates.io (checked 2026-12-20, not reserved). | Unpublished. |
| [open] | `own.pybind`: a Python binding later, as for the other kits? | None. |
| [open] | `own.hvrepo`: where do the export/import hooks live: in `hvworker` (a `hvworker-state` crate) or here behind a trait? | In `hvworker`, behind the trait this project defines. |
| [answered 2026-12-20] | `own.ps`: ask `primarysource` to admit the WHP Learn pages and the Hyper-V TLFS so rows can cite P instead of L? | **Approved in principle** (the owner's reply, 2026-12-20): admit TLFS, WHP and dump-provider pages to `primarysource`. This project does not edit `primarysource`; the request is `docs/primarysource-request.md`. |
| [answered 2026-12-20] | `own.refs`: open-source layouts (Xen HVM save records, KVM `api.rst`, QEMU VMState) as tagged 'as implemented by' sources for M1 in place of the SDM, and dissect.hypervisor as a design reference only (licence unconfirmed)? | **Approved** (the owner's reply, 2026-12-20): M1 may cite Xen, KVM and QEMU layouts as 'as implemented by' sources; cite only, no clone, no download. |
| [answered 2026-12-20] | `own.crates`: structure by family: one crate (and where useful an optional Cargo feature) per machine format or snapshot family, so each is usable alone and hvworker pulls only what it needs. | **Decided** (the owner's reply, 2026-12-20): see `docs/architecture.md`. |
