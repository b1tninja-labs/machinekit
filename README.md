# machinekit

A general tool for VM machine state: parse, inspect, validate, diff and convert saved states, snapshots and
suspend/resume images across hypervisors, with the aim of moving a machine from one to another where the formats and
the hardware allow it. It never runs, resumes, deletes or modifies a VM.

## Status

Early. Nothing reads another hypervisor's saved-state files yet. Conversion is a library over state you have already
read; the `convert` command rewrites `mkstate` files only.

| Works today | Not built |
|---|---|
| `mkstate`, this project's own versioned state container | readers for Hyper-V saved state, Xen and QEMU |
| the x86-64 state model: registers, MSRs, XSAVE, APIC, chipset, SynIC, VMBus | a `convert` command for any source or target but `mkstate` |
| consistency checks and a source/target compatibility matrix | export and import in any hypervisor |
| WHP register mapping and an import plan, with no platform calls | live access to a partition |
| `machinekit inspect`, `validate`, `diff`, `convert` (`mkstate` to `mkstate`), `mem read`, `mem translate` (flat dump, or ELF core file up to 64 GiB, neither loaded whole, taking `p_paddr` as guest-physical, which is assumed) | |
| decoding KVM state structures from bytes you supply (library only) | |
| a checkpoint tree from a JSON export you supply (library only) | |
| `machinekit chain`: the parent GUID check of a VHDX/AVHDX chain, over the files you name | |
| converting KVM structures, a WHP import source or `mkstate` to `mkstate` or WHP register values, with a loss report (library only) | |

The Hyper-V `.vmrs`, `.vmcx` and `.vmgs` byte layouts are undocumented; `PLAN.md` says what that rules out.
`ROADMAP.md` is the obligation matrix and the owner decisions; `docs/compatibility.md` and `docs/architecture.md`
cover the rest.

## Use

Not published to a registry (`publish = false`). The build needs a checkout of
[`vhdkit`](https://github.com/b1tninja-labs/vhdkit) next to this one, in a directory named `vhdkit`. From a checkout:

    cargo run -p machinekit -- inspect <file>
    cargo run -p machinekit -- validate <file>
    cargo run -p machinekit -- diff <a> <b>
    cargo run -p machinekit -- convert <in> --to mkstate <out>
    cargo run -p machinekit -- mem translate <dump> <cr3> <gva>
    cargo run -p machinekit -- chain <leaf.avhdx> <parent.avhdx> <base.vhdx>

## Develop

    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
    cargo doc --no-deps

Minimum supported Rust version: 1.85 (see `docs/msrv.md`). Contributing: `CONTRIBUTING.md`.
