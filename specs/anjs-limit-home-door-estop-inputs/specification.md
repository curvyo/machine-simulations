# Limit, home, door and e-stop inputs from the machine model

Status: Ready; no open Fragen
Priority: Must
Origin: Customer (issue #54, filed by the Curvyo lead session, 2026-12-13); the machine-file keys, the physical start
position and the input kinds of the fault script are Proposals

Issue: https://github.com/curvyo/machine-simulations/issues/54. Blocks #55 (grblHAL automatic tool change). Decisions:
[adrs.md](adrs.md), ADR [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md).
Depends on: [kthx](../kthx-test-harness-scenario-dump-faults/specification.md) Part B (line triggers) for Part B here, and
kthx Part D (inputs file, fault points, command pipe) for both parts; [n030](../n030-tool-length-sensor/specification.md)
(probe rules, Done); [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (machine file, Done).

## Goal

The simulated grblHAL gets the inputs a real machine has: a limit switch at each end of each axis, a door, an e-stop, reset,
feed hold and cycle start. The switches are pressed by the simulated machine itself when it gets there, so `$H` homes with the
firmware's own homing cycle, running into a switch is the firmware's own `ALARM:1`, and `?` reports `Pn:` as the firmware does.
Door, e-stop and the buttons are pressed by the scenario's fault script at a line, a simulated time or a position. Every
input changes at the same step in every run.

## Users

- A Curvyo developer whose connector must show `Alarm`, `Door` and `Home` states and refuse jogs (Curvyo spec `3q0n` slices 4
  to 9, SIM-A1), and whose automatic tool change needs a homed machine (`$341=1..3`, issue #55).
- A maker who wants to see what `$H`, a hard limit or the door does to a program before trying it on the machine.

## Parts (each is a demo; build in this order)

- **Part A: switches, homing, hard limits.** Machine-file keys, the physical start position, limit thresholds in the tap, the
  homing barrier, `N`, `Q`, `H` events, `config/machines/limits-router.toml`. Demo: the machine stands in the middle, `$H`
  homes Z then X and Y to `MPos:0.000,0.000,0.000`; `G0 X-5` stops on the switch with `ALARM:1`; `$X`, move off.
- **Part B: scripted control inputs.** The fault kind `input` (door, e-stop, reset, feed hold, cycle start), the e-stop
  mapping, the barrier for door, hold and cycle start, `Pn:` letters. Demo: the door opens at X 50 during a cut, the machine
  holds, the door closes 2 s later, `~` resumes; an e-stop at X 30 stops at once with the firmware's e-stop alarm.

## Scope

In:
- **Machine file** (`machines/<name>.toml`, ed3f rules), new keys per axis table, all optional:

  | Key | Type | Range | Meaning |
  |---|---|---|---|
  | `start` | number | `travel_min` to `travel_max`, default 0 | Where the axis stands at power-on (machine mm). |
  | `limit_min` | number | `travel_min` to `travel_max` | The switch at the low end is pressed at this position and below. |
  | `limit_max` | number | `travel_min` to `travel_max`, above `limit_min` | The switch at the high end is pressed at this position and above. |
  | `limit_contact` | string | `"no"` (default), `"nc"` | Normally open: the input is active while a switch is pressed; normally closed: while none is. |

  Both ends of an axis drive the axis's one limit input (grblHAL's `Pn:X` etc.), as on most GRBL boards. A machine without
  these keys behaves exactly as today.
- **Physical position**: the core's position is `start` plus the tapped steps (ADR f8dh 2); the firmware's `MPos` is what the
  firmware believes and is shown beside it (dump `firmware.status.mpos`). Probe thresholds and position triggers subtract
  `start`.
- **Inputs file** `machsim-inputs 2` (ADR f8dh 3): `limit` lines from the machine file, `input` actions on `at` lines from the
  fault script, written by `machsim-core` for `machsim-ctl run` and `machsim-server --live` alike.
- **Fault kind `input`** (extends kthx's table; effect `firmware`): keys `pin` (`"door"`, `"estop"`, `"reset"`, `"hold"`,
  `"start"`), `level` (`"on"`, `"off"`), optional `duration` (seconds, above 0, at most 600: the pin goes back after that much
  run time). Triggers as kthx: `time` and `position` act in the tap at the fault point without a freeze; `line` makes the broker
  hold line N until the firmware is idle (the tap's `I 1`), set the pin through the command pipe, wait for the tap's `N` event,
  then forward line N.
- **Tap patch** (what it must touch, from the grblHAL Simulator source `63fd410`, core `ed377fe`; details in ADR f8dh):
  - `src/driver.c` `stepperPulseStart`: the step counters (today `probe_steps`, updated only when probe rules exist) count
    every step; after each step the limit thresholds are compared and a changed level goes to `mcu_gpio_in(&gpio[LIMITS_PORT0],
    ...)`, which raises `Limits0_IRQHandler` in the same tick's GPIO pass (rising edges only, `driver_setup`), so a hard limit's
    `mc_reset()` stops the steppers before another step. `limitsGetState` and `limitsGetHomeState` stay as they are.
  - `src/mcu.c` `stepper_may_fire`: the barrier: after an input change the stepper interrupt waits for two increments of
    `sim.grbl_pulse` (bumped in `sim_process_realtime`, which `homing_cycle` reaches through `task_execute(false)`), so the grbl
    thread has read the new level and set `sys.homing_axis_lock` (or the door/hold flags) before the next step.
  - `src/driver.c` `systemGetState`, `driver_setup`, `src/driver.h` `CONTROL_MASK`: the e-stop pin becomes
    `control_signals_t.e_stop`, joins the interrupt mask, and `hal.signals_cap.e_stop` is set.
  - `src/driver.c` `driver_init`: chain `grbl.on_state_change` (`Q`) and `grbl.on_homing_completed` (`H`) as the tap already
    chains `on_tool_changed`.
  - `src/grbl_interface.c` `grbl_per_byte`: with `-P`, stdin is kthx's command pipe and gains `input <pin> <on|off>`; without
    it, the keys stay.
  - `src/simulator.c` `simulate_hardware` and `grbl_per_tick`: the commented-out limit placeholder and TODO are where upstream
    expected this; no per-tick work is added (levels change only with steps and fault points).
- **Events** `N`, `Q`, `H` (ADR f8dh 5), parsed by `machsim-core`, moved like `M` and `C` by rebasing.
- **Dump** (kthx schema, new keys, `format_version` stays 1): `inputs` (`{ "time_ns", "active" }` per `N` event), `states`
  (`{ "time_ns", "state" }` per `Q` event), `homed` (axes of the last successful `H`), `firmware.status.pins` as before.
- Examples: `config/machines/limits-router.toml` (X travel -2..300, `limit_min = -1`, `start = 150`; Y travel -2..200,
  `limit_min = -1`, `start = 100`; Z travel -100..2, `limit_max = 1`, `start = -50`; 250 steps/mm; all `"no"`);
  `config/jobs/limits-demo.toml` (machine `limits-router`, nothing else); `tests/fixtures/scenarios/limits-home.toml` (job
  `limits-demo`; settings `$22=9` (homing on, machine
  origin set to 0; verify the bits), `$23=3` (X and Y home toward negative; verify), `$24=100`, `$25=1000`, `$26=25`,
  `$27=1`, `$130=300`, `$131=200`, `$132=100`), `limits-hard.toml` (the same plus `$21=1`), `door.toml`, `estop.toml`.
- Docs: the machine keys in `docs/config-formats.md`, the `input` kind in its "Scenario" section, a "Homing and limits"
  section in `docs/guides/` with the settings that make the firmware agree with the machine file.

Out:
- LinuxCNC (issue #57: the HAL netlist of ADR f8dh), FluidNC, g2core: a machine with limit keys under another controller is
  refused with one line naming the controller (as n030 does for probes).
- Separate home inputs, two inputs per axis (squaring, `$` ganged axes), switch hysteresis, bounce, overtravel damage.
- Drawing switches, the door or the e-stop in the 3D app; pressing inputs from the app (a later spec).
- Parking (`$41`, `$42`..), `$61` door options beyond the firmware's defaults: they work as the firmware does, untested here.
- grblHAL's automatic tool change `$341=1..3` (#55), which this spec unblocks.

## Acceptance criteria

As in kthx: real-simulator tests are `#[ignore]` (nightly) and name the criterion; values come from this spec and the example
files; firmware texts marked "verify" are read from the firmware first and the criterion records what it says.

Part A: switches, homing, hard limits
1. Given machine files with `limit_min` outside the travel, `limit_max` at or below `limit_min`, `start` outside the travel,
   `limit_contact = "maybe"` or `limit_min = "a"`, then loading fails with one ed3f error line naming the key; given a machine
   without the keys, every existing machine test passes unchanged.
2. Given `limits-router`, then `machsim-core` writes `limit x min -37750 no`, `limit y min -25250 no` and `limit z max 12750 no`
   (with `start` 150, 100, -50 at 250 steps/mm) and the file equals `tests/fixtures/inputs/limits-router.txt` byte for byte.
3. Given `limits-router` at power-on, then `?` shows no `Pn:` field (or one without X, Y, Z) and the dump's `position` is
   150.000, 100.000, -50.000 while `firmware.status.mpos` is 0.000, 0.000, 0.000.
4. Given `limits-home.toml` and a sender that sends `$H`, then it is answered `ok`, `?` shows `Idle` and
   `MPos:0.000,0.000,0.000`, the dump's `position` is 0.000, 0.000, 0.000 (within one step), `homed` is X, Y and Z, and the
   event file has an `N` line for every press and release of the seek and locate phases (Z first, then X and Y; verify the
   firmware's default cycles `$44`..`$46`) and one `H` line with success.
5. Given the run of criterion 4, then in each seek and locate phase the last step of the homed axis before the pull-off is the
   step at which its switch was pressed (X at -1.000, Y at -1.000, Z at 1.000): 0 steps after the press.
6. Given two runs of criterion 4, one with 7 busy loops on the host, then the rebased event files are identical in every `S`,
   `N` and `H` line, and the two dumps are byte-identical.
7. Given the built-in machine (no switches) with `$22=9`, then `$H` ends in the firmware's homing alarm for a switch not found
   (`ALARM:9`; verify); with `$22=0`, `$H` is answered as today (`error:5`; verify).
8. Given `limits-hard.toml`, `$H`, then `G0 X-5`, then the firmware raises `ALARM:1`, the last `S` event moves X to -1.000
   (the press step), the dump's `alarms` has code 1 and `states` ends with an `Alarm` entry, `?` shows `Pn:` with `X`; then
   `$X` is answered `ok` (verify the message), `G91 G0 X2` moves X to 1.000 and `Pn:` no longer shows `X`. The same in two
   runs (step for step).
9. Given `limits-home.toml` (hard limits off), `$H`, then `G0 X-5`, then no alarm is raised and the machine passes the switch;
   the core reports `out_of_travel` for X below -2 in the dump's `warnings`, as for any move past the travel.
10. Given `limits-home.toml` plus `$20=1` after `$H`, then `G0 X400` is refused by the firmware's soft limit as today
    (`ALARM:2` or `error:15` for a jog; verify) and no switch changes.
11. Given `limits-router` with `limit_contact = "nc"` on X and `$5=0`, then `?` shows `X` in `Pn:` at power-on; with `$5=1`
    (verify the mask) it does not, and `$H` homes as in criterion 4.
12. Given n030's `probe-router` and `tests/fixtures/tool-length.nc` (no `start` keys), then the run's events and probe results
    are those of n030 criterion 12 unchanged; given `probe-router` with `start` X 10 added, then the probe rule's box moves by
    -2 500 steps and the plate is still found at machine X 20 (dump `position`), while the firmware's `PRB` says X 10.000
    (its own `MPos`, not homed).
13. Given an event file with `N`, `Q` and `H` lines, then `machsim-core` parses them, applying them changes no position, and
    rebasing moves them like `M` and `C`; files without them parse as before.
14. (Nightly) Given `machsim-server --live --machine limits-router` and a sender that sends `$H`, then the server's run writes
    the same inputs file as criterion 2 and the firmware answers `ok` with `MPos:0.000,0.000,0.000`.
15. Given `limits-router` with `--controller fluidnc` (or `linuxcnc`, `g2core`), then the run exits non-zero with one line
    naming the controller.

Part B: scripted control inputs (after `$H` with `limits-home.toml`, sender with an `ok` handshake)
16. Given `door.toml` (`input`, `pin = "door"`, `level = "on"`, `duration = 2.0`, `position = { x = [50, 300] }`) and
    `G1 X100 F600`, then the door input changes at
    the first step at or above X 50.000 (`N D`), the machine decelerates and stops (`?` shows `Door:2` then `Door:1`; verify the
    sub-states), after the door closes `Door:0`, after `~` the move completes at X 100.000; the dump's `states` lists the
    sequence and `inputs` the two changes.
17. Given two runs of criterion 16 (one under load), then every `S`, `N` and `Q` line of the rebased event files is the same,
    including the steps of the deceleration after the door opened.
18. Given `estop.toml` (`pin = "estop"`, `level = "on"`, `position = { x = [30, 300] }`) and `G1 X100 F600`, then the last
    step is the one that reached X 30.000, the firmware raises its e-stop alarm (`ALARM:10`; verify), `?` shows `E` in `Pn:`
    (verify the letter); while the input is on, `$X` and 0x18 do not unlock (verify); after an `input` `estop` `off` at a later
    time, 0x18 and `$X` bring it back to `Idle`.
19. Given `pin = "reset"`, `level = "on"`, `duration = 0.01`, `position = { x = [30, 300] }` during `G1 X100 F600`, then the
    firmware behaves as after 0x18 in motion: `ALARM:3`, last step at X 30.000, the same in two runs.
20. Given `pin = "hold"` with `duration = 0.01` at X 30 and `pin = "start"` with `duration = 0.01` at run time 3 s, then `?`
    shows `Hold:0` once stopped (verify), the move resumes after the start input and completes at X 100.000; the same in two
    runs.
21. Given `input` faults with `line` triggers (`door` `on` before line 3, `off` before line 5) and a five-line program of
    moves, then the door changes while the firmware is idle after line 2's move (the `N` event lies inside that idle group),
    line 3 is queued in `Door` state, and the steps of the run are the same in two runs.
22. Given each input active in turn, then `?` shows its letter in `Pn:` (`D`, `R`, `H`, `S`, `E`; verify grblHAL's letters and
    order) beside `X`, `Y`, `Z` for pressed switches and `P` for the probe as in n030.
23. Given an `input` fault with an unknown `pin`, a `level` other than `on`/`off`, or `duration = 0`, then loading fails as in
    kthx criterion 2.
24. Given the spike program on `limits-router` after `$H`, with and without a door input that never fires (position outside
    the program's path), then the simulator's CPU time differs by at most 5 percent.

## Fragen

None. The customer's decisions this spec touches (firmware reuse, the tap) are covered by Frage yw06 A; Frage j8t0 of kthx
(alarms only from the firmware) applies here too and its default A is what this spec builds on.

Decided as **(Proposal)**, vetoable at the demo: one limit input per axis for both ends; the physical start position and the
core never adopting the firmware's `MPos`; the input kinds and `duration`; line-triggered inputs change while the firmware is
idle; the barrier instead of the tap locking the homing axis (ADR f8dh D stays the fallback).

## Links

Issue #54; Curvyo spec `3q0n-machine-setup-and-jog` (SIM-A1, SIM-T1, SIM-T2); ADRs
[f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md), [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md),
[neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md), [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md).
