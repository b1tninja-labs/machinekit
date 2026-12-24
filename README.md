# machinekit

A general tool for VM machine state: parse, inspect, validate, diff and convert saved states, snapshots and
suspend/resume images across hypervisors, with the aim of moving a machine from one to another where the formats and
the hardware allow it. It never runs, resumes, deletes or modifies a VM.

## Status

Early. Nothing reads another hypervisor's files yet, and nothing converts between formats.

| Works today | Not built |
|---|---|
| `mkstate`, this project's own versioned state container | readers for Hyper-V saved state, Xen, QEMU and KVM |
| the x86-64 state model: registers, MSRs, XSAVE, APIC, chipset, SynIC, VMBus | `convert` and `validate --target` commands |
| consistency checks and a source/target compatibility matrix (library only) | export and import in any hypervisor |
| WHP register mapping and an import plan, with no platform calls | live access to a partition |
| `machinekit inspect`, `diff`, `mem read`, `mem translate` | |

The Hyper-V `.vmrs`, `.vmcx` and `.vmgs` byte layouts are undocumented; `PLAN.md` says what that rules out.
`ROADMAP.md` is the obligation matrix and the owner decisions; `docs/compatibility.md` and `docs/architecture.md`
cover the rest.

## Use

Not published to a registry (`publish = false`). From a checkout:

    cargo run -p machinekit -- inspect <file>
    cargo run -p machinekit -- diff <a> <b>
    cargo run -p machinekit -- mem translate <dump> <cr3> <gva>

## Develop

    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
    cargo doc --no-deps

Minimum supported Rust version: 1.85 (see `docs/msrv.md`). Contributing: `CONTRIBUTING.md`.
