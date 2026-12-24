# Instructions for coding agents

`machinekit` is a Rust workspace (edition 2024, MSRV 1.85). Read `docs/layout.md` before adding modules, then `PLAN.md`, `ROADMAP.md` and `docs/formats.md`.

## Commands

Run these from this directory; all four must pass before a change is done.

    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
    cargo doc --no-deps

## Invariants

- `unsafe` is forbidden by the lint table in `Cargo.toml`; do not relax it to make something compile.
- Never run `cargo fmt` or `cargo clippy --fix` outside this directory.
- Do not raise `rust-version` without updating `clippy.toml`, `docs/msrv.md` and CI together.
- Do not add a dependency without saying why in the commit message.
- Write scratch output outside the repository; `git add -A` will commit it.
- A test that cannot fail is not a test: break the code once, watch it fail, revert.
- Commit messages carry no AI attribution trailer.

## machinekit specifics

- **Read-only on Hyper-V.** Never run, resume, delete or modify a VM or its files; never list or open the host's Hyper-V
  data directories; no elevation; no Windows feature changes; no downloads without the owner's yes in chat.
  Tests build their fixtures in a temp directory. No VM file, image or Microsoft binary is vendored.
- **No format claim from memory.** The byte layout of `.vmcx`, `.vmrs` and `.vmgs` is undocumented (`docs/formats.md`); a row
  anchored on `G` or `U` is not `[ok]`. Do not fill the gap by guessing; the evidence route is `own.ghidra`, which is the owner's call.
- **Ghidra.** Any existing analysis project is read-only for this project until `own.ghidra` is answered; no import,
  rename or save.
- **Consumers are read-only here**; `docs/hvworker-integration.md` is a proposal for the first one.
- Every parser takes `Limits` and is tested against truncation at every prefix (`docs/architecture.md` §Bounds).
- A sibling by path (`vhdkit`) needs a line in `ROADMAP.md` first.
- Owner decisions (`own.*` in `ROADMAP.md`) are not yours to take.
- Do not push beyond what the owner asked; `origin` is the public `b1tninja-labs/machinekit`; never push `private-history` there.
