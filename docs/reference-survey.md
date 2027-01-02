# Reference survey: what can be read before live data or Ghidra

Survey of 2026-12-20. Research only: `primarysource` was searched, public web pages were read, and the Windows SDK
10.0.26100.0 headers on the owner's disk were read (public SDK files, not Hyper-V data). Nothing was downloaded, no repository
was cloned, no Hyper-V file or service was touched, no Ghidra program was opened.

Tags are those of `formats.md`: **P** = in `primarysource`, **L** = local file on the owner's disk, **U** = unconfirmed,
**G** = needs Ghidra. This file adds **W** = a public web page read in this session (URL given), and **W?** = named by a
search result or a page listing but **not read**: treat as a lead, verify before a row cites it. Licences marked "check" were
not read; no code from any candidate is to be copied or vendored before its licence is read (`AGENTS.md`: a dependency needs a
reason in the commit message).

## Second pass, 2026-12-23: what the new `primarysource` collections changed

`primarysource` gained `hvspec` (TLFS 6.0b), `intel`, `amd`, `x86platform`, `smbios`, `linuxsrc`, `linuxdoc`, `linuxhv`,
`qemusrc`, `qemuspecs` and `sdkheaders`, and `msdocs` now serves the WHP pages. Four research passes read them. **Where this
section disagrees with a later one, this section is right.** Nothing here moves a `ROADMAP.md` row by itself.

### Now citable (P)

`sdm` = Intel 325462 v093; `apm-2` = AMD 24593 rev 3.46; `tlfs-6.0b` is Feb 2020. TLFS tables extract badly: check bit
layouts against the PDF.

| Rows | Refs (opening or relevant part read) |
|---|---|
| Register file | `sdm§vol1.3.4`, `§vol3.2.4`, `§vol3.2.5`, `§vol3.3.4.3`, `§vol3.20.2.3`, `§vol3.20.2.4`; `apm-2§vol2.3.1.7` (EFER) |
| MSR table | `sdm§vol4.msr.IA32_EFER`; `apm-2§vol2.A.1`; `tlfs-6.0b§19` |
| XSAVE, CPUID 0xD | `sdm§vol1.13.2`, `§13.4.1` to `§13.4.3`, `§vol1.CPUID.0DH.00H`; `apm-2§vol2.11.5.3` |
| Local APIC | `sdm§vol3.13.4.1`, `§13.4.3`, `§13.5.1`, `§13.12.5.1`; `apm-2§vol2.16.3.2`, `§vol2.16.5` |
| I/O APIC, PIC, PIT, RTC, HPET | `ioapic-82093aa` §3.2; `8259a`; `82c54`; `m48t86` (stand-in: no MC146818 sheet found); `pch-200-vol2§25.1.2`, `§29.1.15` (ELCR), `§30.1` (its index 0Ch/0Bh text is wrong: use `m48t86`); `hpet-1.0a§2.3.1` |
| Paging and validation | `sdm§vol3.5.1.1`, `§5.3` to `§5.6`, `§12.8.5`, `§3.4.5`; `apm-2§vol2.5`, `§15.5.1` (illegal states). `sdm§vol3.29.3.1.1` is VM-entry checks, not bare architecture |
| SMBIOS, MP, e820 | `dsp0134§5.2`, `§6.1.2` (SMBIOS 3.10.0); `mp-spec-1.4§4`; `uefi:acpi-6.6§15`, `§15.1`; `multiboot:multiboot§3.3` |
| SynIC, synthetic timers | `tlfs-6.0b§11.8`, `§11.10`, `§12.5` |
| Partition-wide Hyper-V state | `tlfs-6.0b§2.4`, `§2.6`, `§3.13`, `§4.2`, `§7.8`, `§12.7` |
| M2 and M3 WHP rows | `msdocs:whp-*`: register names (`whp-whvvirtualprocessordatatypes`), state types, `whvsetuppartition`, partition properties, `whvgetcapability`, migration start/accept, `whvtranslategva`, `whvreadgparange`, `whvsuspendpartitiontime` |
| Guest side of VMBus | `linuxhv:hibernation`, `linuxhv:vmbus`; `linuxsrc:include/linux/hyperv.h@ffc253263a13` and `drivers/hv` (`connection.c`, `channel.c`, `channel_mgmt.c`, `hyperv_vmbus.h`, `ring_buffer.c`), as implemented by |
| KVM structs and API | `linuxdoc:arch/x86/include/uapi/asm/kvm.h@ffc253263a13`, `linuxdoc:virt/kvm/api@ffc253263a13` (v6.6) |
| ELF notes, vmcoreinfo | `elf:gabi§5.pheader.note-section`, `linuxdoc:admin-guide/kdump/vmcoreinfo@ffc253263a13`, `qemuspecs:vmcoreinfo` |

### Findings that change the plan

- **`InterruptControllerState2` has a layout lead.** QEMU v11.2.0 `target/i386/whpx/whpx-apic.c` writes it as an APIC
  register page: 256 slots of 16 bytes (a `u32` then padding), slot = APIC offset / 0x10 (ID 0x2, ISR 0x10, TMR 0x18,
  IRR 0x20, ICR 0x30, LVT from 0x32, initial count 0x38, divide 0x3E). The `mshv-bindings` crate has a different, flat `u32`
  struct (`hv_local_interrupt_controller_state`) for the Linux root interface: do not assume they are the same bytes. Both
  are **W** (summarised fetch of an unpinned or unimported file); confirm against an `hvworker` capture.
- **WHP register codes differ from TLFS register codes** (RAX is 0 in WHP, 0x00020000 in the TLFS). Keep two tables.
- **Synthetic MSRs exceed `0x40000000..0x400000FF`** (`tlfs-6.0b§19` also lists 0x40000100 and up and 0x40001080 and up).
- **No STIMER registers were seen in the WHP x64 register enum**; timers go through `SynicTimerState`, whose layout the page
  does not give. Linux `hvhdk.h` has `hv_synthetic_timers_state` (four timers: config, count, adjustment, expiry), **W**.
- **Changed VMBus relids are normal for a Linux guest that hibernates**: it matches devices by class and instance GUID. This
  says nothing about moving live memory, where nothing re-offers.
- **QEMU's `vmbus.c` VMState** lists what a host side saves per channel: version, GPADL list with frame numbers, ring GPADL and
  send offset, offer and channel state, queued messages (**W**). It is the best field list found for the M1 VMBus row.
- **WHPX import order** (`whpx-all.c`): partition properties, `WHvSetupPartition`, memory; then TSC, XCR0, XSAVE, the bulk
  register set, APIC base, interrupt-controller state. No SynIC or timer restore was seen there.
- **x86 ELF dump notes** are in QEMU `target/i386/arch_dump.c` (`CORE` NT_PRSTATUS plus a `QEMU` CPU-state note), **W**.
- **Xen headers** are MIT: `public/arch-x86/hvm/save.h`, magic `0x54381286`, version 1, typed records (CPU 2, PIC 3, IOAPIC 4,
  LAPIC 5, LAPIC regs 6, PIT 10, RTC 11, Viridian 15 and 17, XSAVE 16, MSR 20), **W**.

### Still missing

- The VM Saved State Dump Provider pages and the VMBus kernel-mode client library pages are not in `msdocs`.
- `sdkheaders` refuses until the owner accepts Microsoft's terms (`PRIMARYSOURCE_SDKHEADERS_ACCEPT_TERMS`); it was not set.
- `linuxsrc` imports no `include/hyperv` or `drivers/hv`; `qemusrc` imports no migration, APIC, VMBus or WHPX file, and
  `qemuspecs` has no migration document. Those rows stay **W** until the paths are added. (Since then the guest
  VMBus files named above have been read in `linuxsrc`; `include/hyperv` was not looked for again.)
- VMBus host protocol and GPADL table: not in the TLFS. Windows kernel structure layouts: still U.
- `.vmrs`, `.vmgs`, `.vmcx` byte layouts: nothing new. M7 layout rows stay G.

## 0. The headline finding

**Microsoft ships a documented API that reads a `.vmrs` saved state: the VM Saved State Dump Provider.** It is the supported
way to get CPU registers and guest memory out of a saved state or checkpoint without knowing the file layout.

- Header files are in the owner's SDK: `C:\Program Files (x86)\Windows Kits\10\Include\10.0.26100.0\um\vmsavedstatedump.h` and
  `vmsavedstatedumpdefs.h`; import library `Lib\10.0.26100.0\um\x64\vmsavedstatedumpprovider.lib`. **L** (read in this session).
- Learn pages: `https://learn.microsoft.com/en-us/virtualization/api/vm-dump-provider/vm-dump-provider` and per-function pages
  under `.../vm-dump-provider/reference/`. **W** (index, `LoadSavedStateFile`, `GetGuestPhysicalMemoryChunks`,
  `GetRegisterValue` read). Learn lists the library as `ComputeCore.ext` and the minimum as Windows 10 1607 / Server 2016; the
  Learn index says the API "abstracts away the format".
- Functions (from the header and the index): `LocateSavedStateFiles` (VM name and optional snapshot name to BIN, VSV or VMRS
  paths), `LoadSavedStateFile` (a VMRS path to a handle), `ApplyPendingSavedStateFileReplayLog` (**opens read-write exclusive;
  never call it**), `GetVpCount`, `GetArchitecture`, `GetPagingMode`, `GetRegisterValue`, `GetGuestPhysicalMemoryChunks`,
  `ReadGuestPhysicalAddress`, `GetGuestRawSavedMemorySize`, `ReadGuestRawSavedMemory`,
  `GuestPhysicalAddressToRawSavedMemoryOffset`, `GuestVirtualAddressToPhysicalAddress`, `ReleaseSavedStateFiles`.
  The Learn index also names `LoadSavedStateFiles` (plural), which is not in the local header: check before use.
- What it exposes of CPU state (`REGISTER_ID` in `vmsavedstatedumpdefs.h`, x64 part, read): RAX..R15, RIP, RFLAGS, XMM0-15,
  FP/MMX0-7, FP control/status, XMM control/status, CR0/2/3/4/8, EFER, DR0-3/6/7, ES/CS/SS/DS/FS/GS/LDTR/TR with hidden state
  (base, limit, selector, attributes), IDTR, GDTR. Also `PAGING_MODE`, `VIRTUAL_PROCESSOR_ARCH` (x86, x64, Armv8),
  `VIRTUAL_PROCESSOR_VENDOR`, `GUEST_OS_INFO`, and `GPA_MEMORY_CHUNK` (start page index, page count).
- What it does **not** expose (nothing in the header): MSRs, the local APIC, I/O APIC, PIC, PIT, RTC, SynIC, synthetic timers,
  XSAVE beyond XMM, VMBus, any device state. So it gives the **CPU core and the memory**, not the chipset.
- Consequences: (a) a read-only route to `ROADMAP.md` M7 rows 1, 2 and 4 *for the CPU and memory part* without `own.ghidra`;
  (b) it needs an owner-supplied saved state (`own.lab`): **the DLL must not be pointed at a VM on this host**; (c) it is a
  Windows DLL called over FFI, and this workspace forbids `unsafe`, so the adapter cannot live in the `machinekit` crate: it is
  a separate tool (small, outside the workspace or in `hvworker`) that writes a raw or sparse dump plus a JSON register file
  that `machinekit` reads; (d) whether `LoadSavedStateFile` opens the file read-only, shares it, or takes a lock is **not
  stated** by the pages read: it is an unmeasured fact, to be settled on the owner's throwaway file only; (e) the header
  documents `.bin`/`.vsv` (older format) through `LocateSavedStateFiles`, but `LoadSavedStateFile` takes a VMRS path only.
- Promotes: M7 "read-only parse of a saved-state file the owner supplies" from G to **L (SDK header) + a measurement**, for
  registers and memory. It does not establish the on-disk layout (the DLL hides it), so "establish the container layout"
  stays G. Related decisions: `own.lab` (a file), `own.ps` (admit the Learn pages and the SDK header text).
- Prior art using it or the same idea: `vm2dmp` (Microsoft, 2010) converts a saved state to a Windows crash dump readable by the
  debugger. **W** `https://learn.microsoft.com/en-us/archive/blogs/virtual_pc_guy/hyper-v-vm-state-to-memory-dump-converter`
  (the page names no input format and no API; I did not confirm that `vm2dmp` is built on this DLL: **U**).

## 1. Documented in `primarysource` (P): what it can and cannot give

Searches run: `openspecs` (saved state, live migration, VMBus, hypervisor), `msdocs` (TLFS, WHP, crash dump, checkpoint,
export), `virtio`, `uefi` (ACPI, E820, SMBIOS, MADT), `elf`, `sysvabi`, `man`, `info`, `msos`, `iso`.

| Hit | Ref | Use | Rows |
|---|---|---|---|
| ACPI 6.6 §15.1 `INT 15H, E820H`, §15.2, §16.3.2 | `uefi:acpi-6.6§15.1`, `§15.2`, `§16.3.2` | the e820 map entry format and assumptions (type codes, ranges) | M1/M3 memory map; compat "Memory layout" (U to P for the *format*, not for what vmwp presents) |
| ACPI 6.6 §5.2.12 MADT, §5.2.6 table header | `uefi:acpi-6.6§5.2.12`, `§5.2.6` | local APIC, I/O APIC, interrupt-override entries: what a guest read at boot | compat "Interrupt controllers", "Local APIC mode" |
| UEFI PI `EFI_SMBIOS_PROTOCOL` | `uefi:pi-1.10-vol5§6.2` | the firmware-side protocol only. **The SMBIOS structure format itself is not in `primarysource`** (DMTF, collection `dmtf` is "not served") | `formats.md` §3 SMBIOS stays U |
| ELF program headers, `PT_NOTE`, `ET_CORE` | `elf:gabi§5.pheader.note-section`, `elf:aaelf64§6.1` | container for an ELF-core memory export (Freta and gdb accept it); note types for x86 (`NT_PRSTATUS`, `NT_X86_XSTATE`) are **not** in the hits | M3 optional export; U for the x86 note payloads |
| MS-VHDX | `openspecs:MS-VHDX` | already used (M4) | M4 |
| MS-HVRS §1 | `openspecs:MS-HVRS§1` | saved state may live on SMB 3; no layout | none |
| virtio 1.4 §2.12.1.4 "Device parts" | `virtio:virtio-1.4§2.12.1.4` | administration commands to capture device state for migration: a documented *shape* for virtio device state | M6 device-state trait for hvworker's virtio devices |
| vhost-user "Migrating back-end state", "Suspended device state" | `virtio:vhost-user#migrating-back-end-state` | documented suspend/migrate phases of a device back end | M6 |
| `msdocs:msvm-virtualsystemmanagementservice§methods` (`ExportSystemDefinition`: "exports a virtual machine, or a snapshot of a virtual machine, to a file") | same | the documented *planned system* export; whether it carries machine state is **not stated**: read the method page | M4 configuration index; may give a documented configuration serialisation |

**Absent from `primarysource` on 2026-12-20 (much of this has since been added; see the second pass):** the TLFS, the WHP Learn pages, VM dump provider pages, Intel SDM, AMD APM, chipset
datasheets, SMBIOS (DMTF), Linux KVM/mshv API text, QEMU/Xen/Firecracker/Cloud Hypervisor docs, Windows crash-dump layouts,
LiME. No `openspecs` document describes Hyper-V saved state, live migration payloads or VMBus (only MS-HVRS touches saved state).
The `msdocs` collection has the management WMI classes but no Hyper-V API reference (the dump provider is under
`/virtualization/api/`).

## 2. Hyper-V specific, public

| Candidate | What it covers | Licence | How to cite | Could primarysource admit it | Rows |
|---|---|---|---|---|---|
| **VM Saved State Dump Provider** (section 0) | registers + memory of a `.vmrs`; APIs and enums | SDK header: Microsoft SDK licence (Windows SDK EULA; check redistribution before quoting more than names); Learn text: Microsoft | **L** SDK headers; **W** Learn URLs above | Yes, as `msdocs`-style pages under `/virtualization/api/` (`own.ps`); the header text is already local | M7 rows 1, 2, 4 partially; M1 register list (names and widths, not semantics) |
| **Hyper-V TLFS** | partition, VP registers, SynIC, synthetic timers, hypercalls, MSR tables, CPUID leaves, VP assist, reference TSC | Microsoft Open Specification Promise (stated on the page) | **W** `https://learn.microsoft.com/virtualization/hyper-v-on-windows/reference/tlfs`; source repo `MicrosoftDocs/Virtualization-Documentation` (path `tlfs`, **W?**) | Yes: it is the first thing to admit (`own.ps`) | M1 MSR and SynIC rows, M2, compat "Synthetic processor features/Partition privileges/Time" from L to P. The TLFS says nothing of saved-state layout. |
| **Microsoft Learn: WHP API reference** (`WHvGetVirtualProcessorState` etc.) | what `docs/formats.md` §2 summarises | Microsoft | **L** local copies; **W** learn.microsoft.com/virtualization/api/hypervisor-platform | Yes (`own.ps`) | every M2 row from L to P |
| **`WinHvPlatformDefs.h`** | `WHV_VIRTUAL_PROCESSOR_STATE_TYPE`, `WHV_X64_NESTED_STATE` (asserted 2 pages), SynIC context structs, ARM64 interrupt-controller state structs with sizes asserted | SDK licence | **L** `...\um\WinHvPlatformDefs.h` lines ~3673, ~3936, ~3945-4010 (read: ARM64 state layout **is** given; the x64 `InterruptControllerState2` payload is still not given by a struct in this header, see section 4) | local already | M2 `whp::statetypes`; ARM64 is out of scope |
| **mshv / Linux root-partition driver** (`MSHV_GET_VP_STATE`, `MSHV_SET_VP_STATE`; LAPIC state and xsave via one ioctl) | the same hypervisor's VP state through the Linux root interface; the kernel's own hypercall structure definitions | GPL-2.0 (kernel); `mshv-bindings`/`mshv-ioctls` crates are Apache-2.0/BSD (check) | **W** the 2020 RFC thread `https://lore.kernel.org/linux-hyperv/1605918637-12192-16-git-send-email-nunodasneves@linux.microsoft.com/`; **W** `https://docs.rs/crate/mshv-bindings/` | the kernel text is not an admissible "specification"; the TLFS is | M1 LAPIC row: the *hypervisor-side* local interrupt controller state structure (what `InterruptControllerState2` most likely mirrors, **hypothesis U**, I did not read the struct). Read `include/hyperv/hvhdk.h` (**W?**) and compare with a hvworker capture. |
| **Linux Hyper-V guest docs** (overview, hibernation) | VMBus relid and instance-GUID matching across save and resume; which channel state a guest keeps; sub-channels not persisted | GPL docs | **W** `https://docs.kernel.org/virt/hyperv/hibernation.html`, `https://docs.kernel.org/virt/hyperv/overview.html` | not as a spec | compat "Open VMBus channels", "VMBus relid" (a documented *guest-side* contract: guests match by class and instance GUID and refresh relids). Promotes the "relid stability" hypothesis to a documented guest behaviour for Linux guests. |
| **VMBus kernel-mode client library** (`VmbChannelRestoreFromBuffer` etc.) | the Windows driver DDI includes save/restore of channel state | Microsoft | **W** `https://learn.microsoft.com/windows-hardware/drivers/ddi/vmbuskernelmodeclientlibapi/nc-vmbuskernelmodeclientlibapi-fn_vmb_channel_restore_from_buffer` | yes (`own.ps`) | M1 VMBus state row: a documented notion of *saved channel state* on the client side |
| **QEMU `hw/hyperv/vmbus.c`**, `hyperv.c`, `hyperv-proto.h`, `target/i386/kvm/hyperv.c` | an open implementation of the host side of VMBus and SynIC including migration (`VMState`) of those; names every synthetic MSR | GPL-2.0 | **W** `https://github.com/qemu/qemu/tree/master/hw/hyperv` (**W?**, listed by the Hyper-V Internals index) | no (source, not a spec) | M1 SynIC and VMBus state *models*; M6 device state versioning. The structure of the fields QEMU migrates is a worked example of "what must be captured". |
| **OpenVMM** (Microsoft's Rust VMM) and `mu_msvm` (the Msvm UEFI firmware) | an open Rust VMM by Microsoft, which models VMBus and Hyper-V-style synthetic devices and supports save/restore of device state; `mu_msvm` is the firmware project | check (the repository states it; MIT is likely: **U**) | **W?** `https://github.com/microsoft/openvmm`, `https://github.com/microsoft/mu_msvm` (named on the Hyper-V Internals index; **not read**; my search for its save/restore design returned nothing) | no | M1 VMBus, SynIC, chipset device state, M6. **Highest-value unread lead**: Microsoft-authored, Rust, same problem domain, and `mu_msvm` documents what firmware tables Microsoft's own VMM presents (ACPI, SMBIOS), which closes part of the `formats.md` §3 "Hyper-V's own" G row. |
| **rust-vmm `mshv`** | Rust bindings for the Microsoft hypervisor interface | Apache-2.0 / BSD (check) | **W?** `https://github.com/rust-vmm/mshv` | no | M1/M2 type shapes |

## 3. Saved-state files: what the public web says (and does not)

| Item | Finding | Tag |
|---|---|---|
| `.vmrs` | "virtual machine runtime state"; replaces the `.bin`/`.vsv` pair of the older format (**W** the older-format statement is from a file-extension site: weak); Project Freta accepts a standard-checkpoint `.vmrs` directly alongside LiME, ELF core and raw (**W** `https://learn.microsoft.com/en-us/security/research/project-freta/how-to-capture-an-image`). The page gives no layout. Freta is a Microsoft service, so a `.vmrs` memory reader exists inside Microsoft but is not public. | W |
| `.vmgs` | Anecdotal forum answer: used by configuration version 8.2 and later, fixed size 4,194,816 bytes, "contain some JSON". Unverified; a size check on an owner-supplied file would confirm it. | U (W: Microsoft Q&A, weak) |
| `.vmcx` | binary configuration format replacing XML in Windows Server 2016; Microsoft's own advice is not to hand-edit it, and to go through `ExportSystemDefinition` on a planned VM (**W** `https://learn.microsoft.com/en-us/archive/blogs/virtual_pc_guy/editing-a-vmcx-file`). | W |
| **dissect.hypervisor** (Fox-IT) | open-source Python library; lists "Hyper-V VMCX and friends" (`HyperVFile`) among descriptor parsers. The API page describes a container it calls **HyperVStorage**: two headers at 0x0000 and 0x1000 chosen by sequence number, a replay log (replay not implemented), object and key tables, values of 0x800 bytes or more held as file objects, UTF-16LE strings, node/array/int/uint/double/bool types, only version 0x0400 supported, with the author marking several offsets as unconfirmed. **W** `https://docs.dissect.tools/en/latest/api/dissect/hypervisor/descriptor/hyperv/index.html` and `https://github.com/fox-it/dissect.hypervisor`. **Caveat: the details above came from a summarising fetch of a long page, not a verbatim read, and the docs name neither `.vmrs` nor `.vmgs`.** Whether the `.vmrs`/`.vmgs` files use the same container is **U** (the name "HyperVStorage" suggests one container; to be confirmed on the source). The "replay log" matches the `ApplyPendingSavedStateFileReplayLog` function in the SDK header, so the container likely has a journal the saved-state API replays. | W (unverified details) |
| Licence of dissect.hypervisor | not visible in the pages read. Fox-IT's dissect family is, from memory, AGPL-3.0 (**U**): check the repository before any reading of its source; for machinekit it is a **reference to read and re-derive from, not a dependency** (a copyleft Python parser cannot be vendored into this crate). | check |
| Hyper-V parser in MemProcFS | MemProcFS's VM support (`modules/m_vm.c`) parses Hyper-V partitions from a *host* memory dump or live via LeechCore; it is "largely based on" gerhart_x's research and is marked experimental. It reads the *host* (vmwp/VID structures), not `.vmrs`. **W** `https://github.com/ufrisk/MemProcFS/wiki/VM`. Licence: the wiki does not say (MemProcFS is AGPL-3.0, **U**). | W |
| LiveCloudKd (Matt Suiche, gerhart_x) | reads Hyper-V guest memory from the root partition through a driver; SDKs in C, Python, .NET; leechcore device. **W?** `https://github.com/gerhart01/LiveCloudKd`, `https://github.com/msuiche/LiveCloudKd`. It is **live** access (`own.live`-class), not a file parser. Licence: check. | W? |
| Hyper-V Internals index | `https://gerhart01.github.io/HyperVResearchesHistory.html` (**W**): a curated list of Hyper-V research, scripts (`ParsePrtnStructure`, `display-vmcs.py`, hypercall extraction), Project Zero's `Hyntrospect` (fuzzer of vmwp emulated devices), `VmwpMonitor`, `pywinhv` and `wtf` (WHP users). The research table did not render in the fetch. None of the items was found to describe the `.vmrs` layout. | W |
| DFRWS paper on Hyper-V memory forensics | named by a search result at `https://dfrws.org/?p=784`; the fetch returned HTTP 403 and was not read; title, authors and year are **not confirmed**. | W? |
| Volatility / Volatility 3 | no `.vmrs` support found in the searches; Volatility 3 has a **VMware** layer and a **Windows crash dump** layer, not a Hyper-V saved-state layer. | W |

**Conclusion for the three files:** no public description of the byte layout of `.vmrs`, `.vmgs` or `.vmcx` exists in what was
found, except the partial HyperVStorage description in dissect.hypervisor (unverified, `.vmcx` at best). Everything else
goes through Microsoft's own API (section 0) or through the host's `ExportSystemDefinition`.

## 4. x86 architectural and chipset state: open implementations that document layouts

These are the cheapest place to learn field layouts for rows anchored on U because the SDM/APM are not in `primarysource`
(`own.sdm`). They are **open-source code and docs, not specifications**; each cite is "as implemented by X", and a layout row
may be closed only against a measured capture or the vendor text.

| Candidate | What it covers | Licence | Cite | Rows |
|---|---|---|---|---|
| **Linux KVM API** (`Documentation/virt/kvm/api.rst`, uapi `kvm.h`) | `KVM_GET/SET_REGS`, `SREGS` (segments with hidden state, CR0-8, EFER, APIC base), `MSRS`, `LAPIC` (`struct kvm_lapic_state`: the raw 1 KiB register page), `XSAVE` and `XSAVE2` (xsave area, extra bytes via the size), `XCRS`, `FPU`, `VCPU_EVENTS`, `IRQCHIP` (PIC master/slave, IOAPIC), `PIT2`, `CLOCK`, dirty-log | GPL-2.0 with the uapi syscall exception | **W** the `KVM_GET_XSAVE2` patch thread `https://lkml.iu.edu/hypermail/linux/kernel/2112.2/02176.html` (patch text, not the merged file); the merged file `https://docs.kernel.org/virt/kvm/api.html` (**W?**) | M1 register file, MSR, XSAVE, LAPIC, I/O APIC, 8259, 8254 (shape and field lists); validator rules |
| **Xen save/restore** (`docs/specs/libxc-migration-stream.pandoc`; HVM save records in `xen/include/public/arch-x86/hvm/save.h`) | a *specified* migration stream with a versioned record framing and HVM records: CPU, LAPIC, LAPIC regs, IOAPIC, PIC, PIT, RTC, HPET, MTRR, XSAVE, MSR, VIRIDIAN (Hyper-V enlightenment) state | spec text and public headers are permissively licensed (**check**: believed MIT) | **W** `https://xenbits.xen.org/docs/unstable/specs/libxc-migration-stream.html`; the header `save.h` (**W?**) | M1 chipset row (the closest thing to a published encoding of PIC/PIT/RTC/IOAPIC/LAPIC state); the record framing is a model for `mkstate` section design (`own.format`); Xen's `VIRIDIAN` records are the open analogue of hypercall page, reference TSC and SynIC state |
| **QEMU migration** (`docs/devel/migration/main.rst`, `VMStateDescription`, `scripts/analyze-migration.py`) | the migration stream format (big-endian, section headers, `VMSD` field tables), device state for `mc146818rtc`, `i8254`, `i8259`, `ioapic`, `apic`, `hyperv-synic`, `hyperv-vmbus`, `cpu/x86`; a script that decodes a stream | GPL-2.0 | **W** `https://qemu.readthedocs.io/en/master/devel/migration/main.html` | M1 chipset/SynIC/VMBus *field lists*; M5 diff design (decode-to-fields); a stream you can generate with QEMU is a **test vector for hostile-input tests** only if the owner permits running QEMU (a separate decision; not assumed) |
| **Firecracker** (`docs/snapshotting/snapshot-support.md`, versioning, `snapshot-editor`) | microVM snapshot: separate state and memory files, a format version independent of the program version, a load-time compatibility check, a state-dump tool; vmstate is autogenerated from Rust struct annotations | Apache-2.0 | **W** `https://github.com/firecracker-microvm/firecracker/blob/master/docs/snapshotting/snapshot-support.md` | `mkstate` versioning and refusal model; M5 compat-by-version rules |
| **Cloud Hypervisor** (`docs/snapshot_restore.md`) | a snapshot directory: `config.json`, `state.json`, `memory-ranges`; restore comes back paused; the Microsoft fork supports the mshv hypervisor | Apache-2.0/BSD | **W** `https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md` (read through a mirror in search) | `mkstate` memory-as-external-file design (already in `formats.md` §4); a Rust implementation of mshv VP state capture is in its `vmm` crate (**W?**, would show how mshv state is serialised) |
| **crosvm** | Rust VMM with snapshot/restore of vCPU and device state | BSD-3 | **W?** `https://github.com/google/crosvm` | alternative shape reference; not read |
| **libwhp / pywinhv / whpexp / wtf / Hyper-V WHP code in QEMU (`target/i386/whpx`)** | users of the same WHP calls `hvworker` makes; `wtf` snapshots and restores WHP VPs; QEMU's WHPX accelerator saves registers, xsave and LAPIC | MIT / Apache / GPL (check each) | **W?** `https://github.com/0vercl0k/wtf`, `https://github.com/0vercl0k/pywinhv`, `https://github.com/qemu/qemu/tree/master/target/i386/whpx` | M2: which registers a working WHP importer sets, in what order (`whp::plan`); the `InterruptControllerState2` blob handling in QEMU's `whpx` is the best open example of how a user treats that blob |
| **Intel SDM / AMD APM / chipset datasheets** | the authoritative text for every U row of M1 and M3 | vendor copyright; free to download from the vendors | not in `primarysource`; `own.sdm` | M1, M3 |

## 5. Memory formats and forensics

| Candidate | Covers | Licence | Cite | Rows |
|---|---|---|---|---|
| **Windows crash dump (`DUMP_HEADER64`, full/kernel/bitmap)** | the container of a full-memory dump: `PAGE`/`DU64` signature, header of two pages, physical memory descriptor (a run list), dump type, bitmap variants; not officially documented as a file format; header structs are in SDK/WDK/windbg type information | Microsoft headers (SDK licence); implementations below | **W** `https://gynvael.coldwind.pl/?id=762` (write-up), **W** `https://docs.rs/kdmp-parser/latest/` (Rust parser, source browsable; field offsets derived by its author from `nt!IoFillDumpHeader`), **W** `https://microsoft.github.io/windows-docs-rs/doc/windows/Win32/System/Diagnostics/Debug/struct.DUMP_HEADER64.html`; the QEMU `win_dump.h` is a third implementation | M3 `GuestMemory` sparse-range implementation (a DMP is the natural *output* of a saved-state conversion and the format `vm2dmp` produced); the `kdmp-parser` crate is a Rust, bounded-reader reference to compare designs. Licence of `kdmp-parser`: check (believed MIT). Volatility 3's crash layer is under the Volatility Software License: **do not copy**. |
| **ELF core** | gdb-readable guest memory and registers; Freta accepts it | ELF gabi in `primarysource` | **P** `elf:gabi§5.pheader.note-section` (notes), `elf:aaelf64§6.1` | M3 export format; the x86 register note payloads are not in `primarysource` (U) |
| **LiME** | a simple framed raw dump (header magic, start/end per range); Freta accepts it | GPL-2.0 | **W?** `https://github.com/504ensicsLabs/LiME` (named by Freta page; not read) | M3 sparse-range input; a trivial second `GuestMemory` format |
| **VMware `.vmss/.vmsn/.vmem`** | documented to Volatility (`VMware-Snapshot-File` wiki) and convertible by `vmss2core` | Volatility wiki | **W** `https://github.com/volatilityfoundation/volatility/wiki/VMware-Snapshot-File` | a worked example of a *saved-state file whose layout the community derived*: shows the method and the kind of tag-based container |
| **MemProcFS / LeechCore** | memory-forensics framework over many devices and dump types incl. Hyper-V partitions | AGPL-3.0 (**U**) | **W** `https://github.com/ufrisk/MemProcFS` | M3 inspection design reference; do not link or vendor |
| **Volatility 3** | Windows kernel structure listing via symbols (ISF); layers; plugins | Volatility Software License | **W** `https://volatility3.readthedocs.io` | M3 "kernel-structure listing" design: needs `pdbkit` (PDB reading; was `symkit`, now `symsrvkit`), matches the roadmap row |
| **Page-table formats** | 4/5-level long mode, PAE, 32-bit | SDM vol. 3 §4 | not in `primarysource` (`own.sdm`) | M3 translate; Volatility 3 and `GuestVirtualAddressToPhysicalAddress` in the dump provider (section 0) give two **oracles** to test a walker against on a real saved state |

## 6. What each owner decision would buy

| Decision | What this survey adds |
|---|---|
| `own.ps` | Admit, in order: the **TLFS** (OSP, published by Microsoft, covers about ten ROADMAP rows), the **WHP Learn pages**, the **VM dump provider Learn pages and `vmsavedstatedump*.h`**, the VMBus client library pages. All four are Microsoft-published. |
| `own.sdm` | Not needed to *start*: KVM's API text, Xen's HVM save records and QEMU's VMState field lists give layouts for register file, LAPIC page, I/O APIC, PIC, PIT, RTC and XSAVE, tagged "as implemented by". The SDM/APM remain the only authority for *validation rules* and paging semantics. |
| `own.lab` | A throwaway VM saved or checkpointed by the owner is the input for the dump provider (section 0), a `.vmgs` size check, and `.vmcx` container checks against dissect.hypervisor's description. With it, M7 rows 1 and 2 can be answered at the CPU/memory level without Ghidra. |
| `own.ghidra` | Still the only route for: device/chipset state encodings inside `.vmrs`, the VMBus/GPADL state, and the container layout itself. This survey lowers the *need* for it, not the ceiling. |
| `own.live` | Not needed for anything above. |

## 7. Ranked cheapest next steps

All are read-only and none needs a download, a live VM or Ghidra unless stated.

1. **Read `include/hyperv/hvhdk.h`-class definitions through a documented path: read the TLFS (L, then ask `own.ps` to admit it)
   and the open `mshv`/OpenVMM source for the VP interrupt-controller state, SynIC state and partition state.** Cost: reading.
   Unblocks: M1 LAPIC (resolves "named but not given" for `InterruptControllerState2` by comparing against a hvworker
   capture), SynIC, partition state rows.
2. **Read OpenVMM and `mu_msvm` (web, no clone).** Microsoft-authored, Rust, same domain; may document save/restore of VMBus
   and synthetic devices and the firmware tables a Microsoft VMM presents. Cost: reading. Unblocks: M1 VMBus row, `formats.md` §3
   "what vmwp presents", M6 per-device versioned state.
3. **Ask the owner for `own.ps`** (TLFS, WHP, VM dump provider, VMBus client library). Zero engineering, converts about a
   dozen L tags to P across the matrix.
4. **Read Xen `save.h` and the libxc stream spec, KVM `api.rst`, QEMU `migration/main.rst`** and record the field layouts for
   register file, LAPIC page, I/O APIC, PIC, PIT, RTC, XSAVE into a note with "as implemented by X" tags. Cost: reading.
   Unblocks (tagged, not `[ok]`): M1 register file, chipset, XSAVE, MSR rows, and gives `validate::x64` rule candidates.
5. **Read `ExportSystemDefinition` and `ImportSystemDefinition` pages in `msdocs`** and decide whether the planned-system export
   gives a documented configuration serialisation for M4. Cost: reading.
6. **Read dissect.hypervisor's source (after checking its licence) and the `kdmp-parser` source** as design references only;
   record the HyperVStorage description with verbatim-checked offsets, and decide whether `.vmcx` can move from G to a cited
   analysis note without Ghidra. Cost: reading; needs the owner's yes for any clone (read on the web instead).
7. **`own.lab`: the owner saves a throwaway VM; write the small external adapter around the VM dump provider** (outside the
   `machinekit` workspace because of the `unsafe` rule): emit a sparse memory file plus a JSON register set for one VP, then
   read that with `machinekit`. Check by an owner-run test that `LoadSavedStateFile` does not modify the file (hash before and
   after). Unblocks: M7 rows 1, 2, 4 at the CPU/memory level; M3 over real memory; an oracle for the walker.
8. **Measure the `.vmgs` size and the JSON claim on the owner's throwaway file** (size and first bytes only). Cost: one
   file read of an owner-supplied file.

## 8. What stays impossible without live data or Ghidra

| ROADMAP row | Why no reference helps |
|---|---|
| M7 container layout of `.vmrs` (header, section directory, version) | Not public. The dump provider hides it; dissect.hypervisor's HyperVStorage may cover it (unverified). Else `own.ghidra` or a measured file. |
| M7 CPU and chipset *device state encodings inside the file* (APIC, I/O APIC, PIC, PIT, RTC, SynIC, synthetic timers, MSRs) | The dump provider exposes registers and memory only. Open VMMs define their *own* encodings, not Microsoft's. `own.ghidra` or reverse of a captured file. |
| M7 memory-image layout (separate or inline, compression) | Hidden behind `ReadGuestRawSavedMemory`; only `GetGuestRawSavedMemorySize` and an address-to-raw-offset function are documented, which gives the offset map but not the byte format. |
| M7 writing a state Hyper-V accepts | No reference; not attempted. |
| M1 VMBus channel/GPADL state as vmwp holds it; compat "open VMBus channels" host-side ring state | Host-side state of the Microsoft worker; only guest-side behaviour is documented. |
| M2 "migration group usable by two processes" | The serialised form is opaque; needs `own.live`. |
| `tree::no_guess` association of a state file with its checkpoint by a key inside the files | Not documented. `LocateSavedStateFiles` (VM name plus snapshot name) is a **documented association by name through the management stack**: usable only by calling the API, which this project does not do. |
| M6 export/import round trip | Needs `hvworker` and a live run. |

Caveats on this survey: several web pages were read through a summarising fetch rather than verbatim; those are marked "unverified"
or "W?". Licences were not read from the repositories. Nothing here has moved a ROADMAP row to `[ok]`; every "promotes" is a
statement of what a later reading or measurement could close.
