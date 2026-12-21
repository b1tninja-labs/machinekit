# Request to the primarysource owner (own.ps, approved in principle 2026-12-20)

Not an edit of `primarysource`; a note for its owner or session. Admit, as read-only collections:

1. Hypervisor Top Level Functional Specification (6.0b or the current Learn TLFS pages): hypercalls, synthetic MSRs, SynIC, synthetic timers, partition privileges, reference TSC. Currently local copies only.
2. Windows Hypervisor Platform API pages (Learn `virtualization/api/hypervisor-platform`): partition, VP registers and state types, capabilities, migration and time calls, emulator. `msdocs_search` finds none today.
3. The VM Saved State Dump Provider API pages (`vmsavedstatedump.h`, Learn) and the VMBus client library pages.
4. Hyper-V WMI v2 method pages (`RequestStateChange`, snapshot service, migration service): `msdocs` has class pages only.

Why: about a dozen `ROADMAP.md` rows in this repository are tagged L (local file) and would become P.
Known defect to preserve and flag, not fix: the TLFS partition-privilege-mask block repeats `Reserved` and lists `PostMessages` twice (`docs/notes-whp-state.md`).
