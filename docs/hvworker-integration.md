# How a WHP monitor exports and imports state

`hvworker` is the intended first consumer: a user-mode monitor on the Windows Hypervisor Platform. This note is the
interface machinekit proposes to it. It describes no internals of that project.

## 1. What an export is

An export is taken from a *quiesced* monitor:

1. stop every VP at a defined boundary;
2. suspend partition time (`WHvSuspendPartitionTime`: no VP may be running);
3. read, per VP: the registers, the XSAVE, local APIC and SynIC state blobs, and the MSRs the monitor handles itself;
4. record the partition properties the monitor set;
5. read guest memory (the mapped ranges);
6. ask every device model for its state (section 3);
7. write `mkstate` (`formats.md` §4) through an injected sink.

Memory is the bulk; it may be written to a sibling file referenced from the manifest.

## 2. What an import is

A fresh partition built from the manifest, ordered as WHP requires: create it and set properties, set it up, map memory,
create VPs, set registers then per-VP state and MSRs, rebuild devices (VMBus channels with the same relids and GPADLs),
resume time and run. Failure at any step discards the new partition: an import never modifies the source file.

## 3. The device-state trait

    pub trait SaveState {
        const ID: &'static str;      // stable device kind
        const VERSION: u32;          // per-device state version
        fn save(&self, out: &mut dyn StateSink) -> Result<(), StateError>;
        fn load(&mut self, version: u32, input: &mut dyn StateSource) -> Result<(), StateError>;
    }

`load` rejects a version it does not know and never panics on a hostile blob. A device with host-side resources saves its
guest-visible state and documents what it does not restore. Clock anchors need one rebase rule shared by all timed
devices. Where the trait lives is `own.hvrepo`.

## 4. What cannot be captured by this route

- Channels that live inside Microsoft's own worker process (that is the Hyper-V saved-state problem, `ROADMAP.md` M7).
- Anything inside a host-side network switch or relay.
- In-flight IO, unless the device drains it before save (`compatibility.md`).

## 5. Staging

| Step | Done when |
|---|---|
| H0 | the monitor has a stop handle and a quiesce point |
| H1 | every x64 state type can be read and written |
| H2 | pure chipset models round-trip through `SaveState` without a partition |
| H3 | a halted, tiny guest is saved to `mkstate`; `machinekit inspect` and `validate` read it |
| H4 | a guest stopped mid-boot is resumed |
| H5 | VMBus and synthetic device state |

## 6. WHP's own migration group

`WHvStartPartitionMigration` and siblings serialise a partition in an opaque form to another process on the same host.
They could back a fast same-host move with no `mkstate`. They produce no inspectable file and do not carry a monitor's
emulated devices, so they complement rather than replace this plan.
