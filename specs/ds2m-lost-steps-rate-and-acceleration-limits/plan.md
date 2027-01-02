# Plan: lost steps, rate and acceleration limits (ds2m, issue #59)

Branch `issue-59-lost-steps`. Build order: part A (criteria 1 to 14), then part B (15 to 18) as its own PR, part C only if the
customer chooses Frage vdq7 B or Frage ajp3 B. Decisions are numbered as in [adrs.md](adrs.md). Test first for A1 to A5;
tests on the built grblHAL are `#[ignore]` and say so.

## Affected crates and files (part A)

- `machsim-core`: `slip.rs` (new: `StallLimits`, `AxisSlip`, `Slip`, `SlipCause`), `state.rs` (`commanded`, `lost`, `slips`),
  `machine.rs` (`with_stall_limits`, `stall_limits`), `config/limits.rs` (new), `config/machine.rs` (four raw keys and one call;
  473 lines, nothing else goes in), `dump/lost.rs` (new), `dump/mod.rs`, `points.rs`, `playback/run.rs`.
- `machsim-ctl/src/main.rs` and `machsim-server/src/live.rs`, `open.rs` (248, 272), `live_source.rs` (81, 115, 439): refusal for
  other controllers, at every caller of `check_rules`.
- Tests: `machsim-core/tests/all/slip_ds2m.rs`, `machsim-core/tests/cpu_time/main.rs`, `machsim-ctl/tests/acceptance_ds2m.rs`.
- Fixtures: `tests/fixtures/lost-steps-config/machines/` with `model.toml`, `model-accel.toml` and `limits-model.toml` (a config
  folder like `table-config`), `tests/fixtures/scenarios/lost-steps-levels.toml` with its program,
  `tests/fixtures/lost-steps-levels.events.txt.gz`, `lost-steps-pattern-{781,976,1220}.nc` with their `.events.txt.gz` (10 mm
  side, about 0.3 MB each), `lost-steps-none.dump.json` (golden of criterion 5), rows in `tests/fixtures/README.md` and in
  `machsim-ctl/tests/fixtures_136.rs`. No stand-in change, no patch change.

## Tasks, part A

- [x] A1 `slip.rs`, pure: `AxisSlip::new(steps_per_mm, limits)`, `step(at, negative)`, `idle()`, `homed()`, `lost()`. Per axis a
  `VecDeque<(Ns, i64)>` of the steps since the last standstill, pruned to 2T, one cursor for `t - T` and one for `t - 20 ms`; the
  rate is `|P(t) - P(t - 20 ms)| / 20 ms`, where `P` before the stretch's first step is the count **at** that step, so it starts
  at 0; integers only (decisions 6 to 8). Unit tests: criterion 1 on raw steps, `near_limit` before `lost_steps` in one step,
  `rate` wins when both are above, a value equal to the limit does not stall. (criteria 1 to 4, 4a, 4b, 8)
- [x] A2 `Machine::with_stall_limits` and `MachineState`: `apply` counts the step, then lets the axis's `AxisSlip` judge it, then checks
  the travel with the actual position; `Idle { idle: true }` and `Homed` with result 1 reach the estimators; `position()`
  actual, `commanded()`, `lost()`, `slips()`; no `AxisSlip` without a limit. A phantom axis has none. (criteria 1 to 4, 9)
- [x] A3 Consumers: `points.rs` and `power_cut_text` to `commanded()`; `playback/run.rs` remembers steps and loss for "nothing
  moved". Tests: a fired fault's position after a loss is the box's; `H` with an offset sends one `Position`; a seek to the
  middle equals playing to the middle. (criteria 9, 9a)
- [x] A4 `config/limits.rs`: the four keys, ranges, defaults 128 and 64, `lost_*` without a limit; errors with line and column.
  (criteria 5, 12)
- [x] A5 `dump/lost.rs`: `commanded`, `lost_steps`, the two warnings in run order (`near_limit`, `lost_steps`, then
  `out_of_travel` at the same step), rounding to 0.001 without `-0`. The golden of criterion 5 is written
  first, with the code before A2. (criteria 1 to 5, 8)
- [x] A6 CPU time: 1 000 000 steps of `zig_zag()` with both limits at most 500 ms, printed beside the time without.
  (criterion 14)
- [x] A7 `machsim-ctl` and server: one line with key and controller, before any process starts. A core function names the first
  such key; `machsim-ctl` and every caller of `check_rules` in the server (`live.rs`, `open.rs`, `live_source.rs`) use it.
  (criterion 12)
- [x] A8 Real grblHAL, nightly: scenario of the five levels with `G4 P0.2` after every leg; record the fixture with `--rebased`;
  the same for Curvyo's pattern, one run per level (criterion 6a); README rows and `FIXTURES` `Run(...)` rows in
  `machsim-ctl/tests/fixtures_136.rs` (`every_fixture_has_a_recording_command_or_a_reason`); the replay tests, also 7a, in the
  default profile; the diagonal at 35 and 47; `$H` alone on `limits-model` and `reset`; with and without keys; two runs, one
  under 7 busy loops, with a fixed TCP port or the `tcp` key left out. (criteria 6, 6a, 7, 7a, 9, 10, 11, 13)
- [x] A9 Docs: keys in `docs/config-formats.md` ("Machine"), section "Lost steps" with the rule, the dump keys, a five-level
  example and the limits of the rule ("What the rule cannot see", homing until part C); `docs/guides/testing-a-sender.md` a
  paragraph with the demo command and one on a second test run in the same process (compare `position`, or warnings after the
  level's start; what clears the offset). Spec status `Part A Done (PR #n)`.

A1 to A6 need no firmware and can be one commit each; A7 and A8 after A5.

## Tasks, part B (details when A is merged)

- [ ] B1 `mirror` in `config/limits.rs` with its refusals (criterion 18) and in `Machine`; the sign in `MachineState`'s actual
  position only, `commanded()` and the estimator stay as they are (criteria 15, 17).
- [ ] B2 Dump keys on a machine with `mirror` alone; nightly `$J=G91 X5` with `$3=0` and `$3=1` (criteria 15, 16); docs.

## Validation

Full gate of CLAUDE.md §6 into a file; the ignored tests of `acceptance_ds2m` once; the default suite once with `firmware/`
renamed away. Demo: `machsim-ctl run` of Curvyo's pattern at levels 3, 4 and 5 (criterion 6a): silence, 24 `near_limit`,
24 `lost_steps` and a head 1.536 mm off the mark.
