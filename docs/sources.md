# Sources: what was read, and how

Read 2026-12-20 by the session that created this project. Nothing was run on the host, no Hyper-V file was opened, and
nothing was downloaded.

## In `primarysource` (cite by ref)

| Ref | Read | Used for |
|---|---|---|
| `openspecs:MS-VHDX§2.6.2.6.3`, `§2.6.2.1`, `§2.5`, `§2.5.1.1`, `§2.3`, `§2.2.3` | search snippets only (the sibling `vhdkit` read the specification in full and has real-image evidence, `vhdkit`'s `docs/sources.md`) | parent locator, has-parent flag, differencing block states, log, region table |
| `openspecs:MS-HVRS§1` | read | saved-state files may be hosted on SMB 3; no layout |
| `msdocs:msvm-virtualsystemsettingdata§properties` | read in full | file roots, `IsSaved`, snapshot types, `Parent`, `VirtualSystemType`, generation, `Version`, MMIO gaps, `Architecture` |
| `msdocs:msvm-processorsettingdata§properties` | search hit only | `LimitCPUID`, `LimitProcessorFeatures`, the different-vendor statement. **Re-read the full page before a row is closed.** |
| `msdocs:msvm-concretejob§properties` | search hit only | snapshot job types 70 to 73 |
| `msdocs:msvm-computersystem` | searched; the enabled-state table was not found by the query | **to read** before a saved-state row cites a state value |

## Searched and not found in `primarysource`

`openspecs_search` for "virtual machine saved state file", "Hyper-V live migration saved state": no format document
(`MS-HVRS` is the only hit, see above). `msdocs_search` for `WHvGetVirtualProcessorState`, `WHvSuspendPartitionTime`,
"virtual processor state type local APIC xsave synic", "Hyper-V checkpoints .vmrs .vmgs .vmcx": no WHP page and no saved-state
page. **So on that date the WHP documentation and the Hyper-V TLFS were not in `primarysource`** (both were on 2026-12-23), and the `.vmrs`/`.vmgs`/`.vmcx`
layouts are in no collection. Asking `primarysource` to admit the WHP Learn pages and the TLFS is a clean improvement for
every sibling (decision `own.ps`).

## Local files (tag L): owner's disk, read-only

| Path | What |
|---|---|
| Local copies, `whp-*.md` | Learn copies (`updated_at: 2026-06-11`) of the WHP API pages: `whp-whvgetvirtualprocessorstate.md`, `whp-whvsetvirtualprocessorstate.md`, `whp-whvgetvirtualprocessorinterruptcontrollerstate2.md`, `whp-whvstartpartitionmigration.md`, `whp-whvacceptpartitionmigration.md`, `whp-whvcompletepartitionmigration.md`, `whp-whvcancelpartitionmigration.md`, `whp-whvsuspendpartitiontime.md`, `whp-whvresumepartitiontime.md`, `whp-whvvirtualprocessordatatypes.md`, `whp-whvpartitionpropertydatatypes.md`, `whp-whvreadgparange.md`, `whp-whvtranslategva.md`, `whp-whvquerygparangedirtybitmap.md`. Pages read in full for this plan: the first six. Copy what a row depends on before closing it. |
| Windows SDK 10.0.26100.0 `WinHvPlatform.h`, `WinHvPlatformDefs.h` | the type definitions (not re-read here) |
| TLFS 6.0b and "Requirements for Implementing the Microsoft Hypervisor Interface" | local copies; summarised second-hand, not re-read here |
| `hyperward`'s `docs/real-host-verification.md` | the only evidence about `.vmcx` here: the host exports it |
| `vhdkit`'s `PLAN.md` | the sibling reader to reuse |

## Not read, on purpose

- The contents of any Hyper-V VM, configuration, checkpoint or saved state on this host. The host's data directories were
  not listed or opened.
- Intel SDM, AMD APM and x86 chipset datasheets: not available on 2026-12-20; in `primarysource` (`intel`, `amd`, `x86platform`) on 2026-12-23, and `machinekit-model` and `machinekit-mem` cite them.
- Any Ghidra program: the project `hyperv` is reported to hold `vmwp`, `vmms` and `vid` with symbols.
  Using it for the saved-state paths is `own.ghidra` and is not started.

## Method for promoting a tag

U → P: find the page in `primarysource`, cite its ref and the hash `*_cite` prints. U → L: copy the local file's relevant
passage's path and heading. G → documented: a note under `docs/analysis/` with function names, addresses and the build
(file version, PDB GUID and age) it was read from; no decompiled code is copied into the repository, only findings.

## Research notes added 2026-12-20

`notes-msdocs-reread.md` (management pages re-read in full), `notes-whp-state.md` (WHP register and state-blob tables, gaps G1 to G15) and `reference-survey.md` (public reference material ranked by cost; headline: Microsoft's saved-state dump provider API reads CPU and memory from a `.vmrs`). Web pages in the survey were read through a summarising fetch, so its details are marked unverified.
