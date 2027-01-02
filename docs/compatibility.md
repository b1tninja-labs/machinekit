# Compatibility matrix: what can and cannot move

Facts are tagged as in `formats.md`. Rows marked *hypothesis* are what a validator must check, not statements that the
check is sufficient. The matrix becomes data in `machinekit` at M5.

| Axis | Moves if | Blocks when | Basis |
|---|---|---|---|
| Processor vendor | same vendor | different vendor ("Migrating virtual machines between computers with processors from different vendors is not supported") | P `msdocs:msvm-processorsettingdata§properties` |
| CPU feature set | the target presents the same CPUID leaves and feature bits the guest has already read | any bit the guest saw that the target cannot present; `LimitProcessorFeatures` and `LimitCPUID` lower what is presented, so a source VM that used them is easier to move | P same page for the two limits; L whp-whvgetcapability.md for the target's capability bits |
| XSAVE components | the target's xsave feature set (AVX, AVX-512, AMX…) covers the components in the saved area | the saved area is larger than the target supports | L whp-whvgetcapability.md |
| Synthetic processor features | the target's `SyntheticProcessorFeaturesBanks` include everything the guest enabled (hypercall MSRs, SynIC, synthetic timers, reference TSC, VP assist, …) | the guest set up a SynIC SINT or timer the target cannot emulate | L WHP Learn pages; L TLFS 6.0b |
| Hypervisor version / interface | same `Hv#1` interface and a version leaf the guest did not branch on | the guest keyed behaviour on a version or build the target reports differently | L TLFS 6.0b §2.4 (the spec says to decide on the interface signature, not the vendor string); hypothesis for the rest |
| Partition privileges | target grants at least those the guest has used | a privilege bit differs and the guest already acted on it | L TLFS §4.2.2 |
| Generation (1 BIOS / 2 UEFI) | same generation | different generation (device model and firmware differ) | P `msdocs:msvm-virtualsystemsettingdata§properties` (`VirtualSystemSubType`) |
| Configuration version | target supports the VM configuration `Version` | newer than target supports | P same (`Version` "major.minor"); behaviour U |
| Architecture | x64 to x64 | x64 to Arm64 | P same (`Architecture`) |
| Memory layout | same guest-physical map: RAM ranges, the low and high MMIO gaps | any difference the guest has already consumed (E820 and ACPI were read at boot) | P `LowMmioGapSize`, `HighMmioGapSize`; hypothesis for the rest |
| Local APIC mode | same xAPIC/x2APIC mode and APIC ids (the VP index sets the APIC id on x64) | different ids or mode | L WHP Learn pages |
| Interrupt controllers | I/O APIC and PIC state transferred, same GSI wiring | different wiring | hypothesis |
| Synthetic devices (VMBus) | same offered set, same instance GUIDs, sub-channel indices and relids, or the target can rescind and re-offer and the guest copes | a device the target does not implement (video, input, shutdown/heartbeat/KVP/VSS integration components, netvsc, storvsc) | P `linuxhv:vmbus§5` (GUIDs identify a device; after a rescind it is a new one), `linuxhv:hibernation§5` (relids change between boots; a resuming Linux guest takes them); the rule itself is a hypothesis |
| Open VMBus channels | the target recreates each ring and GPADL at the same guest-physical pages and the host-side ring indices | the channel's host-side state is not captured (it is device state; neither side exposes it as a standard blob) | hypothesis; G for vmwp's own |
| Emulated legacy devices | PIC, PIT, RTC, 8042, UART state transferred | a device model that does not exist on the target | hypothesis |
| Storage | the disk chain resolves identically on the target (same VHDX and AVHDX parents) | a missing or modified parent; a disk the guest has mid-flight IO to | P `MS-VHDX` parent locator; hypothesis for in-flight IO |
| In-flight device IO | quiesced before save | a request outstanding in a ring at save time cannot be re-driven unless the device state captures it | hypothesis |
| Time | partition time suspended at save, resumed at restore; reference TSC page re-pointed | TSC frequency differs and the guest relies on an invariant TSC | L whp-whvsuspendpartitiontime.md; P `tlfs-6.0b§12.7` |
| Guest additions / integration state | guest services (KVP, heartbeat, shutdown) re-negotiated after resume | host-specific state kept inside the guest (e.g. VSS state) | hypothesis |

## Direction summary

| From → To | Verdict at this stage |
|---|---|
| hvworker → hvworker (same host build) | Possible with documented WHP accessors for the CPU side; device state is the work (M6). |
| hvworker → hvworker, via WHP migration group | Possible in principle, within the platform's own opaque format; not an inspectable file. Unmeasured. |
| Hyper-V (saved state) → hvworker | Blocked on Tier B (`own.ghidra`); also needs hvworker to recreate every synthetic device the guest has open. |
| hvworker → Hyper-V | Not promised. Cold hand-off (clean shutdown, move disks and configuration) is the supported answer unless the owner says otherwise (`own.scope`). |
| Hyper-V checkpoint tree → inspection only | M4, from the management view and the VHDX chain; no state parse. |

## Method

A validator never says "compatible"; it says "no blocker found among these N checks" and lists them. Every check is a row
in this document before it is code, with its basis tag.

`validate --target` compares two profiles the caller supplies (`formats.md` §5). Nothing is read from the state file
for this comparison, so without `--source` every source fact is unknown, and unknown is a blocker.
