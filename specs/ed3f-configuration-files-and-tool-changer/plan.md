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
- [x] T1 Fixtures in `machsim-core/tests/fixtures/config/` (one per error case, line numbers by hand), tests, then
  `config`: parse, validate, the error line, equal on reloading, slot warnings. [1, 2, 3, 4, 5, 7]
- [x] T2 Tests, then `changer` and the timeline: shift by the change time, standing still, `ToolChange`/`Tool` times,
  slots and `not_in_magazine`, unknown tool, repeated and overlapping changes. [9, 10, 11, 12]
- [x] T3 Tests, then stream format 3 round trip and version errors. [14]
- [x] T4 Tests, then `Playback` with a changer: equal to m585 at change time 0, seek inside and after a wait, late live
  join. [8, 13, 20 core]
- [x] T5 CPU-time test with the ATC example. [22]
- [x] T6 Server: flags, `setup` (folders, stems, missing names, precedence), `Configure`/`Reload`, live refusal,
  exit before the socket; socket client tests. [6, 15, 16, 17, 18, 19, 20, 21]
- [x] T7 Shipped `config/` files and `docs/config-formats.md`; the test that every documented key occurs. [1]
- [x] T8 Dependency, wasm32 and `cargo deny` checks. [7]

Part B
- [x] T9 Tests, then the model and intents: drop-downs from `available`, one `Configure` per choice, `R`, live
  disabled, config error until the next `Hello`, warnings list, tool table rows, disconnected. [23, 24, 27, 28]
- [x] T10 Tests, then rack slot entities and the change highlight with its countdown. [25, 26]
- [x] T11 The panels in `ui`, rack meshes in `visuals`, the `#[ignore]` screenshot at a tool change. [29]

## Validation

Gate of CLAUDE.md §6 into one file; `cargo deny check`; `cargo build --target wasm32-unknown-unknown -p machsim-core`;
ignored tests once (`--run-ignored only`; the screenshot test needs a display or software Vulkan).

## Decisions on the way (Proposal)

- File layout: axes as `[axis.x]`, `[axis.y]`, `[axis.z]`; slot n of a magazine is drawn at
  `rack_x + (n - 1) * pitch` (the row runs along X). `flutes` and `length` are optional, `angle` is required for `v`
  and refused for the other kinds; a manual changer refuses rack keys and slots; a magazine needs `change_time_s`, the
  rack keys and at least one slot; a library needs at least one tool. Limits beyond the spec: steps per mm at most
  100 000, coordinates within +-100 000 mm, pitch at most 10 000 mm, diameter at most 100 mm, flutes 1 to 20, length
  at most 500 mm, thickness at most 1 000 mm. All in `docs/config-formats.md`.
- `travel_min >= travel_max` is reported at `travel_max` (the later key); a missing key at the header of its table
  (`[axis.y]`, `[[tool]]`; line 1 for the top level). A TOML type error without a key in its text gets the key of its
  line in front.
- `Hello` also carries `material` (`name`, `color`; `null` for the built-in stock), because criterion 15 needs the
  colour; `ToolInfo` gains `name`, `flutes`, `length` (omitted when absent).
- `ToolChange` is sent only for a change with a wait (`change_time_s` > 0), so a machine with 0 streams exactly as
  m585 (criterion 8). A repeated `ToolChange` (seek into a wait, late live client) has `at_ns` = now and
  `duration_ns` = the time left.
- `unknown_tool` and `unknown_slot_tool` are only raised when a tool table exists (a library file or `--tool`
  entries): with the built-in table every number is the default tool by definition, so the m585 runs stay quiet.
- Warnings of a change are sent once per playback, also when a seek replays past the change; a seek replay sends no
  `ToolChange` for changes that are over.
- `Configure` and `Reload` keep the speed; the last good configuration is also what the next client gets. Leaving a
  file for the built-in value is not possible from the app (the drop-downs list only `available`).
- App: `--screenshot-at <seconds>` seeks there instead of playing to the end (criterion 29 needs a picture during a
  change).
- `ServerMessage` and `NetEvent` allow `clippy::large_enum_variant` (the format 3 `Hello`); the server boxes its
  recorded source.

## Findings for the spec owner

- Criterion 9 cannot hold literally with `from` 1 and the change at exactly 10 s: the change to T1 before it also
  waits. The test uses firmware times T1 at 0, T2 at 5 s, next step at 7 s, which gives `ToolChange` at 10 s, `Tool`
  at 15 s and the step at 17 s as written.
- Criterion 20 ("if a change is running, `ToolChange` with the remaining duration" for a late live client): the live
  feed reaches the time of its last event, and a change's `Tool` is that event's own delayed copy, so a late client
  never joins inside a wait. `late_join` sends the repeat if it were so; the live feed's `ToolChange` messages reach
  every client while they follow.
- The material colour is in `Hello` but the stock mesh keeps its wood colour; colouring the stock is left for the
  UX review.

## Measured (2026-12-12, this machine)

| What | Measured | Ceiling |
|---|---|---|
| Server, `3axis-fast-a` with the ATC example at `Speed max` (process CPU) | 0.03 s | 4.4 s |
