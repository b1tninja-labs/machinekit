# machinekit

Read-only parser, inspector, validator and converter for VM machine state (Hyper-V saved state and checkpoints, WHP partition state) for handing a VM between vmms and a user-mode WHP worker

Status: scaffold plus plan. Nothing here is implemented beyond `name()`. Start with `PLAN.md` (what is knowable and what is not),
`ROADMAP.md` (obligation matrix and owner decisions), `docs/compatibility.md` and `docs/hvworker-integration.md`.

## Use

    cargo add machinekit    # after the first publish; the name is not yet reserved
    cargo run

## Develop

    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
    cargo doc --no-deps

Minimum supported Rust version: 1.85 (see `docs/msrv.md`). Contributing: `CONTRIBUTING.md`.
