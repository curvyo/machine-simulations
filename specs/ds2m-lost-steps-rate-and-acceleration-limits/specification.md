# Lost steps: a machine with rate and acceleration limits, a nearness warning, a mirrored axis

Status: Part A In progress
Priority: Must (customer priority list of 2026-12-14: #59)
Origin: Customer (issue #59, filed by the Curvyo lead session for its epic `3q0n-machine-setup-and-jog`, slices 1b and 4b,
SIM-M1 to SIM-M4); the rule, the keys and the dump format below are **(Proposal)**, vetoable at the demo

Issue: https://github.com/curvyo/machine-simulations/issues/59. Depends on, all Done:
[kthx](../kthx-test-harness-scenario-dump-faults/specification.md) (scenario, dump),
[ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (machine file),
[anjs](../anjs-limit-home-door-estop-inputs/specification.md) (switches, homing). ADR
[aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): real firmware or nothing.

## Goal

Curvyo's setup assistant steps a machine's speed and acceleration up level by level and the maker answers "did the head come
back to the mark?". Its CI needs a simulated machine that can be driven too fast, with a visible result and a warning one
level before (only with a well-chosen limit: above the last good level, at most that level / 0.9).
The firmware stays the real grblHAL and never knows about the loss: **lost steps are a property of our machine model, applied
after the firmware's steps** (`machsim-core`), measured from the step stream, deterministic.

## Users

- A Curvyo developer whose nightly test steps a model machine up (levels 500/20, 625/25, 781/31, 976/38, 1220/47 in mm/min and
  mm/s²) and must see silence, then `near_limit`, then `lost_steps`, and a head that does not return to the mark.
- A developer who reads in the dump what "too fast" does on a machine. The app announces no loss (Out).

## Parts (each is a demo and merges alone; build in this order)

- **Part A: limits, lost steps, nearness.** Machine-file keys, the rule, dump keys `commanded` and `lost_steps`, the warnings
  `lost_steps` and `near_limit`. Demo: Curvyo's own test pattern (30 `$J=` legs) on `model.toml`: the dump shows nothing at
  level 3, `near_limit` at 4, `lost_steps` at 5 and a head 1.536 mm off the mark (criterion 6a). Issue points 1, 2, 3, 5.
  Curvyo's step-up test needs this and a limit that suits its pattern (see "What the rule cannot see").
- **Part B: a mirrored axis.** `mirror = true`. Demo: `$J=G91 X5` moves the head to X 95 instead of 105 while the firmware's
  own position says 5. Issue point 4.
- **Part C: the tap knows the loss (only with Frage vdq7 B or Frage ajp3 B; vdq7 B as its own follow-up issue).** Homing that
  repairs the error, probing and switches at the true position, the `$3` in force. Needs an ADR and a firmware-patch change
  first; its criteria are written when the customer chooses it.

## Scope

In (parts A and B):
- **Machine file**, per axis (`[axis.x]`), all optional; no key, no model for that axis; a machine without any of them behaves
  byte for byte as today (dump, stream, event handling). `format_version` stays 1.

  | Key | Type | Range | Meaning |
  |---|---|---|---|
  | `max_rate` | number | above 0, at most 1 000 000 mm/min | The axis stalls above this rate; compare `$110`. |
  | `max_accel` | number | 1 to 1 000 000 mm/s² | The axis stalls above this acceleration; compare `$120`. |
  | `lost_plus` | integer | 0 to 100 000 steps; default 128 | Steps lost by a stall while the axis moves towards plus. |
  | `lost_minus` | integer | 0 to 100 000 steps; default 64 | Steps lost by a stall while it moves towards minus. |
  | `mirror` | boolean | default false (part B) | The head moves the other way than the firmware's steps say (direction inverted, or a moving bed: see Out). |

  `lost_plus` or `lost_minus` on an axis with neither limit, `mirror` on an axis with `limit_*` or `stop_*` keys, and `mirror`
  on a machine with `[tool_setter]` or `[touch_plate]` are loading errors (`<file>:<line>:<column>: <message>`, as in ed3f):
  the tap decides those contacts from the firmware's steps (table below). The catalogue (95sn) never sets these keys: its
  vendor speeds are settings, not stall limits, and a catalogue machine behaves as today.
- **The rule** (Proposal), per axis, on the **firmware's steps** (commanded), from the same events for a dump (rebased) and
  for the live server (raw), in integer nanoseconds and 2^-20 steps (no floating point in a decision, so every platform
  agrees; the thresholds are rounded to integers once, when the machine is loaded); mm, mm/min and mm/s² only in output.
  - *Position in time* `P(t)`: the axis's step count, linear between two steps of the axis; constant before its first step and
    across a standstill. A *standstill* is a gap of more than 100 ms between two steps of the axis, or an idle marker
    (`I 1`) between them, however short the gap is in the file (so raw and rebased events agree). It clears the history.
  - *Rate* at a step of time `t`: `|P(t) - P(t - 20 ms)| / 20 ms`. Where `t - 20 ms` lies before the first step of **this
    stretch**, `P` there is the count at that first step, so the rate starts at 0 and a reversal does not charge the first step
    back with the speed of the way out. A steady speed is never read too high, at any steps/mm (measured, note 6).
  - *Acceleration* at that step: with `T = max(20 ms, sqrt(1 / (spm * A * 0.02)))` (`spm` steps/mm, `A` = `max_accel`),
    `|P(t) - 2 P(t - T) + P(t - 2T)| / T²` minus one step of resolution, `1 / (spm * T²)`, never below 0. It looks back
    across a reversal (turning round is acceleration) but not across a standstill. Per step or with a
    fixed short window it is unusable (measured 0.5 to 924 times the set value); this form stays within 1.03 of the set value
    for `A` of 50 mm/s² and more at 80 to 800 steps/mm, and within 1.17 at 40 steps/mm and `A` 10 (measured on grblHAL
    with 17 settings, [adrs.md](adrs.md)).
  - *Evaluated only at steps*, never on a time grid. So an abrupt stop (reset in motion, homing contact, shut-off switch, hard
    limit) can never count as a stall: the pulses just end. What a real machine loses there is not modelled (see Out).
  - *Stretch*: the steps of one axis from the first step after a standstill (gap over 100 ms) or after a step in the other
    direction, to the next such event. Each axis has its own stretches; a diagonal leg is one stretch per axis.
  - *Lost steps*: at the first step of a stretch at which the rate is above `max_rate` or the acceleration above `max_accel`
    (strictly), the axis stalls **once per stretch**. If both are above, `cause` is `rate`. The head slips **against the
    motion** by `lost_plus` (motion towards plus) or `lost_minus` (towards minus) steps, at once: the axis's `lost` offset (steps)
    changes by `-lost_plus` or `+lost_minus`, and the machine's position jumps by that many steps at that step's time. A limit
    left out is never above.
  - *Near limit*: at the first step of a stretch at which the rate is at or above 90 % of `max_rate`, or the acceleration at
    or above 90 % of `max_accel`, one `near_limit` per stretch and cause, even when a stall follows in the same stretch.
  - Why unequal plus and minus defaults: a round trip stalls once each way, and equal amounts cancel (measured: one round of
    Curvyo's test pattern on the real grblHAL ends at net 0 steps). The unequal defaults leave net `lost_minus - lost_plus`
    = -64 steps per round trip. A test that wants net 0 sets both equal.
  - The size is scripted and only the onset is modelled (issue text: "by a scripted amount"). A real stepper slips by whole
    electrical cycles (four full steps, 64 pulses at 1/16 microstepping); the defaults are two cycles and one. The author of a
    machine file picks a number.
- **What the loss changes and what it does not** (parts A and B). "Actual" = commanded plus `lost`, mirrored in part B.

  | Follows | Position used |
  |---|---|
  | `position` in the dump and the stream's `Position`, the 3D view, out-of-travel warnings, stock removal, tool in table | actual |
  | `steps` in the dump, the firmware's `MPos`, the tap's probe, setter, limit, home and shut-off switches and fault `position` boxes, the position of a fired fault in the dump, the position of a power cut (text line and stream), the core's homing and probe transitions, the laser's dose and sheet box | commanded (as today; these keep their own counters) |

  After a loss the two differ; that is a known limit until part C (Frage vdq7). Offsets stay when a sender's own 0x18 resets the
  firmware and until the axis is reported homed (`H` event, result 1, for that axis: the offset of that axis becomes 0 and the
  position jumps back; the stream sends a `Position` then although no step came) or the run is reset (`machsim-ctl reset`: a new run, all offsets 0).
- **State dump**, `format_version` 1 (new keys keep it; `position` keeps its meaning, "where the machine is", and is equal to
  today's value on a machine without a model). Only on a machine with a limit key or `mirror`, after `position`:
  `commanded` (`{ "x", "y", "z" }` mm: `start` plus steps, as `position` was before) and `lost_steps` (`{ "x", "y", "z" }`
  integers: actual minus commanded, in steps along the commanded direction; axes without a model are 0). In `warnings`, in run order:
  `{ "kind": "lost_steps", "axis", "time_ns", "steps", "mm", "cause", "value", "limit", "position": { x, y, z } }` (`steps`
  signed integer, the change of the offset; `mm` = `steps / steps_per_mm`, rounded to 0.001; `cause` `"rate"` or `"accel"`;
  `value` and `limit` in mm/min or mm/s², rounded to 0.001; `value` is the reading at the step where the threshold was first
  crossed, the move may go on to a higher one; `position` after the jump) and
  `{ "kind": "near_limit", "axis", "time_ns", "cause", "value", "limit" }`. `time_ns` is the run time of the step.
- **Refused**: a machine file with any of these keys and `--controller` other than `grblhal` exits non-zero with one line naming
  the key and the controller (FluidNC and LinuxCNC measure like grblHAL in first runs; g2core has no set acceleration, its
  planner is jerk limited; none is established, see Out). The server refuses it with the same line wherever it refuses a probe
  rule today.
- Docs: the keys in `docs/config-formats.md` ("Machine"), the rule, the dump keys and "What the rule cannot see" in a new section
  "Lost steps"; in `docs/guides/testing-a-sender.md` how to count a second test run in the same process: compare `position`
  before and after the level, or count only the `lost_steps` warnings later than the level's first `time_ns`; `$H` or
  `machsim-ctl reset` clears the offset. Fixtures in `tests/fixtures/`. The server and app do not stream the two new kinds
  (stream `format_version` stays 18; a client sees the actual position).

Out:
- The tap, the event file and the patch: unchanged in A and B (part C).
- A moving bed with its own kinematics: a bed that moves the other way is `mirror = true` for every check in sight (SPEC of
  3q0n: "direction inverted, or a moving bed"). CoreXY coupling: no criterion asks for it.
- True steps per mm different from `$100` (SIM-C1), a joint torque curve (rate and acceleration are two separate limits),
  random loss, sound, cutting load, resonance, catching up after a stall.
- Limits from the catalogue; limits for a laser's beam, dose or sheet box (they stay commanded).
- FluidNC, g2core and LinuxCNC (not established: arcs, hold, homing, reset, steps/mm other than 250; g2core with other
  jerk settings; LinuxCNC above F1500); the effect of the 0xFFFF timer limit at very slow feeds.
- The app showing commanded beside actual, or announcing a loss (new stream fields and version, a later spec).
- **What the rule cannot see** (measured, notes 6 and 13 of [adrs.md](adrs.md)):
  - Ramps shorter than 2T read too low (F600 A500, a 20 ms ramp: 0.89 of the set value at a 30 ms window). A stretch shorter than
    20 ms reads too low a rate. Steps more than 100 ms apart are a stretch each, so a speed below 600 / `steps_per_mm` mm/min
    (120 at 5 steps/mm, 2.4 at 250) is never judged.
  - **grblHAL itself exceeds `$120`** on corners, reversals, arcs and jogs joined without a stop, up to about 2 times (spikes of the
    firmware, not reading errors). A `max_accel` just above `$120` therefore loses steps in a normal job. For normal jobs leave
    `max_accel` out or set it well above twice `$120`. Measured peaks with `$120 = 10`: 1.3 times in `laser-power-grid`, 2.01 in
    `3axis-fast-a`.
  - **Curvyo's pattern** (30 `$J=` legs in one go) is such a case: 1.3 to 1.4 times the set acceleration at 31 to 47 mm/s². With
    `max_accel = 40` steps are lost at 781/31 already (41.4). Choose `max_accel` from the peaks measured on the pattern (43.2 at
    level 3, 51.4 at level 4, 55.2 or more at the first loss of level 5: 55 works), or use `max_rate` alone as `model.toml` does.
  - Position lost by an abrupt stop (reset in motion, hard limit, shut-off switch) is not modelled, although the firmware says
    "Position has likely been lost": `lost_steps` 0 after such an alarm is no proof that the mark still fits.

## Acceptance criteria

Tests on the real simulator are `#[ignore]` (nightly) and say so; the others run on event files built by hand or recorded
(`machsim-core` only). Timing claims measure CPU time. Machine `model.toml` (fixture of part A): `steps_per_mm = 250`, travel
0 to 200, `start = 100`, `max_rate = 1030` on X and Y, `max_accel` omitted; `model-accel.toml`: the same with `max_rate = 1000` and
`max_accel = 40` on X and Y. 1030 lies between level 4 (976) and 976 / 0.9 = 1084.

Part A
1. Given `model.toml` and a hand-made event file of 2000 X steps in plus, one every 200 µs from tick 0 (1200 mm/min), then
   `machsim-core` reports one `near_limit` at step 79 (`time_ns` 15 600 000, cause `rate`, value 936, limit 1030) and one
   `lost_steps` at step 87 (`time_ns` 17 200 000, `steps` -128, `mm` -0.512, cause `rate`, value 1032, limit 1030), and no
   other warning; `steps.x` 2000, `lost_steps.x` -128, `commanded.x` 108.000, `position.x` 107.488.
2. Given criterion 1's stream extended by a stop of 200 ms and 2000 steps in minus at the same spacing, then a second
   `lost_steps` with `steps` +64 and `mm` 0.256 follows at step 87 of the return leg (`time_ns` 17 200 000 after the
   return leg's first step), then `lost_steps.x` is -64, `commanded.x` 100.000 and `position.x` 99.744.
3. Given criterion 1's stream followed by 2000 steps in minus with no pause (first step at `time_ns` 400 000 000), then the
   minus stretch starts at that step with a rate of 0 behind it: `near_limit` at its step 79 (415 600 000, value 936) and
   `lost_steps` at its step 87 (417 200 000, +64, value 1032), cause `rate`. Given criterion 1's
   stream with a pause between step 1000 and the next step and 1000 more steps at the same spacing, then a pause of 99 ms gives
   one `lost_steps` in all, a pause of 101 ms two, the second at step 87 after the pause; an idle marker in a pause of 50 ms
   gives two as well.
4. Given `lost_plus = 64` and `lost_minus = 64`, then three round trips (criterion 2's legs) leave `lost_steps.x` 0 and six
   `lost_steps` warnings; with the defaults they leave -192 and `position.x` 99.232 at a commanded 100.000.
   4a. Given `steps_per_mm = 80`, `max_rate = 1000` and 2000 X steps at an even 765 306 ns (980 mm/min), then one `near_limit`
   and no `lost_steps`.
   4b. Given criterion 1's stream, a stop of 200 ms and 2000 more steps in plus every 300 µs (800 mm/min), then the second leg
   adds no warning and the offset stays: `lost_steps.x` -128, `commanded.x` 116.000, `position.x` 115.488.
5. Given a machine file with none of the new keys, then the dump `machsim-core` makes of the recorded
   `3axis-fast-a.events.txt.gz` equals, byte for byte, a golden file written with the code before this spec, without the keys
   `commanded` and `lost_steps`; and `tests/fixtures/dump-3axis.json` (kthx criterion 8) still matches (nightly, its tests are
   `#[ignore]`).
6. Given `model-accel.toml` and a program that sets `$110` and `$120` to each level's pair and runs `G1 X50 F<rate>`, `G4 P0.2`,
   `G1 X0`, `G4 P0.2` per level, on the built grblHAL (nightly; the firmware takes a `$` line only when idle, else `error:8`, so
   the dwell is needed): levels 1 to 3 (500/20, 625/25, 781/31) give no warning. Level 4 (976/38) gives two `near_limit` on X
   per leg, `accel` (value 36.023) then `rate` (900.496), and no `lost_steps`. Level 5 (1220/47) gives per leg
   `near_limit` `accel` (36.373, step 56 of the leg), `lost_steps` with cause `accel` (40.201, step 68; -128 out, +64 back) and
   `near_limit` `rate` (900.255). Ten warnings in all; the dump ends with `lost_steps.x` -64 and `position.x` 0.256 below the
   commanded mark. The levels' pairs are those of Curvyo's golden `setup_test_run/levels.txt`.
   6a. (nightly, the demo) Given `model.toml` and Curvyo's pattern as it is sent, 30 lines `$J=G90 G53 G21 … F<rate>` without a
   dwell (side 10 mm; three rounds of X, Y and diagonal out and back, each round ending with a square), one run per level because
   a `$` line is refused while jogging: 781/31 gives no warning; 976/38 gives 24 `near_limit` (`rate`) and no `lost_steps`;
   1220/47 gives 24 `near_limit` and 24 `lost_steps` (`rate`, 12 on X, 12 on Y), ends with `lost_steps` -384 on X and Y and with
   `position` of both 1.536 mm below `commanded`.
7. Given the recorded event file of criterion 6 (`tests/fixtures/lost-steps-levels.events.txt.gz`) and the three of 6a
   (`lost-steps-pattern-781`, `-976`, `-1220`), each with a README row and a `Run(...)` row in `FIXTURES` of
   `machsim-ctl/tests/fixtures_136.rs`, then `machsim-core` alone reproduces the same warnings and dump values; a fresh nightly
   run matches the fixture's warnings with every field exactly (rebased against rebased; a raw event file gives the same
   warnings, with a `value` that may differ by 0.001 because its ticks are rounded down to nanoseconds at other places).
   7a. Given the recorded `laser-power-grid.events.txt.gz` (`$120 = 10`) and `max_accel = 12` on X alone, then 8 `lost_steps` on X,
   cause `accel`; with `max_accel = 20` none. (The documented effect: a limit close above `$120` loses steps in a normal job.)
8. Given criterion 1's stream cut after step 86 (1020 mm/min), an `A 3` event 1 ms later and an idle marker after 5 s, then the
   warnings are the `near_limit` of criterion 1 only: nothing belongs to the stop (the rule is evaluated at steps only); the same
   with `A 1` (hard limit) and with a hand-made `O` event, as in `machsim-core/tests/all/shutoff_anjs.rs`.
9. Given hand-made events (a stall on X and Y, then `H` with result 1 for X), then `lost_steps.x` becomes 0, `position.x` equals
   `commanded.x`, Y keeps its offset and no warning is added at that point. Nightly: `$H` alone with the settings of
   `scenarios/limits-home.toml` on `limits-model.toml` (the `limits-router` with its switches and `max_rate = 400` on all three
   axes; `$25 = 1000`, capped at 500 by the default `$110`..`$112`) reports one `lost_steps` per axis (`rate`, value 400.241; +64
   on X and Y, -128 on Z) and ends with 0 on all; with `max_rate = 900` no warning. A reset (`machsim-ctl reset`) gives
   `lost_steps` 0 on all axes; a sender's 0x18 keeps them (nightly).
   9a. `Playback` in the core, hand-made events: a stall moves the sent `Position` by the lost steps; `H` with an offset and no
   step sends exactly one `Position`; a seek to the middle gives the state that playing to the middle gives; the stream's
   `FORMAT_VERSION` stays 18.
10. Given a diagonal leg `G1 X50 Y50 F1220` at `$110 = $111 = 1220` on a machine with X and Y as in `model-accel.toml`, then
    each axis has its own stretch and is judged by its own rate and acceleration (nightly). With `$120 = $121 = 35`: no warning
    (862.5 mm/min per axis, 0.707 of the feed), while `G1 X50 F1220` alone gives `lost_steps` with cause `rate` (value
    1000.447). With `$120 = $121 = 47`: both axes lose steps, cause `accel`, because grblHAL lets each axis of a diagonal
    accelerate at its full `$12x` (measured 46.6 to 47.1 on each).
11. (nightly) Given the same scenario, its job and moves on a model machine with and without the limit keys, then the rebased
    event files are byte-identical (raw files differ from run to run in their idle times), and so are `steps` and every tap-side result (probe and switch warnings, fault boxes).
12. Given a machine file with `lost_plus = 5` and no limit, `max_rate = 0`, `max_accel = "fast"`, `lost_minus = 100001` or
    `lost_plus = 1.5`, then loading fails with one line `<file>:<line>:<column>: <message>` naming the key and no process
    starts; given a model machine file with `--controller fluidnc`, one line naming the key and the controller from
    `machsim-ctl`, and the same line from the server for a run, an opened program and a machine changed while live.
13. Determinism: given two runs of criterion 6's level 5, one under 7 busy loops on the host, then the two dump files
    are byte-identical except for the free TCP port, and replaying the same rebased event file twice in `machsim-core` gives the same warnings (nightly).
14. Given 1 000 000 two-axis steps (`machsim-core/tests/cpu_time/`), then applying them with both limits on both axes takes at
    most 500 ms thread CPU time (measured 67 ms, 17 ms without limits; the bound is over five times the measurement, as the
    other CPU-time tests have it), and a machine without the keys builds no estimator at all. (A bound of twice the time without limits
    does not hold: a step without them costs 17 ns, with them 45 to 67 ns.)

Part B
15. Given `mirror = true` on X, `start = 100`, `$3 = 0`, and `$J=G91 X5` (1250 steps), then `steps.x` is 1250, `commanded.x`
    105.000, `position.x` 95.000 and the firmware's `MPos` X is 5.000.
16. Given the same with `$3 = 1` in the scenario, then the numbers are the same (the tap sits before `$3`; writing `$3` does
    not repair the direction until Frage ajp3 B); the doc says so in one sentence.
17. Given `mirror = true` with criterion 1's stream, then `lost_steps.x` is -128 (along the commanded direction), `commanded.x`
    108.000, `position.x` 92.512 (`100 - (2000 - 128) / 250`), and the `lost_steps` warning's `position.x` is 100.164.
18. Given `mirror = true` on an axis with `limit_max`, or with a `[tool_setter]` in the machine, then loading fails as in
    criterion 12. A mirrored axis that moves out of the travel gives `out_of_travel` at the mirrored position.

## Fragen

**Frage vdq7 (HOMING)**: After a loss the firmware's steps no longer equal the machine's; homing, probe, setter, switches and
fault boxes are decided in the tap from the firmware's steps, so a core-only loss cannot be repaired by homing. A: core only;
at the homed event the offset of that axis is set to 0 (the head jumps; homing travel, switch time, hard-limit hits and probe
contact are wrong by the offset; "did the head come back" works before and after homing) (recommended). B: part C: the tap
applies the loss (switch, probe, setter, stop and fault boxes at the true position, homing repairs by itself; a lost-step mark
in the event file; a patch and rebuild; cost to simulator speed not measured). C: never repair (physically wrong). Default: A.
What A leaves open: Curvyo's S14-C8 ("Position lost?" after a drift between two probings, `[sim #59]`; its spec 3q0n is Done,
PR #685) stays without its live half, because a probe closes at the commanded position. B is a follow-up issue, not part of #59.

**Frage ajp3 (DIR3)**: The tap takes the direction before `$3`, so writing `$3` changes nothing in the event file or the model.
Curvyo's direction check (+X then +Y, 5 mm each) ends in a proposal of `$3`. A: the mirror lives in the machine file only,
`$3` is not read; the proposal can be tested, its repair cannot (recommended). B: part C adds the `$3` in force to the event
file and the core combines it with `mirror`, so the repair is testable too (patch and rebuild). Default: A.

Decided as **(Proposal)**, vetoable at the demo: the window lengths and the acceleration estimator; the stall once per stretch
with an instant jump; the unequal defaults 128 and 64; 10 % nearness measured from either limit; limits per machine file, not
per scenario; `position` keeps its name and means the actual position; a stop never stalls; the offset ends at the `H` event.

## Links

Issue #59; Curvyo spec `3q0n-machine-setup-and-jog` (S4b-C12, SIM-M1 to SIM-M4); ADRs
[aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md),
[kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md),
[whf1](../../docs/adr/whf1-machine-config-and-stock-model.md).
