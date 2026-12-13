# Plan: g2core as a controller

Branch `issue-30-g2core`. Frage bmbm default A (batch only, no interactive front end).

## Affected
`scripts/build_g2core.sh`, `firmware-configs/g2core/setup.gcode`, `machsim-firmware-io` (`g2core/` module: adapter
`g2core_to_events`, run directory, launcher `run_g2core`; shared child-process helpers moved out of `fluidnc/` and
`linuxcnc/` where the three launchers do the same), `machsim-ctl` and `machsim-server` (`--controller g2core`, batch
branch), `tests/stand-in/g2core_stand_in.py`, `tests/fixtures/`, `docs/guides/g2core.md`, ADR aafb row, README.
No new crate, no new dependency, no `machsim-core` change, no firmware patch.

## Tasks
- [ ] A1 `scripts/build_g2core.sh`: pinned commit, system multilib or pinned lib32 packages, idempotent (1, 2).
- [ ] A2 `firmware-configs/g2core/setup.gcode` (3, 8).
- [ ] B1 Adapter `g2core_to_events`: steps, spindle from `out`, coolant/tool from `cmd` + program text, rejections,
      dwell markers; unit tests first, property test on ticks (4, 8, 9, 10, 11, 12, 14).
- [ ] B2 Findings with evidence: one-step offset, close pulses, `M6`/coolant/line records (5, 6, 9, 10, 11).
- [ ] C1 Launcher `run_g2core`: run directory, numbered program, child in own process group, cancel, atomic event file (3, 13, 15, 16).
- [ ] C2 Stand-in process and gate tests of launcher and adapter; recorded-file test (18).
- [ ] D1 `--controller g2core` in `machsim-ctl run` and `machsim-server --live`; flag rules; rejected lines on stderr (12, 15, 16, 17).
- [ ] E1 Fixtures: g2core run (steps, recording, events), README rows, comparison with grblHAL and FluidNC (3, 7, 18).
- [ ] E2 `#[ignore]` tests against the real g2core (1 to 3, 5, 6, 8, 13).
- [ ] F1 `docs/guides/g2core.md`, README, ADR aafb row with measured numbers (19, 20).
- [ ] G1 Gate, ignored suite under `xvfb-run`, one screenshot of a live run (15, 17).

## Validation
Gate (no g2core needed) plus the `#[ignore]` tests once under `xvfb-run` after `scripts/build_g2core.sh`.

## Notes
