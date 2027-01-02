# Architecture

## Crates (created when their first row lands, not before)

One per format family (`own.crates`).

Created when the first `ROADMAP.md` row of the crate lands, not before. `machinekit`, `-core`, `-model`, `-whp`, `-mem`, `-kvm`, `-chain` and `-convert` exist.

| Crate | Holds | Depends on | `unsafe` |
|---|---|---|---|
| `machinekit-core` | `Limits`, byte cursor, errors, `mkstate` container | nothing | forbidden |
| `machinekit-model` | the neutral state model (x64 registers, MSRs, LAPIC, I/O APIC, chipset, SynIC, VMBus, device blobs), validators, diff, compatibility data | core | forbidden |
| `machinekit-whp` | WHP partition state: register names, the state blobs, properties, `plan_import`, migration state machine; **no WHP calls** | core, model | forbidden |
| `machinekit-xen`, `machinekit-qemu`, `machinekit-kvm` | readers (and later writers) of those families' state, mapped to the model | core, model | forbidden |
| `machinekit-hyperv-vmrs` | the trait and parsing for Hyper-V saved state; the real adapter over the dump-provider API is a **separate package outside this workspace** | core, model | forbidden (adapter: allowed, separate) |
| `machinekit-mem` | `GuestMemory`, flat/sparse, ELF-core reader, GVA translation (crash-dump and LiME readers are not built) | core | forbidden |
| `machinekit-chain` | checkpoint tree from a JSON export; with feature `vhdx`, the VHDX/AVHDX chain check over `vhdkit` | core; `vhdkit` with `vhdx` | forbidden |
| `machinekit-convert` | conversions between families through the model | core, model, families by feature | forbidden |
| `machinekit` (`crates/machinekit`) | the command line | core, model, and the crates its features name | forbidden |
| `machinekit-live` (later, `own.live`) | read-only live WHP reader | core | may need `unsafe`; or reuse the consumer's bindings |

Rules: a family crate never depends on another family crate; a family maps to and from `machinekit-model` only;
conversions live in `machinekit-convert`. Features on the CLI and on `machinekit-convert` are named for the families
(`whp`, `hyperv-vmrs`, `xen`, `qemu`, `kvm`, `mem`, `chain`). The CLI today is `crates/machinekit`, with features
`whp`, `kvm`, `mem` and `chain` (default: all but `kvm`); the others get a feature with their crate. An embedder such as hvworker takes `machinekit-core` and
`machinekit-whp` and nothing else. The first rung (M0) is `machinekit-core`; the scaffold crate becomes it.

## Layers

    cli ─ validate / diff / convert ─ model (x64, apic, chipset, synic, vmbus, devices) ─ container (mkstate) ─ cursor + Limits
                    │                                     │
              compatibility data                 GuestMemory ─ translate ─ walkers
                                                          │
                                  sources: mkstate file | flat dump | (later) Hyper-V state | (later) live WHP

Everything above the sources layer is pure: bytes in, typed values out, no clock, no filesystem, no environment.
Tier B (`docs/formats.md` §1) enters as one more source and does not change the model above it.

## Conversion

`machinekit-convert` is a library with features `whp` and `kvm` (both on by default). `convert(source, target, limits)`
returns the output, the machine in the neutral model and a report. The neutral machine is `mkstate`'s `MachineState`
plus the I/O APIC, the two PICs, the PIT and the RTC, which `mkstate` has no section for. SynIC pages, VMBus and guest
memory are not part of it; the two SynIC pages ride along as `mkstate` blobs of kinds 3 and 4. `limits` are applied to the
whole input before any of it is converted.

| Source | To `mkstate` | To WHP register values |
|---|---|---|
| neutral machine or `mkstate` file | chipset parts reported | APIC page, XSAVE area, blobs, sections, chipset reported |
| WHP (`plan::ImportSource`) | registers, MSRs, SynIC pages and XSAVE area carried; kept registers, other state blobs, properties and memory reported | the same, through the model |
| KVM structures | registers, MSRs, APIC page, XSAVE bytes carried; the reader's gaps, CPUID entries and chipset reported | registers and MSRs carried; the rest reported |

No other target has a writer: KVM (readers only), Xen, QEMU and Hyper-V saved state are refused before anything is
read. A structure or chip a KVM source does not supply is a `NotSupplied` entry. No page gives a layout for any WHP state
blob. `machinekit_whp::blobs` reads the SynIC pages and `XsaveState` on the inference that they have the published
layouts, and the report says so; `SynicTimerState`, `InterruptControllerState2` and `NestedState` stay bytes. No state
blob is written. A WHP processor without a register file is not written at all. MSRs are matched by index; their order is
kept by `mkstate` and not promised by the WHP output. A report entry that carries bytes holds the value; for chipset
parts the returned machine holds it.

## Memory

`GuestMemory` reads a guest-physical range and reports holes; flat-dump and sparse-range implementations live in
`machinekit-mem`, with guest-virtual translation over the trait.

`ElfCoreMemory` reads an ELF core file from the caller's bytes, and `ElfCoreSource` from a `ReadAt` source the caller
supplies (a length and an exact read at an offset; the library opens no file). Both run the same checks. `p_paddr` of
each `PT_LOAD` header is taken as the guest-physical address, which is assumed: the gABI leaves core file contents
unspecified, and nothing in a file says whether it is a dump of physical memory or of a process. Bytes a segment has in
memory but not in the file are holes. Segments may overlap in physical addresses where at every shared address both
hold the same file byte or neither holds one; any other overlap is refused, so no byte is picked over another. That
rule is this project's own and rests on the file's bytes, not on a producer. **Verified**: the header layout, against
the gABI. **Assumed**: the meaning of `p_paddr`. **Not known**: what Linux kdump or QEMU write there, including any
value for "no physical address" (none is treated specially) and whether their ranges overlap, because their sources are
not imported into `primarysource` (`ROADMAP.md`). `machinekit mem` uses `ElfCoreSource` (§CLI). There is no reader for
Windows crash dumps or LiME files, for want of a layout to cite (`ROADMAP.md` M8).

`ElfCoreSource` reads the ELF header, section header 0 when the program-header count is there, and each program header
into fixed buffers, so no allocation grows with the file; the segment and range lists are bounded by `max_count` and
the allocation limits, and the size of the source by `max_input`. Overlapping segments are compared as fully as by
`ElfCoreMemory`, under the same work bound (the file length plus the program-header count, in compared bytes), 8 KiB
from each side at a time; segments that name the same place in the file are not read for it. A file built of overlaps
can therefore make opening read up to about twice its length. Segment bytes are otherwise read only when asked for.
Unlike bytes held in memory, the source can change after it was checked, which the reader does not detect (a file that
shrank fails the read): the caller must give it a file that nothing is writing. A read that fails returns an error,
zeroes the buffer and keeps the cause in `failure`; it is never reported as a hole.

## Bounds

Input is hostile (a state file can come from anywhere, and guest memory is guest-controlled). So:

- every collection read takes its maximum from `Limits` (bytes consumed, element count, nesting depth, total allocation)
  before it allocates, and the error names the limit;
- a byte cursor returns `Result`, never indexes unchecked, and every error carries the field name and absolute offset;
- page-table walks bound the number of levels and the number of entries visited and detect a cycle in a recursive map;
- no parser trusts a length field larger than the bytes that remain;
- tests include truncation at every prefix of a valid fixture, and a bit flip in every byte of a small one.

This is the habit of the sibling Rust readers (`vhdkit`, `cabkit`); `vhdkit` is the reference for the allocation probe.

## Read-only

No function in the library opens a file for writing: `machinekit-convert` returns bytes, and `machinekit-chain` takes
the caller's `ByteSource`s and opens nothing. The one command that writes a
file is `machinekit convert` (§CLI), to a path the caller names, and it refuses to write over its input. No code path
touches a Hyper-V service, WMI, a VM directory or a registry. The live reader (later) is a separate crate so the pure
crates can be audited as having no I/O.

## CLI (draft)

    machinekit inspect <file>                    section table, manifest, summary
    machinekit validate <file> [--target <profile> [--source <profile>]] [--json]
                                                 all findings; exit 1 if any blocker
    machinekit diff <a> <b> [--json]             field-level differences
    machinekit convert <in> --to mkstate <out> [--force] [--json]
                                                 only for formats whose layout is established
    machinekit mem read <file> <gpa> <len> [--format raw|elf] [--base <gpa>]
                                                 hex dump
    machinekit mem translate <file> <cr3> <gva> [--format raw|elf] [--base <gpa>] [paging options]
                                                 page-table walk with each level
    machinekit chain <leaf.avhdx> [<parent> ...] parent chain and GUID check

Built: `inspect`, `validate`, `diff`, `convert`, `mem` (feature `mem`) and `chain` (feature `chain`). `machinekit
<family> ...` for a family with no command, and any of the built commands given a `.vmrs` file, say which family is not
available and exit 2.

`chain` takes every file of the chain from the command line, the leaf first, then each parent, nearest first, and opens
only those, read-only. A parent locator holds paths; they are printed (escaped and cut to a bound) and their last
component is compared with the supplied file names, but none is followed. A link holds when the `DataWriteGuid` of the
next file's header is the child's `parent_linkage` or `parent_linkage2` (`openspecs:MS-VHDX§2.6.2.6.3`). `vhdkit`
observed that a child Windows made and nothing wrote to has its parent's `DataWriteGuid`, so GUIDs alone cannot order
such files; the recorded file name decides, and where it does not, the order given is taken and a note says so. A
Virtual Disk ID or virtual size that differs is a note, not a problem. Every problem is listed, not only the first.
Exit 0 for an intact chain, 1 for any problem (a file that is not a VHDX included), 2 for usage, more than 64 files or
a file that cannot be opened. The checkpoint tree has no command.

`mem` takes a flat dump or an ELF core file. Without `--format`, a file whose first four bytes are the ELF magic is
read as a core file and any other as a flat dump; `--format raw` reads an ELF file as bytes, `--format elf` insists on
a core file, and a file that fails as a core file is never read as a flat dump instead. In a core file `p_paddr` is
**assumed** to be the guest-physical address (§Memory); `--base` belongs to a flat dump and is refused with a core
file. Neither kind of file is loaded whole: each read seeks to what it needs, after the headers of a core file have
been checked (§Memory). A core file may be at most 64 GiB (`Limits::max_input` by default) and no option raises that; a
flat dump has no such bound. One `mem read` prints at most 16 MiB. `mem read` shows a missing byte as `??` and names
each hole by address and length on standard error. `mem` exits 0, 1 when bytes are missing, the address has no
translation, or a core file is corrupt or past a limit, and 2 for usage (including a longer `mem read` than it prints)
or a file that cannot be read.

Exit codes: 0 clean, 1 findings, 2 usage or unreadable input. `validate` and `diff` report a corrupt file or a
limit as 2. In `validate`, warnings and `unknown` findings do not change the exit status. `--json` output through a sibling JSON crate if the fit
check passes; otherwise hand-written (row to be added).

`convert` reads an `mkstate` file and writes a new one in this project's canonical layout (sections 3, 4 and 5 first,
then the others in their order, bodies with no gaps; an input with bytes that belong to no section, or with a state
section of no record, is refused as corrupt, `docs/formats.md` §4). It
is the only input and the only target: the other sources of `machinekit-convert` have no file form, its WHP target is
register values, and `--to whp`, `kvm`, `xen`, `qemu` or `hyperv-vmrs` is refused by name. It works with every feature
set. It prints the loss report, one line per entry and a summary, or with `--json` one object (`input`, `output`, `to`,
`length`, `entries`, `assumptions`, `losses`). It exits 0 when nothing was lost, 1 when the output **was written** and
the report has a loss (`LossKind::is_loss`; notes such as `Assumed` do not count), and 2, with no output written, for
a usage error, an unreadable or corrupt input, a limit, a refused destination or a failed write or report. No `mkstate`
input loses anything today, so the command does not yet exit 1.

The input is never written over, `--force` or not: an output that resolves to the same path, or is the same file
(device and inode on Unix; on Windows, where stable `std` has no file id, the same size, creation time and write time),
is refused. Any other existing output is refused without `--force`; a directory is always refused. The output is
written under a temporary name in its directory and then linked (with `--force`, renamed) into place, so a symbolic or
hard link at the destination is replaced and the file it named is left alone. On a file system without hard links the
output is created directly, and removed again if that write fails.

## Diff

A state is flattened to ordered `(path, value)` pairs (`vp0.rip`, `vp0.msr.0xC0000080`, `lapic.vp0.irr[3]`,
`vmbus.channel[12].state`). Diff compares paths. A declared volatile set (time stamps, TSC, counters) is ignored unless
`--all`. Opaque blobs compare by length and hash and are reported as such, never silently skipped.

## Validation order

1. container (structure, CRC) → 2. each section's internal consistency → 3. cross-section consistency (memory map covers
every RIP/RSP/CR3 the registers point to; LAPIC mode vs APIC base MSR; SynIC pages inside the memory map) → 4. target
compatibility (`compatibility.md`).
