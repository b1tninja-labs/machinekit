# Architecture

## Crates (created when their first row lands, not before)

One per format family (`own.crates`).

Created when the first `ROADMAP.md` row of the crate lands, not before. `machinekit`, `-core`, `-model`, `-whp`, `-mem`, `-kvm` and `-chain` exist.

| Crate | Holds | Depends on | `unsafe` |
|---|---|---|---|
| `machinekit-core` | `Limits`, byte cursor, errors, `mkstate` container, the `Source`/`Sink` traits | nothing | forbidden |
| `machinekit-model` | the neutral state model (x64 registers, MSRs, LAPIC, I/O APIC, chipset, SynIC, VMBus, device blobs), validators, diff, compatibility data | core | forbidden |
| `machinekit-whp` | WHP partition state: register names, the state blobs, properties, `plan_import`, migration state machine; **no WHP calls** | core, model | forbidden |
| `machinekit-xen`, `machinekit-qemu`, `machinekit-kvm` | readers (and later writers) of those families' state, mapped to the model | core, model | forbidden |
| `machinekit-hyperv-vmrs` | the trait and parsing for Hyper-V saved state; the real adapter over the dump-provider API is a **separate package outside this workspace** | core, model | forbidden (adapter: allowed, separate) |
| `machinekit-mem` | `GuestMemory`, flat/sparse, crash-dump/ELF-core/LiME readers, GVA translation | core | forbidden |
| `machinekit-chain` | VHDX/AVHDX chain and checkpoint tree over `vhdkit` | core | forbidden |
| `machinekit-convert` | conversions between families through the model | core, model, families by feature | forbidden |
| `machinekit-cli` | the `machinekit` binary | everything, by feature | forbidden |
| `machinekit-live` (later, `own.live`) | read-only live WHP reader | core | may need `unsafe`; or reuse the consumer's bindings |

Rules: a family crate never depends on another family crate; a family maps to and from `machinekit-model` only;
conversions live in `machinekit-convert`. Features on the CLI and on `machinekit-convert` are named for the families
(`whp`, `hyperv-vmrs`, `xen`, `qemu`, `kvm`, `mem`, `chain`). An embedder such as hvworker takes `machinekit-core` and
`machinekit-whp` and nothing else. The first rung (M0) is `machinekit-core`; the scaffold crate becomes it.

## Layers

    cli ─ validate / diff / convert ─ model (x64, apic, chipset, synic, vmbus, devices) ─ container (mkstate) ─ cursor + Limits
                    │                                     │
              compatibility data                 GuestMemory ─ translate ─ walkers
                                                          │
                                  sources: mkstate file | flat dump | (later) Hyper-V state | (later) live WHP

Everything above the sources layer is pure: bytes in, typed values out, no clock, no filesystem, no environment.
Tier B (`docs/formats.md` §1) enters as one more source and does not change the model above it.

## Memory

`GuestMemory` reads a guest-physical range and reports holes; flat-dump and sparse-range implementations live in
`machinekit-mem`, with guest-virtual translation over the trait.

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

No function in the library opens a file for writing. `convert` writes a *new* output through a caller-supplied sink, to a
path the caller names, and refuses to write over its input. No code path touches a Hyper-V service, WMI, a VM directory
or a registry. The live reader (later) is a separate crate so the pure crates can be audited as having no I/O.

## CLI (draft)

    machinekit inspect <file>                    section table, manifest, summary
    machinekit validate <file> [--target <profile> [--source <profile>]] [--json]
                                                 all findings; exit 1 if any blocker
    machinekit diff <a> <b> [--json]             field-level differences
    machinekit convert <in> --to mkstate <out>   only for formats whose layout is established
    machinekit mem read <file> <gpa> <len>       hex dump
    machinekit mem translate <file> <cr3> <gva>  page-table walk with each level
    machinekit chain <leaf.avhdx>                parent chain and GUID check

Exit codes: 0 clean, 1 findings, 2 usage or unreadable input. `validate` and `diff` report a corrupt file or a
limit as 2. In `validate`, warnings and `unknown` findings do not change the exit status. `--json` output through a sibling JSON crate if the fit
check passes; otherwise hand-written (row to be added).

## Diff

A state is flattened to ordered `(path, value)` pairs (`vp0.rip`, `vp0.msr.0xC0000080`, `lapic.vp0.irr[3]`,
`vmbus.channel[12].state`). Diff compares paths. A declared volatile set (time stamps, TSC, counters) is ignored unless
`--all`. Opaque blobs compare by length and hash and are reported as such, never silently skipped.

## Validation order

1. container (structure, CRC) → 2. each section's internal consistency → 3. cross-section consistency (memory map covers
every RIP/RSP/CR3 the registers point to; LAPIC mode vs APIC base MSR; SynIC pages inside the memory map) → 4. target
compatibility (`compatibility.md`).
