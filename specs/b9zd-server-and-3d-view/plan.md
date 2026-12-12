# Plan: Simulation server and 3D view

Spec: [specification.md](specification.md), ADRs: [adrs.md](adrs.md). Issue #4, branch `issue-4-server-3d-view`.
Fragen 8k64 and f7vs: A (Unix socket 0600; no pause, speed or seek on live runs). Numbers in brackets are acceptance criteria.

## Affected

- `machsim-core`: `serde` newtype derives on the units; new modules `stream` (messages, JSON lines, `format_version`) and
  `playback` (play, pause, speed, seek over a `Run`, and the live feed; time is a value); `Run::machine()`.
  New dependencies `serde`, `serde_json` (pure; the w51j dependency test is widened to them).
- New crate `machsim-server` (binary, `anyhow`): arguments, Unix socket, one client at a time, recorded source and live source
  (`machsim-firmware-io`: starts the simulator, sends the program with the `ok` handshake, tails the event file).
- New crate `machsim-app` (binary, Bevy + `bevy_egui`, depends on `machsim-core` only), part B.
- CI: apt packages for Bevy's windowing and Vulkan libraries.

## Tasks

Part A
- [x] T1 Tests, then `stream`: every message round-trips on one line; decode errors name line or version; blank lines. [1, 2]
- [x] T2 Tests, then `playback` (recorded): start, ticks with a fake clock (deltas as values), pause, speed, max sampling,
  seek, end, replay is byte-identical, out of travel. [4-10]
- [x] T3 Tests, then `machsim-server` recorded: hello, streaming, busy, errors, signals, socket mode, CPU time. [3, 4, 5, 7, 8, 11, 12, 13]
- [x] T4 Dependency tests: core and server free of Bevy, egui, windowing; core free of I/O crates. [14]
- [x] T5 Live source in `playback` (`Playback::live`, late join) and in the server (firmware thread, sender, tail); tests with the
  stand-in; one `#[ignore]` test against the real simulator. [15, 16, 17]

Part B
- [x] T6 Check which Bevy features build here; pin the version; `cargo deny`; CI packages. [26]
- [x] T7 Scene logic under `MinimalPlugins`: travel box, camera framing, tool and axes transforms, trail. [18, 19, 20, 21]
- [x] T8 Controls, readout, orbit camera, connection handling (in-process stream, no window). [22, 23, 24, 25]
- [x] T9 Window, egui widgets, `--screenshot`; `#[ignore]` screenshot test. [27]

## Validation

Gate of CLAUDE.md §6 into a file; `cargo deny check`; `cargo build --target wasm32-unknown-unknown -p machsim-core`;
ignored tests once (`--run-ignored only`).

## Decisions on the way (Proposal)

- No `Clock` trait in the server: playback takes wall time as a value, so the tests of criteria 6 and 9 feed deltas directly and
  the real loop only measures `Instant`s. The ADR note's "test double" is the plain value.
- Control handling (`ClientMessage` to `ServerMessage`s, including `unsupported`) is in `machsim_core::playback`, so the server is
  only sockets, threads and the tick loop.
- Error code `failed` (firmware exited, event file unreadable) is added to `busy`, `unsupported`, `bad_message` (criterion 17).
- Recorded sampling: a `Position` at every 10 ms of simulated time that moved the tool, plus one at the end of every wall tick
  (not at speed `max`), plus a forced one before `Ended`, after `Reset` and at the start.
