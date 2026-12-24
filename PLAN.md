# machinekit: parse, inspect, validate, diff and convert VM machine state

Status: **scaffolded 2026-12-20; the model, the `mkstate` container and part of the CLI are built (2026-12-24). No
hypervisor's own format is read yet.** `ROADMAP.md` holds the obligation matrix and
the owner decisions, `docs/sources.md` says what was read and how, `docs/architecture.md` the crate map,
`docs/formats.md` what is known about each file and state blob, `docs/compatibility.md` the migration matrix, and
`docs/hvworker-integration.md` how `hvworker` would export and import state.

## The idea

`machinekit` is a **general tool for VM machine state** (owner decision `own.general`, 2026-12-24). It targets several
hypervisors and snapshot formats (Hyper-V, WHP, Xen, QEMU, KVM, memory dumps) and, where it can be done honestly,
migrating a machine's state between them. It stands alone and is not part of any one monitor.

The hand-off that started it is one use: the owner runs two hosts for the same kind of guest, Hyper-V's own `vmms` /
`vmwp` worker and `hvworker` (a separate project), a user-mode monitor on the Windows Hypervisor Platform (WHP). The
wish there is to suspend in one and resume in the other, and to be told before anything is resumed what the saved
machine contains and whether the other side can take it. The same questions apply to any pair of hypervisors.

`machinekit` is a Rust library and a CLI, read-only by construction:

1. **parse** machine state into typed, bounded structures (CPU registers and MSRs, local APIC, I/O APIC, legacy
   chipset, SynIC and synthetic timers, VMBus channel and GPADL state, memory map and memory pages);
2. **inspect** it, including memory-forensics style reads (guest-physical reads, page-table walks, kernel-structure
   listing) over a saved image or, later, a live WHP partition;
3. **validate** it (internal consistency, then against a target: can this host and this worker accept it);
4. **diff** two states field by field (the main tool for finding what a worker leaves out);
5. **convert** between the formats it understands, **only for formats whose layout is established**.

It is not a hypervisor, does not run, resume, delete or modify any VM, and does not talk to `vmms`.

## What is knowable, and what is not (the central finding)

Read of 2026-12-20 (details and refs in `docs/sources.md`):

| Layer | Documented? | Consequence |
|---|---|---|
| VHDX and AVHDX (the disk, its differencing chain, parent locators, log) | **Yes**: `[MS-VHDX]` in `primarysource`. Sibling `vhdkit` already reads it. | Reuse `vhdkit`. Chain validation is buildable now. |
| The VM configuration as the management API sees it (`Msvm_VirtualSystemSettingData`: file roots, snapshot tree, `IsSaved`, `Version`, generation, snapshot types) | **Yes**: `msdocs` pages. | The *index* of a VM's files and its checkpoint tree is buildable from the WMI view, without parsing the files. |
| The on-disk files themselves: `.vmcx`, `.vmrs`, `.vmgs`, `.vmrs` per checkpoint | **No page found.** `[MS-HVRS]` covers only the SMB hosting of these files, not their layout. | The byte layout of the saved-state files is **undocumented**. Evidence would have to come from Ghidra analysis of `vmwp`, `vmms` and `vid` (owner decision `own.ghidra`). Nothing here is claimed. |
| What a guest-visible partition consists of (Hyper-V TLFS) | **Yes**: in `primarysource` since 2026-12-23 (`tlfs-6.0b`, `msdocs:tlfs-*`). | Some rows still cite local copies. |
| WHP's own state accessors and its partition-migration group (`WHvStartPartitionMigration` and four siblings) | **Yes**: `msdocs:whp-*` in `primarysource` since 2026-12-23. | The state `hvworker` can read and write is fully specified at the API level; the *blob formats* of the interrupt-controller and nested state are only partly given. |
| The memory image (is it a flat file, a page list, compressed, in the `.vmrs`?) | **Unknown.** | `own.ghidra`, or a lab capture the owner makes. |

So the plan is two-tier. **Tier A is buildable from documentation alone** (VHDX chain, WMI-visible configuration index,
WHP state structures, x86 architectural state, memory forensics over a raw dump, a machinekit-defined interchange format).
**Tier B needs evidence that does not exist yet** (reading or writing Microsoft's `.vmrs`). Tier B is not started and no
row claims it works.

## The hand-off, in one sentence each

The first pair worked through. Other pairs go through the same neutral model (`docs/architecture.md`).

- **Hyper-V to hvworker.** Needs a parse of Microsoft's saved state (Tier B), a translation to what WHP accepts
  (`WHvSetVirtualProcessorRegisters`, `WHvSetVirtualProcessorState`, `WHvMapGpaRange` with the memory pages) and a way for
  `hvworker` to reconstitute its emulated devices from the saved device state. Hard, and gated on `own.ghidra`.
- **hvworker to Hyper-V.** Needs `hvworker` to write something Hyper-V's `vmwp` will accept as a saved state. That is a
  writer for an undocumented format that the Microsoft worker validates; it is the least likely direction to be possible
  and the plan does not promise it. A more plausible route for the reverse direction is **cold hand-off**: shut the guest
  down cleanly and move the VHDX and the configuration, which needs no machine state at all.
- **hvworker to hvworker (and any WHP host to another).** Tier A entirely: `hvworker` exports with the documented WHP
  accessors into a machinekit snapshot, and imports it. This is the first thing that can be built and proven, and it
  gives the validators and diff their first real input.

## Milestones (rungs; each is a set of `ROADMAP.md` rows)

| Rung | Content | Needs |
|---|---|---|
| **M0** | Workspace; bounded reader primitives (`Limits`, byte cursor); the machinekit snapshot container (own format, versioned, checksummed) and its parser with hostile-input tests; `machinekit inspect` on a synthetic fixture. | nothing |
| **M1** | The architectural state model: x86-64 register file and MSR set, XSAVE area header and component map, local APIC register page, I/O APIC redirection table, PIC/PIT/RTC register state. Validation rules from the Intel SDM/AMD APM *as read*, not from memory. | primarysource has no SDM; owner decision `own.sdm` |
| **M2** | WHP state mapping tables: every `WHV_REGISTER_NAME` and state type to the model and back; a pure `plan` that lists what an import would set and in what order. Still no WHP calls. | local WHP Learn copies |
| **M3** | Memory: a `GuestMemory` trait, flat-dump and sparse-range implementations, GVA translation (4-level and 5-level paging, PAE, large pages) over it, `machinekit mem read/translate/walk`. | architectural paging as read |
| **M4** | VHDX chain: open an AVHDX chain through `vhdkit` with a caller-supplied opener, validate parent GUIDs and locator, report which checkpoint a state file belongs to. | `vhdkit` |
| **M5** | `diff` and `validate --target <profile>` with the compatibility matrix as data. | M1 to M4 |
| **M6** | `hvworker` side: export and import through machinekit (`docs/hvworker-integration.md`); a hvworker-to-hvworker round trip proved on a real guest. | an `hvworker` session, owner go-ahead |
| **M7** | Tier B: read-only parse of Microsoft saved state, in the order the Ghidra evidence allows. | `own.ghidra` answered yes |

The first implementation rung is **M0**: the smallest slice that has a failing-then-passing test and no dependency on any
unanswered decision. The report that accompanies this plan says so.

## Structure: one crate per format family (decided 2026-12-20, relayed from the owner)

`machinekit-core` (container, `Limits`, cursor) plus one crate per machine-state family: WHP, Hyper-V saved state (via the
dump-provider API, its `unsafe` adapter outside this workspace), Xen HVM records, QEMU VMState, KVM; with `-mem`,
`-chain`, `-convert` and `-cli`. Families depend on core and the neutral model only, never on each other; the CLI and
`-convert` select families by Cargo feature; hvworker takes core and WHP only. See `docs/architecture.md`, `ROADMAP.md` M8.
Open-source layouts (Xen, KVM, QEMU) are cited as 'as implemented by' references (`own.refs`), not cloned or copied.
The owner saves any throwaway VM and supplies the file path outside every repository (`own.lab`); no session touches a VM.

## What this project does not do

No running, resuming, deleting or modifying of any Hyper-V VM, file or service. No elevation. No writes outside a
temporary directory in tests. No download. No import into the Ghidra project without the owner's yes. No live WHP
partition is created by this repository until M2 has landed and the owner has agreed to the first live read (`own.live`),
and that read is by `hvworker`, not by `machinekit`.

## Relationship to siblings

| Sibling | Use |
|---|---|
| `vhdkit` | VHDX/AVHDX reader and chain. Reuse by path dependency, after a line in `ROADMAP.md` (row `chain.vhdkit`). |
| `hvworker` | The consumer and producer of WHP-side state. Read-only reference here; the integration note is a proposal for that repository. |
| `hyperward`, `hyperward-rs` | Control plane. `machinekit` could supply the `IsSaved` / checkpoint-tree view later; no dependency now. |
| `symsrvkit`, `pekit` | Kernel-structure listing (M3) needs symbols and PE headers of the guest kernel. Possible later use; no dependency now. |
| `jsoncore` | Probably the JSON for the CLI's `--json`; to be checked by a fit-check row, not assumed. |
