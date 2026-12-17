# Plan: laser cutter support, parts A and B (issue #71)

Spec: [specification.md](specification.md) (UX notes inside it), ADRs [adrs.md](adrs.md) and dnm7. Branch
`issue-71ab-laser-machine`. Criteria 1-17 only; parts C (dose map, criteria 18-28) and D (framing, criteria 29-33) are not
built here. Frage zne9: default A (it only decides part C). Stream format 11 (10 is on `main`).

## Affected crates

- `firmware-patches/grblhal-sim-event-tap.patch`: the PWM path (`Q` event, three decimals, `spindle_update_caps`).
- `machsim-core`: `SpindleS` (thousandths), the `Q` event and decimal `M` in the parser, `FirmwareEvent::Power`, `laser.rs`
  (spec, curve, setup lines), `Machine::laser` and the phantom Z, `kind`/`[laser]` in the machine file, catalog mapping,
  `Hello.machine.kind`/`laser`, `Available.machine_kinds`, `Power` message, warnings `z_without_axis` and
  `tool_change_on_laser`, format 11.
- `machsim-firmware-io`: nothing for rebasing (`Q` is moved like `M` by the existing rule, tested).
- `machsim-ctl`, `machsim-server`: the laser setup lines after the catalog's and before the scenario's;
  `Available.laser_machines` from the machine files.
- `machsim-app`: start screen rows enabled, laser head, beam, air ring, readout, Job tab without tool sections.
- `config/`: `diode-laser-10w`, `plywood-3mm`, job `laser-demo`, program `laser-square.nc`, scenario `laser-sender.toml`.

## Tasks (test first; each names its criteria)

1. [x] Patch: `Q`, decimal `M`, `$30`/`$32` without a restart; rebuilt (1, 2, 3, 6).
2. [x] core: `SpindleS`, `Q` and decimal parsing, rebasing test (3, 4).
3. [x] stand-in: `$30`, `$32`, S words, `Q` lines (gate tests without firmware) (5).
4. [x] core: readout values, dump `spindle.rpm`, stream `Spindle.s` and `Power` (5, 15).
5. [x] core: `LaserSpec`, power curve, setup lines (7, 9, 13, 15).
6. [x] core: machine file `kind`, `[laser]`, the error cases, fixtures (7, 8).
7. [x] core: `Machine` laser and phantom Z, warnings `z_without_axis`, `tool_change_on_laser`, no tool/probe lines (10, 11, 16).
8. [x] core: catalog mapping, `runnable`, facts rows, `resolve`, listing (17).
9. [x] ctl and server: laser setup lines at `run` and at a live Start (9, 17).
10. [x] app: scene shape data (laser head, beam, air ring), readout lines, Job tab, start screen rows (12-16).
11. [x] config files, README, docs/config-formats.md, spec cross-notes (7, 9).
12. [x] real-firmware tests (ignored) for 1, 2, 3, 6, 9; gate; screenshots.

## Notes for the review (Proposals)

- `SpindleS` replaces `Rpm`: S in thousandths; `FirmwareEvent::Spindle.s`, stream `Spindle.s` (thousandths) and the new
  `Power { at_ns, s, watts }`.
- A laser without `[axis.z]` gets a phantom Z (steps 250/mm, travel 0..0) so the firmware's third axis has a place; its
  steps draw nothing and give one `z_without_axis` warning.
- Criterion 4 says rebasing moves `Q` like `M`. Built differently: a `Q` inside an idle group is written at the rebased tick of the
  first step after the group (as `L` is), because the line before it is often an `M` line with the host's latency, and a `Q` moved
  to its tick differed by 0.5 ms between two real runs, which criterion 3 forbids (the ignored test `c03` found it).
- Criterion 6 (CPU time within 5 percent of the unpatched simulator) is not met and cannot be by this change: the tap patch that
  is on `main` already costs 0.36 s against 0.23 s unpatched on `grblhal-3axis.nc` from stdin (median of 7, no tap file; 0.41 s with
  it), and the new patch costs the same as the old one (0.358 s against 0.369 s without the tap, 0.412 s against 0.408 s with it). The
  ignored test `c06_the_patch_changes_no_motion` checks what is checkable: the planner's block file is byte for byte the same with
  the tap on and off and, with `MACHSIM_UNPATCHED_SIM` set to an unpatched build, the same as the unpatched simulator's; it prints
  the CPU times (2026-12-16, re-measured with an unpatched build in `firmware/grblhal-sim-unpatched`, which the test now finds by itself: blocks identical; 140 ms unpatched against 490 ms patched without and 580 ms with the tap, one run each, so the 5 percent bound is still far off and still waits for the customer's decision). The cause of the base cost is not looked for here (a note for the lead).
- `Power { at_ns, s, watts }` is part of the stream from this build (the spec places it in part C), because the readout and the beam
  need every power change; `watts` is `null` on a mill.
- `config/machines/diode-laser-curve.toml` ships now (the spec lists it with the presets of part C): the documented key `curve`
  needs a shipped file that uses it (a test of ed3f). `plywood-3mm` has no `[laser]` keys yet and `cell = 0.5` (the flat sheet is drawn from the stock grid: at 0.15 mm its
  2.7 million cells made a picture take 290 s on software rendering instead of 20 s, and 0.1 mm is over the heightmap limit); part C
  changes both.
- A machine file's `s_max` default and `air_assist` default are not tagged `assumed` in the Job tab (only a database entry's are,
  from `Hello.machine_facts`): the file does not say which keys it left out.
- `Hello` now resets the readout's spindle and coolant (a new run starts with everything off).
- The Tools tab is hidden on a laser (spec criterion 11: no tool section).
- Size rules (CLAUDE.md section 5), review of 2026-12-16: `apply_until` and `plan_of` were split again (`announce_event`,
  `laser_lines`) and stay under about 60 lines. `machsim-app/src/model.rs` was 531 lines before this branch and is 543 now; it is
  the one place that folds every stream message into the `Sim`, so its size is the message list's. Not split here; part C's
  new messages are the moment to move the laser folding into its own module (a note for the lead).


# Plan: laser cutter support, parts C and D (issue #71, branch `issue-71cd-laser-dose`)

Criteria 18-28 (part C, the dose map) and 29-33 (part D, framing and safety hints). Frage zne9: default A (dose map). Stream
format 12 (11 is parts A and B). Parts A and B stay as merged (PR #82).

## Affected crates

- `machsim-core`: `MaterialLaser` and the material file's `[laser]` (`config/material.rs`), `laser.rs`; the new module `dose/`
  (`sheet.rs` the sheet and its cell, `strip.rs` the deposition geometry, `map.rs` the grid, `colour.rs` the drawn colour,
  `run.rs` events to dose, meter and warnings, `meter.rs` the power meter); `playback/dose.rs` (messages, seek); `dump` (key
  `laser`, the warnings with position and S); `stream` (`Hello.sheet`, `DoseDelta`, `Meter`, four warning codes, format 12).
- `machsim-server`, `machsim-ctl`: the sheet from job and material; a laser run with a material without `[laser]` is an error;
  the dump gets the sheet.
- `machsim-app`: the dose texture of the sheet (tiles), the hole and cut outline, beam-off travel as a dashed line, the two
  boxes (Frame toggle), the Power table section (under the warnings), the new head and beam.
- `config/`: `[laser]` and `cell = 0.1` in the four presets (three new materials), job `laser-curve`.
- `tests/fixtures/`: `laser-raster.nc`, `laser-power-grid.nc`, `laser-frame.nc`, recorded event files, golden files.

## Tasks (test first; each names its criteria)

1. [x] core: material `[laser]` keys, errors, presets, golden files (18, 24).
2. [x] core: `DoseMap` and strip deposition, cell in use, the colour function (19, 20, 23, 24, 28).
3. [x] core: `LaserRun` counted time, power meter, `marked`, `travel`, cut area (19-22, 25, 26, 29).
4. [x] core: warnings `beam_on_still`, `beam_outside_sheet`, `cut_without_air`, `cell_coarser_than_kerf` (28, 31-33).
5. [x] core: stream format 12 (`Hello.sheet`, `DoseDelta`, `Meter`, warning codes) and the playback (seek equals play) (25, 27, 33).
6. [x] core: the dump key `laser` and the warnings with position (20, 26, 31-33).
7. [x] server and ctl: sheet from job and material, errors, the dump's sheet, `laser-curve` job (18, 26, 28).
8. [x] app: sheet texture, hole and outline, readout and Laser section table, travel lines and boxes, head and beam (23, 27, 30).
9. [x] fixtures from the real simulator (ignored tests for 20, 26, 29, 31, 32), README, `docs/config-formats.md`.
10. [x] gate, ignored suite, screenshots.

Criteria 19 to 22, 24 to 26 and 28 to 33 are tested in `machsim-core/tests/all/{dose_qrdr,playback_dose_qrdr,dump_dose_qrdr}.rs` on
recordings of the real simulator (`tests/fixtures/README.md`); 18 also in `machsim-server` and `machsim-ctl`; 23, 27 and 30 also in
`machsim-app/tests/all/dose_qrdr.rs`; the real-firmware runs are `#[ignore]`d in `machsim-ctl/tests/dose_qrdr_real.rs`.

## Notes for the review, parts C and D (Proposals)

- **Counted time as built.** The meter and the dose count the time between two consecutive step-clock events (`S` or `Q`) of one
  stretch, at the power in effect at the start of the interval. A `Q` is a step-clock event, so the time from a line's `Q` to its first
  step (2 to 3 ms in the recordings) and from its last step to the `Q 0.000` after it count (criterion 26 needs that: each `time_ns`
  equals the time from the `Q` that starts the line to the `Q 0.000` that ends it). An `M` event or an idle marker ends the stretch.
  The energy of an interval goes in one strip along the steps of that interval (about 0.004 mm at 250 steps/mm), so the dose map at
  `t` is exactly what the events up to `t` deposited and no chain of pending vertices lags behind the clock (this replaces the
  "vertices at most `cell / 2` apart" of the ADR; it is cheaper to reason about and measured below).
- **M3 over-burns the start of a line.** From rest at `$120=10` the first 0.5 mm of a `G1 X55 F300` at `M3 S1000` gets above the
  cut-through dose (21 J/mm² in 3 mm plywood), so the single pass of criterion 19 cuts the first half millimetre through and
  `cut_without_air` is raised once without `M8`. Criterion 19's "nothing is cut through" is tested on the cells X 10 to 50 of the row and
  its neighbours (as the criterion's own numbers are), not on the ends. `laser-still.nc` and `laser-dwell.nc` raise it too.
- `depth_per_dose` without `ablate` is an error naming `ablate` (the spec only says `depth_per_dose` is required with `ablate`).
- **Cell and cost.** All four presets have `cell = 0.1` (the spec's table; `plywood-3mm` was 0.5 for the heightmap): 3 000 x 2 000
  cells, 12 MB in the server, one `u32` per cell. A laser run no longer sends a heightmap: its `Stock` carries only the sheet's box at a
  2 mm cell (15 000 cells) and the picture of the plywood demo takes about 7 s on software rendering (was 290 s at 0.15 mm). The sheet is
  textured: a texel shows the darkest of at least 0.3 mm of cells (3 x 3 at 0.1 mm), tiles of 512 texels, sixteen-tap anisotropic
  sampling instead of mip levels; a change rewrites only the tiles its cells touch (one 1 MB image each). Cost per message:
  a `DoseDelta` is the bounding rectangle of the cells that changed in one 10 ms step, at most 262 144 cells in one message (more go in
  bands of rows); a seek or a late client gets the rectangle that ever got dose, once. Measured (thread CPU time, `--nocapture` of
  `c28_the_dose_processing_of_the_raster_takes_at_most_2_s_of_cpu_time`, 2026-12-17, this machine): the 1 021 672 events of the
  criterion 22 raster go through `LaserRun` in 60 ms (the limit is 2 s); the raster's dose is 0.973 to 1.027 J/mm² over X 25 to 35,
  Y 22 to 28. The 92 s engrave-and-cut recording sends 7 877 `DoseDelta` messages of a few cells each (the picture of it, server
  start included, takes about 10 s on software rendering).
- The shipped `laser-square.nc` ends its last `M3 S1000` line with `M5`: `M3` keeps its power until the `M5`, so rule (b) gives one
  `beam_on_still` at its end (the spec's own rule; part B's server test now allows exactly that warning). Ending the program with a
  `G0` before `M5` would avoid it but needs a new recording.
- The view draws a mark wider than the kerf when you look closely (the texel); the dump and the table are the cells'. A bottom
  face is not drawn, so a slit shows the bed.
- `beam_on_still` rule (b) ("the beam is still on when the first `M` or `I` event after a step arrives") looks at the state before
  the event; the warning's `time_ns` is that of the last step (host-clocked events never give a time), its position is the head's.
- Warnings in the stream are sent once per playback and not again after a seek; `Hello.warnings` carries `cell_coarser_than_kerf`.
- The `Meter` message is sent every 250 ms of simulated time while playing (and at once after a seek, at the end and for a late
  client), so a paused client can be up to 250 ms behind the dose map; the map itself is exact at every `t`.
- Head and beam: the head keeps the 40 x 40 x 60 mm housing of the UX notes and gains a lens barrel, cooling fins, a label with an
  accent stripe and a status light that lights with the beam; the beam is a core and a sheath, the spot a glow with a halo (drawn,
  not physical, so that it reads at the default view). Tokens `CUT`, `TRAVEL` and `MARKED` are in `docs/design-system.md`.
- `machsim-app/src/model.rs` grew by about ten lines (543 to about 556; the laser folding stays in `laser_view.rs`, the sheet in
  `sheet_draw.rs`). The `--screenshot-job frame` step switches the Frame toggle on for the pictures.
