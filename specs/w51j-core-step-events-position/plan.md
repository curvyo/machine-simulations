# Plan: Core: step events to machine position

Spec: [specification.md](specification.md), ADRs: [adrs.md](adrs.md). Issue #3, branch `issue-3-core-step-events`.
Frage 5nke: A (fixtures committed). Numbers in brackets are acceptance criteria.

## Affected

- New: Cargo workspace (`Cargo.toml`, `clippy.toml`, `deny.toml`, `.config/nextest.toml`,
  `.github/workflows/ci.yml`), crate `machsim-core` (ADR 0nvx), `tests/fixtures/`, `firmware-patches/`,
  `scripts/build_grblhal.sh`.
- `machsim-core/src`: `units.rs` (newtypes, tick to ns), `event.rs` (`FirmwareEvent`), `parse.rs`
  (event-file parser), `machine.rs` (`Machine`, `generic-3axis`), `state.rs` (`MachineState`, `OutOfTravel`),
  `run.rs` (`Run`, `position_at`).
- Dependencies: `thiserror` (MIT OR Apache-2.0); dev only `flate2` (MIT OR Apache-2.0, pure-Rust backend).

## Tasks (tests first, in `machsim-core/tests/`)

- [x] T1 Workspace, toolchain target, lints, `deny.toml`, nextest profiles, `ci.yml` (gate of CLAUDE.md §6, wasm32 job). [14, 17]
- [x] T2 Fixtures copied from the spike with `tests/fixtures/README.md` (simulator and patch commits, input, command line, totals). [9-12]
- [x] T3 Units and tick to ns (`Ticks::to_ns`). [1]
- [x] T4 `FirmwareEvent` and the parser, errors with line numbers, blank lines, equal ticks keep file order. [2, 3, 4]
- [x] T5 `Machine` / `generic-3axis`, `MachineState::apply`: steps, positions, unknown axis, out of travel. [5, 6, 7]
- [x] T6 `Run` and `position_at`. [8]
- [x] T7 Fixture tests with hand-written expected totals. [9, 10, 11, 12]
- [x] T8 Determinism and dependency test (`Cargo.toml` and `Cargo.lock` closure of the normal dependencies). [13]
- [x] T9 wasm32 build verified locally and as CI job. [14]
- [x] T10 Part B: `scripts/build_grblhal.sh`, `firmware-patches/grblhal-sim-event-tap.patch`, `#[ignore]` live test. [15, 16, 17]

## Validation

Gate of CLAUDE.md §6 once into a file; `cargo build --target wasm32-unknown-unknown -p machsim-core`;
`cargo deny check`; the live test with `cargo nextest run --workspace -E 'test(live)' --run-ignored only`.

## Decisions on the way (Proposal)

- `FirmwareEvent::Step.negative` holds only axes that stepped (`dir & step`): the firmware's direction
  register keeps stale bits of idle axes, so this makes direction per step comparable between runs (11).
- Out of travel is reported for every step that ends outside `[min, max]` (tolerance 1e-6 mm).
- Fixtures sit in the repository-root `tests/fixtures/`, shared with later crates.
