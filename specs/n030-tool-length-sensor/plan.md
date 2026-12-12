# Plan: Tool length sensor (n030, issue #34)

Branch `issue-34-tool-length-sensor`. Part A (headless) first, then part B (view). Tests first for core logic;
criterion numbers are those of `specification.md`.

## Affected crates

- `machsim-core`: `config` (setter, plate, `gauge_length`, `[stock] top_z`), `probe` (new module: contact model, rule
  text, level transitions), `cut` (gauge length in cutting), `event`/`parse`/`state` (`P` event), `stream` (format 4:
  `Hello.probes`, `tools[].gauge_length`, `Probe`), `playback` (`Probe` messages, state after a `Reset`).
- `machsim-firmware-io`: writes the rule file, passes `-P` (`Config.probe_rules`).
- `machsim-server`, `machsim-ctl`: flags and loading, rules for the live run.
- `firmware-patches/grblhal-sim-event-tap.patch`, `scripts/build_grblhal.sh`: `-P`, step counter, `P` event,
  `NGC_EXPRESSIONS_ENABLE`.
- `machsim-app` (part B): setter and plate in the scene, tool at its gauge length, probe line in the readout, gauge
  column.
- `config/`, `tests/fixtures/`, `docs/config-formats.md`.

## Tasks (part A)

- [x] A1 Config keys and shipped examples (criteria 1, 2, 3).
- [x] A2 Gauge length in `StockRun::cut` (criterion 4).
- [x] A3 `machsim_core::probe`: contact model, rules, transitions (criteria 5, 6, 7).
- [x] A4 `P` event in parser, state, idle rebasing (criteria 7, 13 groundwork).
- [x] A5 Stream format 4 and playback `Probe` (criteria 16, 17).
- [x] A6 Tap patch `-P`, build script flag, `machsim-firmware-io` `-P` (criteria 8, 9, 12, 14, 15, 19).
- [x] A7 `machsim-ctl` / `machsim-server` flags, programs `tool-length*.nc` (criteria 10, 11, 13, 17, 18).

## Tasks (part B)

- [x] B1 Setter and plate in the scene (criterion 20).
- [x] B2 Tool at its gauge length (criterion 21).
- [x] B3 Probe state in the readout, gauge column (criterion 22).
- [x] B4 Screenshot test (criterion 23).

## Validation

Gate of CLAUDE.md §6 into a file; the `#[ignore]` suite once under `xvfb-run`; screenshots of the probe-router example
at the setter and plate contact.
