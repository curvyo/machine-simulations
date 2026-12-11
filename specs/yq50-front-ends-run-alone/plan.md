# Plan: Front ends for grblHAL and `machsim-ctl run`

Spec: [specification.md](specification.md), ADRs: [adrs.md](adrs.md). Issue #7, branch `issue-7-front-ends`.
Frage k8mr: A (idle marker `I` in the tap, rebased in `machsim-firmware-io`). Numbers in brackets are acceptance criteria.

## Affected

- `machsim-core`: parser and `FirmwareEvent` learn the tag `I` (`Idle`); `ClockRate::hz()`. Old files stay parsable.
- `firmware-patches/grblhal-sim-event-tap.patch`: flush per event line (6), `I` marker (14-17), listen on loopback only.
- New crate `machsim-firmware-io` (library, `thiserror`): `locate`, `Firmware` (process, workdir, event file, setup lines,
  clean stop), `Broker` (one persistent upstream connection to the simulator, TCP front end on 127.0.0.1, pty front end,
  one sender at a time), `rebase_idle`.
- New crate `machsim-ctl` (binary, `anyhow`): `machsim-ctl run`.
- Dependencies: `rustix` (pty, termios; MIT OR Apache-2.0), `signal-hook` (SIGINT/SIGTERM flag; MIT OR Apache-2.0), `anyhow`.
- Tests: a stand-in simulator `machsim-firmware-io/tests/stand_in/stand_in.py` (python3, as the other scripts) speaks the
  simulator's command line, replies like it and writes an event file with `I` markers; live tests are `#[ignore]`.

## Tasks

Part A
- [ ] T1 Tests for the stand-in-driven run: start, port line, `$I`, `?` unchanged, job with `ok` handshake and `~`, clean stop, event file parses and sums. [1, 2, 3, 4, 11]
- [ ] T2 `Firmware::start` / stop, `locate`, errors (missing binary, port taken, early exit), no orphan. [1, 4, 7]
- [ ] T3 `Broker` with the TCP front end; clients may leave and come back. [2, 8]
- [ ] T4 `machsim-ctl run` (`--tcp`, `--events`, `--firmware`, `--speed`, `--setup`, `--exit-when-idle`), SIGINT/SIGTERM. [1, 4, 7, 8, 9]
- [ ] T5 Tap patch: flush per line. [6]
- [ ] T6 `#[ignore]` live tests against the built simulator: handshake job, 500 s at `--speed 0`, 1x real time, determinism of two runs. [3, 5, 6, 10]

Part B
- [ ] T7 Core: tag `I`, `Idle` event; ADR note and format note. [14-17 via the format]
- [ ] T8 Tap patch: `I` marker. [14-17]
- [ ] T9 `rebase_idle` and `--idle-gap`, `--rebased`; tests with the stand-in (pauses, dwell, tool wait). [14, 15, 16, 17]
- [ ] T10 pty front end and one sender at a time. [12, 13]
- [ ] T11 Live check of the pty and of the rebased stream. [12, 14, 15, 16, 17]

## Validation

Gate of CLAUDE.md §6 once into a file; `cargo deny check`; `cargo build --target wasm32-unknown-unknown -p machsim-core`;
live tests once with `cargo nextest run --workspace --run-ignored only` after `scripts/build_grblhal.sh`.

## Decisions on the way (Proposal)

- One broker for every front end: the simulator keeps a single connection from `machsim-firmware-io` for the whole run,
  clients (TCP, pty) are bridged to it. That is what makes "one sender at a time" and "client leaves, another comes" work and
  keeps the simulator's own TCP port (all interfaces upstream) private on loopback.
- Idle marker: the tap writes `<tick> I 1` when the simulator polls the sender and finds nothing while the core is idle
  (or waits for a tool change) with no dwell running, and `<tick> I 0` when the next byte arrives.
- Wall-time instead of thread CPU time in the live speed tests: the work happens in a child process.
