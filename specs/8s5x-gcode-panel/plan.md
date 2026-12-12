# Plan: G-code panel (8s5x, issue #38)

Branch `issue-38-gcode-panel`. Part A (headless) first, then part B (view). Tests first for core logic; criterion
numbers are those of `specification.md`.

## Affected crates

- `machsim-core`: `event` (`Line`), new `program` module (`Program`), `parse` (`L`, `G`; `parse_event_file`),
  `state` (`line`), `lines` (line over time, seek by line), `run` (program, `line_at`, `first_event_of`),
  `stream` (format 5: `Hello.program`, `Program`, `Line`, `SeekLine`, `no_motion`), `playback` (`Line` messages,
  `Program` messages, `SeekLine`).
- `machsim-firmware-io`: new `sender` module (numbering `N<line>`, limits, the send loop moved from the server),
  program block written into the event file before the firmware starts (`Config.program`), idle rebasing keeps `L`
  with the `S` after it.
- `machsim-server`: program from the event file or the live file, `Program` messages, `SeekLine`.
- `machsim-ctl`: `run --gcode` for grblHAL (sender with numbering, program block).
- `firmware-patches/grblhal-sim-event-tap.patch`, `scripts/build_grblhal.sh`: `L` event, `-E` opened for append, one
  core field (`st_block_t.line_number`, see the dated note in adrs.md), patch applied to the simulator and its core.
- `tests/stand-in`: numbered lines, `L` markers, append mode. `tests/fixtures/`: `3axis-lines` and README.
- `machsim-app` (part B): panel module `gcode_panel` with its logic, key `G`, readout line, click to seek.

## Tasks (part A)

- [ ] A1 Core: event, program, parser, state, line over time, seek (criteria 1, 2, 6).
- [ ] A2 Stream format 5 and playback messages (criteria 7, 8, 9, 10, 11, 12).
- [ ] A3 Sender with numbering and limits; program block; rebasing (criteria 3, 14, 15).
- [ ] A4 Tap patch, build script, stand-in (criteria 4, 5, 16).
- [ ] A5 Fixture `3axis-lines` recorded (criteria 4, 5, 6).
- [ ] A6 Server: recorded and live program, `SeekLine`; `machsim-ctl run --gcode` (criteria 8 to 14).

## Tasks (part B)

- [ ] B1 Panel logic: rows, highlight, follow, status line (criteria 17, 18, 19, 21, 22).
- [ ] B2 Wiring: click seeks, errors, live tooltip, key `G`, readout, panel stacking (criteria 20, 23).
- [ ] B3 Screenshot test (criterion 24).

## Validation

Gate of CLAUDE.md section 6 into a file; the `#[ignore]` suite once under `xvfb-run`; screenshots of the panel at two
times and after a click-seek into the scratchpad.
