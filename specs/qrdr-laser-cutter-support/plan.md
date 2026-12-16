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
4. [ ] core: readout values, dump `spindle.rpm`, stream `Spindle.s` and `Power` (5, 15).
5. [ ] core: `LaserSpec`, power curve, setup lines (7, 9, 13, 15).
6. [ ] core: machine file `kind`, `[laser]`, the error cases, fixtures (7, 8).
7. [ ] core: `Machine` laser and phantom Z, warnings `z_without_axis`, `tool_change_on_laser`, no tool/probe lines (10, 11, 16).
8. [ ] core: catalog mapping, `runnable`, facts rows, `resolve`, listing (17).
9. [ ] ctl and server: laser setup lines at `run` and at a live Start (9, 17).
10. [ ] app: scene shape data (laser head, beam, air ring), readout lines, Job tab, start screen rows (12-16).
11. [ ] config files, README, docs/config-formats.md, spec cross-notes (7, 9).
12. [ ] real-firmware tests (ignored) for 1, 2, 3, 6, 9; gate; screenshots.

## Notes for the review (Proposals)

- `SpindleS` replaces `Rpm`: S in thousandths; `FirmwareEvent::Spindle.s`, stream `Spindle.s` (thousandths) and the new
  `Power { at_ns, s, watts }`.
- A laser without `[axis.z]` gets a phantom Z (steps 250/mm, travel 0..0) so the firmware's third axis has a place; its
  steps draw nothing and give one `z_without_axis` warning.
