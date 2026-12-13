# Plan: g2core as a controller

Branch `issue-30-g2core`. Frage bmbm default A (batch only, no interactive front end).

## Affected
`scripts/build_g2core.sh`, `firmware-configs/g2core/setup.gcode`, `machsim-firmware-io` (`g2core/` module: adapter
`g2core_to_events`, run directory, launcher `run_g2core`; shared child-process helpers moved out of `fluidnc/` and
`linuxcnc/` where the three launchers do the same), `machsim-ctl` and `machsim-server` (`--controller g2core`, batch
branch), `tests/stand-in/g2core_stand_in.py`, `tests/fixtures/`, `docs/guides/g2core.md`, ADR aafb row, README.
No new crate, no new dependency, no `machsim-core` change, no firmware patch.

## Tasks
- [x] A1 `scripts/build_g2core.sh`: pinned commit, system multilib or pinned lib32 packages, idempotent (1, 2).
- [x] A2 `firmware-configs/g2core/setup.gcode` (3, 8).
- [x] B1 Adapter `g2core_to_events`: steps, spindle from `out`, coolant/tool from `cmd` + program text, rejections,
      dwell markers; unit tests first, property test on ticks (4, 8, 9, 10, 11, 12, 14).
- [x] B2 Findings with evidence: one-step offset, close pulses, `M6`/coolant/line records (5, 6, 9, 10, 11).
- [x] C1 Launcher `run_g2core`: run directory, numbered program, child in own process group, cancel, atomic event file (3, 13, 15, 16).
- [x] C2 Stand-in process and gate tests of launcher and adapter; recorded-file test (18).
- [x] D1 `--controller g2core` in `machsim-ctl run` and `machsim-server --live`; flag rules; rejected lines on stderr (12, 15, 16, 17).
- [x] E1 Fixtures: g2core run (steps, recording, events), README rows, comparison with grblHAL and FluidNC (3, 7, 18).
- [x] E2 `#[ignore]` tests against the real g2core (1 to 3, 5, 6, 8, 13).
- [x] F1 `docs/guides/g2core.md`, README, ADR aafb row with measured numbers (19, 20).
- [x] G1 Gate, ignored suite under `xvfb-run`, one screenshot of a live run (15, 17).

## Validation
Gate (no g2core needed) plus the `#[ignore]` tests once under `xvfb-run` after `scripts/build_g2core.sh`.

## Notes
- Tool and coolant: g2core's host build has no coolant output pin and writes no tool event (criteria 8, 10), so the adapter makes the
  `T` and `C` lines from the `cmd` records (their `N` word) and the program text; the launcher only numbers the lines. The adapter
  holds a command behind a dwell and behind the spindle ramp before it, because a `cmd` record is written when the command is
  prepared, a little before it runs (measured: the `M5` after a 2 s dwell is prepared 2 s early).
- The spindle setup maps the duty to `S` / 24 000 (`p1csl`..`p1cph`, `p1pof` 0), so the rpm is exact and g2core's ramp starts at 0 (the
  spike's default mapping started at 0.13). `spep` and `spdp` are not set: setting them inverts the pins at start-up.
- `fluidnc-3axis.nc` is the program of the g2core fixtures (g2core takes every line); criterion 3 and 15 name `g2core-3axis.nc`, but
  the scope allows the shared file, so none was derived.
- Findings (criteria 5, 6): both are g2core's own behaviour, evidence in the ignored tests and `tests/fixtures/README.md`.
- Extra: `--raw <dir>` of `machsim-ctl run` keeps g2core's steps and recording (fixtures are recorded from them); the program lookup
  of grblHAL, FluidNC and g2core is one function (`locate_program`) now.
- Idle: no `I` marker pairs between moves (g2core's clock does not stop); only the opening group and a dwell before the first step.
- Not done: the interactive front end (Frage bmbm default A), `L` lines (the recording has no line per block).
