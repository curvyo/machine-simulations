# Plan: Configuration files, tool table and tool changer

Spec: [specification.md](specification.md), ADRs: [adrs.md](adrs.md). Issue #6, branch `issue-6-configuration`.
Fragen 330y, yjr6 and bm1h: default A (unknown tool warns once and cuts as a flat 6 mm; the m585 flags stay as
overrides; the view swaps the tool at the end of the change time). Numbers in brackets are acceptance criteria.

## Affected

- `machsim-core`: new module `config` (the three TOML formats, `format_version` 1, validation with
  `<file>:<line>:<column>`, slot warnings; text in, values out); new module `changer` (`Changer` enum `Manual` and
  `Magazine`, the timeline that delays every event after a `ToolChanged` by the change time and records each change
  with its warnings); `cut::ToolTable` keeps the name, flutes and length of library tools; `stream` format 3
  (`Hello.config`, `available`, `changer`, `warnings`, `material`, `ToolInfo` name/flutes/length, `ToolChange`,
  `Warning`, `Configure`, `Reload`, error code `config`); `playback` plays the rebased events, sends `ToolChange` and
  `Warning`, repeats a running change after a seek and to a late live client. New dependency `toml` (MIT OR Apache-2.0).
- `machsim-server`: flags `--config`, `--machine`, `--tools`, `--material` with the m585 flags as overrides; a `setup`
  module reads the files (folders, stems, error for a missing name); `Configure` and `Reload` on recorded runs,
  `Error unsupported` on live runs; config errors exit before the socket exists.
- `config/`: the six shipped examples. `docs/config-formats.md`: every key with an example and range.
- `machsim-app`: model folds format 3 (config, available, changer, change in progress, warnings, config error);
  intents `Choose`, `Reload` (`R`), `ToggleSetup` (`P`); rack slot entities; the Setup panel, tool table, magazine,
  warnings list and the readout's change line; screenshot at a time (`--screenshot-at`).

## Tasks

Part A
- [ ] T1 Fixtures in `machsim-core/tests/fixtures/config/` (one per error case, line numbers by hand), tests, then
  `config`: parse, validate, the error line, equal on reloading, slot warnings. [1, 2, 3, 4, 5, 7]
- [ ] T2 Tests, then `changer` and the timeline: shift by the change time, standing still, `ToolChange`/`Tool` times,
  slots and `not_in_magazine`, unknown tool, repeated and overlapping changes. [9, 10, 11, 12]
- [ ] T3 Tests, then stream format 3 round trip and version errors. [14]
- [ ] T4 Tests, then `Playback` with a changer: equal to m585 at change time 0, seek inside and after a wait, late live
  join. [8, 13, 20 core]
- [ ] T5 CPU-time test with the ATC example. [22]
- [ ] T6 Server: flags, `setup` (folders, stems, missing names, precedence), `Configure`/`Reload`, live refusal,
  exit before the socket; socket client tests. [6, 15, 16, 17, 18, 19, 20, 21]
- [ ] T7 Shipped `config/` files and `docs/config-formats.md`; the test that every documented key occurs. [1]
- [ ] T8 Dependency, wasm32 and `cargo deny` checks. [7]

Part B
- [ ] T9 Tests, then the model and intents: drop-downs from `available`, one `Configure` per choice, `R`, live
  disabled, config error until the next `Hello`, warnings list, tool table rows, disconnected. [23, 24, 27, 28]
- [ ] T10 Tests, then rack slot entities and the change highlight with its countdown. [25, 26]
- [ ] T11 The panels in `ui`, rack meshes in `visuals`, the `#[ignore]` screenshot at a tool change. [29]

## Validation

Gate of CLAUDE.md §6 into one file; `cargo deny check`; `cargo build --target wasm32-unknown-unknown -p machsim-core`;
ignored tests once (`--run-ignored only`; the screenshot test needs a display or software Vulkan).
