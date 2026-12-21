# Notes: msdocs and MS-VHDX pages re-read in full

Read 2026-12-20 through the `primarysource` tools (`msdocs_read`, `openspecs_read`, `*_cite`), read-only. Nothing was run on
the host and nothing was downloaded. This note closes the "search snippet only" and "to read" entries in `docs/sources.md`.
Only facts that machinekit needs are kept. A hash after `sha256:` is the one the cite tool printed for the quoted ref.

## msdocs:msvm-processorsettingdata (read in full, 2 blocks)

Ref `msdocs:msvm-processorsettingdata§properties`.
Cite: `Microsoft, Msvm_ProcessorSettingData class (ms.date 2018-05-31; retrieved 2026-12-06), §Properties [msdocs:msvm-processorsettingdata, https://learn.microsoft.com/en-us/windows/win32/hyperv_v2/msvm-processorsettingdata, sha256:0ca0dc1e2a9b3859]`, span `sha256:7e855a233ec2f9c8`.

- Class: `Msvm_ProcessorSettingData : CIM_ResourceAllocationSettingData`, namespace `Root\Virtualization\V2`, `ResourceType = 3`,
  `ResourceSubType = "Microsoft:Hyper-V:Processor"`, `AllocationUnits = "percent / 1000"`. Minimum client Windows 8.
- `VirtualQuantity` (uint64): "The total number of cores in the virtual machine".
- `Limit` default 100000, range 0 to 100000. `Reservation` default 0, range 0 to 100000. `Weight` default 100, range 0 to 10000.
- `LimitCPUID` (boolean): "Indicates whether the virtual machine should lower the CPU identifier. Some older operating systems
  may require you to limit processor functionality in this way in order to run."
- `LimitProcessorFeatures` (boolean): "Indicates whether the virtual machine should limit the CPU features exposed to the operating
  system. Limiting the processor features enables the virtual machine to be migrated to different host computer systems with
  different processors. Migrating virtual machines between computers with processors from different vendors is not supported."
- `HwThreadsPerCore` (uint64): SMT threads per core reported to the guest, "independent of whether the hardware for SMT is present"
  (added Windows 10 1703).
- `MaxProcessorsPerNumaNode`, `MaxNumaNodesPerSocket` (uint64): virtual NUMA topology limits.
- `ExposeVirtualizationExtensions` (boolean, Windows 10 1703): expose virtualised hardware virtualisation extensions (nested).
- `HideHypervisorPresent` (boolean, Windows 10 1703): report to the nested guest whether a hypervisor is present.
- `EnableHostResourceProtection` (boolean, "Added in Windows 10"), `CpuGroupId` (string, 1703; 0 means not bound).
- Not on the page: any list of which CPU features are masked, any vendor-check mechanism, any statement about saved-state
  compatibility between hosts. The page states only the live-migration sentence above. Every property is marked Read-only in the
  property lists (the page does not distinguish settable fields).
- For machinekit: the only documented compatibility rule is "different vendor is not supported" when migrating; a compatibility
  report should treat vendor mismatch (Intel vs AMD) as a hard stop, and `LimitProcessorFeatures` as the VM-level lever that makes
  a different-model host acceptable. Feature-level rules are not in this source (tag U/G).

## msdocs:msvm-computersystem (read in full, 3 blocks)

Ref `msdocs:msvm-computersystem§properties` (methods at `§methods`, tail at `msdocs:msvm-computersystem¶101`).
Cite: `Microsoft, Msvm_ComputerSystem class (ms.date 2018-05-31; retrieved 2026-12-06), §Properties [msdocs:msvm-computersystem, https://learn.microsoft.com/en-us/windows/win32/hyperv_v2/msvm-computersystem, sha256:7a06063c42dd4250]`, span `sha256:94e9ff02ac7f7573`.

- Methods: `InjectNonMaskableInterrupt` (Windows 8.1 and later), `RequestReplicationStateChange`, `RequestReplicationStateChangeEx`,
  `RequestStateChange` ("Requests that the state of the virtual machine be changed"), `SetPowerState` ("not supported").
  **There is no snapshot, save or restore method on this class.**
- `EnabledState` table (page copy, ms.date 2018-05-31): 0 Unknown, 1 Other, 2 Enabled ("The element is running"), 3 Disabled
  ("turned off"), 4 Shutting Down, 5 Not Applicable, 6 Enabled but Offline, 7 In Test, 8 Deferred, 9 Quiesce, 10 Starting.
  **The table does not list 32768 and above.** The prose elsewhere names two extra values:
  - `HealthState` text: "when disk space is critically low, HealthState is set to 25, the virtual machine pauses, and
    EnabledState is set to 32768 (Paused)".
  - `OperationalStatus` rows 10 and 15: "If the virtual machine is stopped, the EnabledState property will have a value of 3
    (Disabled)" and "If the virtual machine is suspended or paused, the EnabledState property will have a value of 32769
    (Suspended) or 32768 (Paused)".
- **Saved state: not found as a value on this page.** The strings "Saved" and 32773 do not appear; 32769 is called "Suspended"
  here. The page's state diagram is an image (`images/msvm-computersystem-enabledstate-win2008r2.png`) and was not readable
  through `primarysource`. Whether a saved VM reports 32769 here is therefore **not established by this page**; the value
  table for 32768 to 32774 lives on the `RequestStateChange` method page, which is not imported (see below).
- `OperationalStatus[1]` (secondary status; the page says the operation named there can be interrupted when `[0]` is 2 OK):
  32768 Creating Snapshot, 32769 Applying Snapshot, 32770 Deleting Snapshot, 32771 Waiting to Start, 32772 Merging Disks,
  32773 Exporting Virtual Machine, 32774 Migrating Virtual Machine ("migrated live from one physical computer to another").
  `OperationalStatus[0]`: 2 OK, 3 Degraded (configuration storage inaccessible: "can only be turned off or deleted"),
  5 Predictive Failure, 11 In Service; 10 Stopped and 15 Dormant are "not supported".
- `RequestedState`: last state passed to `RequestStateChange`, or 12 (Not Applicable) when none in progress.
  `AvailableRequestedStates` lists 2, 3, 4, 6, 7, 8, 9, 10, 11 (the CIM list; the Hyper-V 32768 range is not in it).
- `OnTimeInMilliseconds`: time since last turned on, reset or restored, excluding time paused.
- `ProcessID`: identifies the `Vmwp.exe` instance for the VM. `NumberOfNumaNodes`: virtual NUMA nodes shown through ACPI SRAT.
- `TimeOfLastConfigurationChange`: when the configuration file was last modified, "during certain virtual machine operations, as
  well as when any of the virtual machine or device settings are added, modified, or removed". Usable as a staleness check.
- `LastSuccessfulBackupTime` is the only backup-related property. Replication properties exist (`ReplicationMode` 0 None,
  1 Primary, 2 Replica, 3 Test Replica, 4 Extended Replica); the replication state/health fields are deprecated from Windows 8.1 in
  favour of `Msvm_ReplicationRelationship`. Not relevant to chain validation.
- Remarks: property changes raise `__InstanceModificationEvent` with `PreviousInstance` and `TargetInstance`; "This event is
  asynchronous; by the time the event is processed, the TargetInstance property may not reflect the current state."
  Access may be restricted by UAC filtering.

## msdocs:msvm-concretejob (read in full, 3 blocks)

Ref `msdocs:msvm-concretejob§properties` (tail at `msdocs:msvm-concretejob¶81`).
Cite: `Microsoft, Msvm_ConcreteJob class (ms.date 2018-05-31; retrieved 2026-12-06), §Properties [msdocs:msvm-concretejob, https://learn.microsoft.com/en-us/windows/win32/hyperv_v2/msvm-concretejob, sha256:a73527da5610f21b]`, span `sha256:8b2a1af413431dad`.

- Methods: `GetError`, `GetErrorEx`, `KillJob` (not supported), `RequestStateChange`. `Cancellable`: "does not guarantee that a
  request to cancel the job will succeed".
- `JobType` values relevant here: 14 Save Virtual Machine, 15 Restore Virtual Machine, 12 Start, 13 Power Off, 16 Shut Down,
  26 Pause, 27 Resume, 28 Reset, 50 Merging VHD Disks, 61 Import Virtual Machine, 62 Export Virtual Machine,
  63 Register Configuration, 64 Unregister Configuration, **70 Snapshot Virtual Machine, 71 Apply Virtual Machine Snapshot,
  72 Delete Virtual Machine Snapshot, 73 Clear Virtual Machine Snapshot State**, 140 Validate Planned Virtual Machine,
  141 Realizing Virtual Machine, 170 Backup Virtual Machine; reference points (Windows 10): 200 Convert Snapshot to Reference
  Point, 201 Create, 202 Delete, 203 Export, 204 Remove Associated Data, 209 Import Reference Point metadata. Also 198 Snapshot
  Collection (collections, Windows 10).
- `JobState`: 2 New, 3 Starting, 4 Running, 5 Suspended, 6 Shutting Down, 7 Completed, 8 Terminated, 9 Killed, 10 Exception,
  11 Service.
- `ErrorCode` is 0 when the job completed without error; `ErrorDescription`, `ErrorSummaryDescription` carry text.
- `TimeBeforeRemoval` is always 5 minutes ("00000000000500.000000:000"): a job instance disappears five minutes after it ends,
  so a poller must read the final state before then.
- `OperationalStatus` is always 2 (OK) and `HealthState` always 5: do not use them to detect failure; use `JobState` and
  `ErrorCode`.
- `PercentComplete` 0 to 100. Windows 10 notes mark 125, 160 to 162, 180/181, 190 to 209, 260 as added in Windows 10.

## msdocs:msvm-virtualsystemmanagementservice (read in full, 3 blocks)

Ref `msdocs:msvm-virtualsystemmanagementservice§methods`.
Cite: `Microsoft, Msvm_VirtualSystemManagementService class (updated_at 2021-01-07; retrieved 2026-12-06), §Methods [msdocs:msvm-virtualsystemmanagementservice, https://learn.microsoft.com/en-us/windows/win32/hyperv_v2/msvm-virtualsystemmanagementservice, sha256:852d00d24005efd2]`, span `sha256:f9a2a2ada232eb02`.

- The intro says the class has "methods for performing operations on virtual machines, such as cloning, snapshotting, and the
  importing or exporting of virtual machines". **The method table does not contain `CreateSnapshot`, `ApplySnapshot` or any
  snapshot-named creation method.** Snapshot-related methods present: `ExportSystemDefinition` ("a virtual machine, or a
  snapshot of a virtual machine, to a file"), `ImportSnapshotDefinitions` (searches a folder for snapshot definition files of a
  planned computer system "and creates a new snapshot on the planned computer system for every associated definition file"),
  `ImportSystemDefinition` (creates a planned computer system), `DefinePlannedSystem`, `ValidatePlannedSystem`,
  `RealizePlannedSystem` ("Validates the configuration of a planned virtual machine and converts it to a realized virtual
  machine"), `GetDefinitionFileSummaryInformation`, `GetSizeOfSystemFiles`, `GetSummaryInformation`,
  `ModifyDiskMergeSettings`, `UpgradeSystemVersion`, `ModifySystemSettings`, `DestroySystem`, `DefineSystem`.
- `RequestStateChange`, `StartService`, `StopService` on this class: "not supported".
- Properties: `Name = "vmms"`, `EnabledState = 2`, `RequestedState = 12`, `OperatingStatus` list includes 9 Migrating,
  10 Emigrating, 11 Immigrating, 12 Snapshotting (generic CIM values; the class page does not say when vmms sets them).
- Method pages are separate documents (`...-msvm-virtualsystemmanagementservice`) and **none is imported**.

## Snapshot service and snapshot method pages

- `msdocs_search "Msvm_VirtualSystemSnapshotService"`: **not found** (no matches). `msdocs_search "ApplySnapshot CreateSnapshot"`:
  **not found**.
- `msdocs:requeststatechange-msvm-computersystem`: **not found** ("is not imported"). The imported msdocs set has no method pages
  for the Hyper-V v2 classes; the list of imported documents includes only the class pages `msvm-bootsourcesettingdata`,
  `msvm-computersystem`, `msvm-concretejob`, `msvm-emulatedethernetportsettingdata`, `msvm-ethernetportallocationsettingdata`,
  `msvm-externalethernetport`, `msvm-guestcommunicationservice`, `msvm-imagemanagementservice`, `msvm-memorysettingdata`,
  `msvm-processorsettingdata`, `msvm-securityservice` (+ three method pages), `msvm-securitysettingdata`,
  `msvm-syntheticethernetportsettingdata`, `msvm-virtualethernetswitch`, `msvm-virtualsystemmanagementservice`,
  `msvm-virtualsystemsettingdata`, plus `hyperv-*` how-to pages.
- Consequence: the snapshot type enumeration comes only from `msdocs:msvm-virtualsystemsettingdata§properties` (already read in
  full per `docs/sources.md`), and the snapshot job types from `Msvm_ConcreteJob.JobType` 70 to 73 above. The snapshot
  service class, `CreateSnapshot`, `ApplySnapshot` and the `RequestStateChange` value table are all outside `primarysource`
  (Learn pages; tag L at best once copied).
- `msdocs_search "save state virtual machine saved"` hit `msdocs:msvm-virtualsystemsettingdata§properties` (a list ending
  "3 Save state. 4 Shutdown. 5..32768 Reserved", an automatic stop/shutdown action enumeration) and `Msvm_ConcreteJob.JobType`
  14 and 15. No page describes a saved-state file, its contents or its compatibility conditions.

## Searches for saved state, migration, compatibility (all negative unless stated)

- `msdocs_search "saved state RequestStateChange"`: only generic `RequestStateChange` method rows of other classes and
  `Msvm_ComputerSystem§methods`. Not found: any page on saved state.
- `msdocs_search "Msvm_VirtualSystemMigrationService compatibility"` and `"migration virtual machine compatibility processor"`:
  **not found.** `Msvm_VirtualSystemMigrationService` is not in the imported set. The only migration sentence is the
  `LimitProcessorFeatures` one above, plus `OperationalStatus[1] = 32774` and the `OperatingStatus` 9 to 11 labels.
  (The hits `hyperv-generation` and others are unrelated feature-by-generation text.)
- `msdocs_search "Saved 32773 Paused 32768 Suspended 32769"`: confirms only the Paused/Suspended prose in `Msvm_ComputerSystem`.
- `openspecs_search "virtual machine saved state migration compatibility processor features"`: only an unrelated `MS-WINPROTLP`
  hit. Consistent with `docs/sources.md`: `MS-HVRS§1` is the only relevant specification text and it gives no layout.
- No saved-state, `.vmrs`, `.vmgs`, `.vmcx` or migration-compatibility page was found anywhere in `msdocs` or `openspecs`.

## openspecs:MS-VHDX (chain validation only)

All five refs read in full. The ref given is the cite ref; each cite below is `openspecs_cite` output (first block of the ref).

### §2.2.3 Region table
Ref `openspecs:MS-VHDX§2.2.3¶1`, span `sha256:5d7aef82ee47804f`. Two copies, at file offsets 192 KB and 256 KB; "Updates to the
region table structures must be made through the log."
- §2.2.3.1 header (`openspecs:MS-VHDX§2.2.3.1¶1-5`): Signature 0x72656769 ("regi"); Checksum = CRC-32C over the whole 64 KB
  table with the field zeroed; EntryCount "MUST be less than or equal to 2,047"; Reserved 0.
- §2.2.3.2 entry (`openspecs:MS-VHDX§2.2.3.2¶1-9`): Guid unique in the table; FileOffset a multiple of 1 MB and at least 1 MB;
  Length a multiple of 1 MB; Required: if 1 and the region is not recognised "the implementation MUST refuse to load the VHDX
  file". Regions must not overlap each other, the log, nor payload/sector-bitmap blocks. Known regions: BAT
  `2DC27766-F623-4200-9D64-115E9BFD4A08` (required), Metadata `8B7CA206-4790-4B9A-B8FE-575F050F886E` (required).
- For a chain check: a differencing file is rejected if either region table fails signature or checksum, or names an unknown
  required region; this is the gate before any parent locator is read.

### §2.3 Log
Ref `openspecs:MS-VHDX§2.3¶1`, span `sha256:bf3320d0d1974399`. Ring buffer, MB-aligned, entries 4 KB aligned; "contain data that
MUST be rewritten when the file is reopened after an unexpected system failure event". The log is used for all metadata updates
except the header and "MUST NOT be used for updates to the payload blocks" (`§2.3¶1-10`). Updates not applied before a power failure
"will be detected, validated, and then replayed from the log on a subsequent open".
- For machinekit: a differencing disk with a non-empty log has not yet reached its final on-disk state. A read-only reader must
  either replay in memory or report the file as needing log replay; it must not write to a file that belongs to a VM. Log entry
  layout and replay conditions are in §2.3.1 onward (not part of this task; `vhdkit` covers it).

### §2.5 BAT
Ref `openspecs:MS-VHDX§2.5¶1`, span `sha256:15169f83df81b118`. One array of 64-bit entries; payload and sector bitmap entries
interleave, the bitmap entry for a chunk following that chunk's payload entries. Same layout for fixed, dynamic and differencing;
sector bitmap blocks are allocated only for differencing files. Entry count is derived from VirtualDiskSize (§2.6.2.2). For a
differencing file the last BAT entry must locate the last sector bitmap block covering the last payload sector.
- §2.5.1 entry (`openspecs:MS-VHDX§2.5.1¶1-5`): State bits 0 to 2, reserved bits 3 to 19 (MUST be 0), FileOffsetMB bits 20 to 63
  (44 bits); FileOffsetMB "must be unique across all the BAT entries when it is other than zero"; must be after the header section and not overlap any other structure.
- §2.5.1.1 payload states (`openspecs:MS-VHDX§2.5.1.1¶1-46`): 0 NOT_PRESENT, 1 UNDEFINED, 2 ZERO, 3 UNMAPPED, 6 FULLY_PRESENT,
  7 PARTIALLY_PRESENT; 4 and 5 reserved. 7 is valid only for differencing.
  - Read rule for a differencing disk: NOT_PRESENT means "the parent virtual disk SHOULD be inspected" (FileOffsetMB reserved);
    ZERO means zeros (MUST); FULLY_PRESENT means read the file and "the sector bitmap MUST NOT be inspected"; PARTIALLY_PRESENT means
    inspect the sector bitmap (which "MUST be already allocated and valid") and fall through to the parent for sectors not marked
    present. UNDEFINED and UNMAPPED allow several read behaviours (arbitrary, zero or prior contents): a chain walker must
    not rely on their content and must report them rather than guess.

### §2.6.2.1 File parameters
Ref `openspecs:MS-VHDX§2.6.2.1¶1`, span `sha256:4023c895987337ce` (`openspecs:MS-VHDX§2.6.2.1¶1-5`): BlockSize (4 bytes) "MUST be at
least 1 MB and not greater than 256 MB, and MUST be a power of 2"; bit A LeaveBlockAllocated ("Ignored if HasParent is set"); bit B
**HasParent**: "If set, the file is a differencing file, and one or more parent locators specify the location and identity of the
parent"; 30 reserved bits MUST be 0.
- Chain check: HasParent set requires a parent locator item in the metadata; HasParent clear requires none. A parent's BlockSize
  is not required to equal the child's by this page (the page says nothing either way); do not assume equality.

### §2.6.2.6.3 Parent locator
Ref `openspecs:MS-VHDX§2.6.2.6.3` (`openspecs:MS-VHDX§2.6.2.6.3¶1-8`), span `sha256:74e52a10b8714876` (first block cited).
- Locator type GUID `B04AEFB7-D19E-4A81-B789-25B8E9445913` is "the only parent-locator type defined". Entries are UTF-16 key/value
  pairs with no escapes: `parent_linkage` (GUID, lowercase with braces, MUST be present), `parent_linkage2` (optional),
  `relative_path`, `volume_path`, `absolute_win32_path`.
- Identity rule: at creation the implementation "MUST populate the parent's DataWriteGuid field" into `parent_linkage`; when
  opening the parent "the implementation MUST verify that the DataWriteGuid field of the parent's header matches one of these two
  fields". (This is the chain-integrity check: a parent modified after the child was made no longer matches.) The page's
  footnote <12> is not rendered in the extracted text.
- Path rule: at least one of `relative_path`, `volume_path`, `absolute_win32_path` MUST be present; evaluate in the order
  relative, volume, absolute ("absolute_path" in the page's wording). `relative_path` uses `\` and `..` relative to the
  child file. `volume_path` is `\\?\Volume{GUID}\...` and "MUST NOT contain other forms of Win32 paths". `absolute_win32_path`
  MUST begin with `\\?\`, followed by a drive letter or a UNC share. "Upon successful open of a chain, an implementation has to
  update any existing stale path entries to point to its current parent file": **a read-only reader must not do this write**; it
  should report stale entries instead.
- Not on this page: the metadata item layout around the locator (§2.6.1.x, §2.6.2.6 header with key/value entry offsets), which
  `vhdkit` covers.

## Not found (summary)

- `msdocs`: `Msvm_VirtualSystemSnapshotService`, `CreateSnapshot`, `ApplySnapshot`, `RequestStateChange` method page of
  `Msvm_ComputerSystem` (and its value table for 32768 to 32774), `Msvm_VirtualSystemMigrationService`, any saved-state page,
  any migration-compatibility check page.
- `Msvm_ComputerSystem` `EnabledState` values at and above 32768 as a table, and the state diagram (image only).
- `openspecs`: any saved-state file format, any live-migration compatibility statement (only `MS-HVRS§1`, already recorded).
