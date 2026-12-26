# Limit, home, door and e-stop inputs from the machine model

Status: Done (part A1: PR #92; part A2: PR #97; part B: PR #121; criterion 8's recovery after a hard limit follows the firmware's sequence, PR #104); Frage 8jfp answered (no home switches: `$22=0`); Frage 7d31 answered B with a limit alarm (2026-12-21, part A2)
Priority: Must (2026-12-17: next after #83)
Origin: Customer (issue #54, filed by the Curvyo lead session, 2026-12-13; the customer's homing report and his Volksfräse
VF1 case, issue comments of 2026-12-17); the machine-file keys, the physical start position, the input kinds of the fault
script, the assumed catalog switches, the switch zone and the app's display are Proposals

Issue: https://github.com/curvyo/machine-simulations/issues/54. Blocks #55 (grblHAL automatic tool change). Decisions:
[adrs.md](adrs.md), ADR [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md).
Depends on: [kthx](../kthx-test-harness-scenario-dump-faults/specification.md) Part B (line triggers) for Part B here, and
kthx Part D (inputs file, fault points, command pipe) for both parts; [n030](../n030-tool-length-sensor/specification.md)
(probe rules, Done); [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (machine file, Done).
*(2026-12-21, architect: part A no longer depends on kthx part D. A switch is a step threshold like the probe, so part A
needs only a threshold file handed to the tap and step counters that count every step; both exist since n030 (`-P`,
`machsim-probe 1`) and part A1 grows that file into the inputs file `machsim-inputs 1` itself (see "Amendment
2026-12-21"); kthx part D reuses it and adds its `gap` and `at` lines. Part A1 depends on
[mr92](../mr92-table-travel-and-database-update/specification.md) (catalog machines, table, travel box, Done),
[2vw2](../2vw2-sender-mode-and-server-file/specification.md) and [s9ke](../s9ke-one-start-and-machine-picker/specification.md)
(sender mode, the app starts the server, scenario files, Done) and kthx part A (dump, `A` event, Done). Part A2 depends on
A1 only. Part B still depends on kthx parts B and D.)*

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

## Amendment 2026-12-21 (architect)

Why: the customer ran `$H` in the simulator and Z travelled up without end (no switch reaches the firmware); he wants
homing as on a real machine, first with grblHAL, driven by his sender (the Curvyo connector) in sender mode and visible in
the app; his Volksfräse VF1 (`db:unclephil-volksfraese-vf1`) homes on the front switch of each axis while the rear ones
switch the machine off; until a machine has switches the app must say so. Since this spec was written, mr92 (table,
travel box, catalog `homing`), s9ke and 2vw2 (sender mode, the app starts the server, scenario files) and qrdr (lasers,
which took the tap's `Q` event for power) were merged; kthx parts B, C and D were not. Nothing above is rewritten; where
this section differs, it wins.

**Build order (Proposal):**

1. **Part A1 (next): switches, homing and hard limits with grblHAL, shown in the app, in every source.** Criteria 1 to 10
   and 12 to 15 (with their dated notes) and 25 to 35. Demo: open `db:unclephil-volksfraese-vf1` with "Nothing: a sender
   connects", connect the connector, jog away, `$H`: the app shows Z, then X and Y running to their switches, the switch
   markers lighting, the pull-off, "Homed X Y Z" and the machine at 0, 0, 0; on the built-in machine the same `$H` gives
   the "no switch" line on the view instead of an axis silently leaving the box.
2. **Part A2: shut-off switches, normally closed contacts, lasers.** Criteria 11 and 36 to 41. Demo: the VF1 machine file
   runs into its rear shut-off switch and the controller goes off with the reason in the app; a catalog laser homes X and Y.
3. kthx part B, then kthx part D (it grows the inputs file A1 builds by `gap` and `at` lines, the run clock, the freeze, the
   command pipe and the `F` event).
4. **Part B** here, unchanged, after kthx B and D.
5. Later, each its own issue: FluidNC switches (its tap's pin hooks, `fluidnc-tap-pins.patch`), LinuxCNC (#57, f8dh's HAL
   netlist); g2core is not planned. Until then criteria 15 and 33 apply.

**What part A takes from kthx part D: only the inputs file, built here.** Part A needs no fault point, run clock, freeze,
command pipe or `F` event: switches are thresholds the tap evaluates after every step, like the probe rules. The probe rule
file already goes everywhere part A needs it: `machsim-core` writes it, `machsim-ctl run` and `machsim-server` pass it with
`-P` in the program and the sender source, and the tap reads it again after a tool change (the server rewrites it for the
mounted tool). Part A1 therefore builds, and kthx part D reuses:

- the file `machsim-inputs 1`: the header line, the probe lines of `machsim-probe 1` unchanged, and `limit <axis> <min|max>
  <steps> <no|nc>` lines as the Scope says (criterion 2's fixture starts with this header). The tap reads both headers;
  `machsim-core` writes `machsim-inputs 1` whenever the machine has a switch and `machsim-probe 1` otherwise, so every n030
  fixture stays. The file is internal: each later part that adds a line kind bumps the header to the next number when it
  merges (A2 `stop`, kthx D `gap` and `at`, part B `input`), as the stream does. Every rewrite of the file for a mounted
  tool keeps its `limit` lines; a reload changes no switch level by itself, so it writes no `N` event;
- step counters in the tap that count every step, with or without probe or limit lines;
- the barrier in `stepper_may_fire` (f8dh 1), built like the existing wait for a planned line (issue 68): after a limit
  level changes, the stepper waits for two increments of `sim.grbl_pulse`.

kthx part D keeps everything else it specifies (fault points, `gap`, `at`, the freeze, the command pipe on stdin, `F`).

**Switch positions and the switch zone (Proposal; amends criterion 1).** A real machine's home switch sits just beyond the
travel the firmware may use: with grblHAL's `$22` bit 3 (origin at the pulled-off position) and `$23` set for X and Y, the
firmware's envelope after `$H` is X 0..`$130`, Y 0..`$131`, Z -`$132`..0 (`limits_set_work_envelope` of the pinned core),
and the switch closes `$27` beyond it. So a `limit_min` may lie up to 10 mm below `travel_min` and a `limit_max` up to
10 mm above `travel_max` (`SWITCH_ZONE_MM`). Between the travel's end and a switch beyond it the axis is not
`out_of_travel` (the warning and `OutOfTravel` start past the switch); the travel box stays the travel. `start` stays
inside the travel.

**Catalog machines (Proposal, tagged `assumed`).** A catalog mill with `homing = true` gets from the mapping a home switch at
X `limit_min = -1`, Y `limit_min = -1` and Z `limit_max = 1` (`HOME_SWITCHES`: X and Y home toward their low end, Z up,
at the travel origin of 95sn; 1 mm is grblHAL's default pull-off), contact `"no"`, and `start` 0 on every axis: the machine
stands 1 mm off its switches at power-on, like one that was homed before it was switched off, so the firmware's `MPos` and
the machine's position agree from the start and every existing run on such a machine cuts where it cut before. Its grblHAL
setup lines gain `$22=9`, `$23=3` and `$27=1.000` after the twelve derived lines and before the entry's own `[settings]`,
which win (`$22=9` is bits 0 and 3, `enabled` and `force_set_origin` of `homing_settings_flags_t` in the pinned core; `$21`
stays the firmware's default, off). After `$H` the firmware's `MPos` and the machine's position are both 0, 0, 0. A catalog
mill with `homing = false` or without `homing` gets no switch and no line: it behaves as today. *(2026-12-21, lead, the customer's answer to Frage 8jfp: it gets the
one line `$22=0` after its own `[settings]`, see "A machine without switches".)* A catalog laser gets
switches in part A2 (criterion 39) and none in A1. 95sn's mapping row "Limit switches: not simulated, `$22` stays off" is
replaced by this (a dated note in 95sn when A1 merges).

**The Volksfräse (part A2).** `db:unclephil-volksfraese-vf1` has the assumed home switches above from part A1 on (the
database has no key for shut-off switches; its `at` text names them). Part A2 ships `config/machines/volksfraese-vf1.toml`,
the customer's machine as a file: travel X 0..560, Y 0..910, Z -145..0, home switches X -1, Y -1, Z 1, shut-off switches
`stop_max` X 561, Y 911 and `stop_min` Z -146 (the rear and lower ends; positions assumed until measured), `start` X 280,
Y 455, Z 0, and the settings the database states for it.

**Shut-off switches (part A2; Frage 7d31, default A).** New optional axis keys `stop_min`, `stop_max` (mm, the range rules
of `limit_min`/`limit_max`, switch zone included): a switch wired into the machine's power, not to a firmware input. At
the step that reaches it the tap writes `<tick> O <axis> <min|max>` and the simulator exits with status 3: the controller
has lost power, no further step happens, the sender's connection closes. `machsim-ctl run` exits non-zero with "Power cut:
the shut-off switch <AXIS> <min|max> at <AXIS> <position>"; the server ends the run with the stream message `PowerCut` and
`LiveState` `ended`; Start powers the machine on again at its `start` (the operator moved it off the switch). Inputs file:
`stop <axis> <min|max> <steps>` lines (header: next number). Part B's `estop` is the firmware's own e-stop input, a
different thing: the controller stays on. *(2026-12-22, implementer, the customer's answer to Frage 7d31 (2026-12-21), B with a
limit alarm; replaces the exit status 3, the closing connection, `LiveState` `ended` and "Start powers the machine on" of this
paragraph: a shut-off switch takes the power from the motors only. The controller stays on and connected, the firmware raises
its hard limit alarm through its limit input (`$21=1`), the tap writes `O` at the step that presses the switch and no step
moves the machine after it; `PowerCut` stays the stream's message, its meaning "the motors lost power". The motors stay off
until the run is stopped and started again (Proposal). `machsim-ctl run` still ends non-zero with "Power cut: the shut-off
switch <AXIS> <min|max> at <AXIS> <position>".)*

**A machine without switches (need 3; Frage 8jfp, default A).** The firmware's homing cycle stays the real one: an axis
without a switch is driven on until the firmware gives up (search distance 1.5 x `$13x`, `HOMING_AXIS_SEARCH_SCALAR`;
`ALARM:9`, criterion 7). At the first step of a homing cycle on an axis that has no switch wired to the firmware, the core
raises the warning `homing_without_switch`, once per axis per cycle, and the app shows it on the view ([ux-notes.md](ux-notes.md)).
The harness refuses no line and changes no setting: it does not answer for the firmware (ADR aafb).

*(2026-12-21, lead, the customer's answer to Frage 8jfp: "A machine that cannot home is normally built so that you cannot home on it, e.g. with $H."
This replaces default A as the normal case.)* A machine without home switches has homing disabled in the firmware's own
settings: `$22=0` is among its grblHAL setup lines (`HOMING_OFF_LINE`): first for the built-in machine and for a machine
file without switch keys, after the entry's own `[settings]` for a catalog machine whose `homing` is false or unstated
(every catalog laser in A1). The real firmware then refuses `$H` itself (`error:5`, homing cycle is not enabled); nothing
is emulated and the harness refuses no line. The app shows the firmware's answer in the Received log and, while that `$H`
is the sender's latest line, the line "The firmware refused $H (error:5): this machine has no home switches, so homing is
off ($22=0)." under the chip; the readout has the row `Homing: no home switches` beside `Firmware` in program, recording
and sender mode (Proposal: the row, because a recording carries no answers). A machine with switches is unchanged. A
scenario's `settings` still come later and win: `$22=9` on a machine without switches is the paragraph above (endless seek,
`ALARM:9`, the warning `homing_without_switch`), now the deliberate exception and not what a machine does by itself.

**Homing in the app (Proposal; [ux-notes.md](ux-notes.md)).** The core derives from the events alone:
- switch states: a switch is pressed while the machine's position is at or beyond it (the same integer thresholds as the
  inputs file); `Switch { at_ns, axis, end, pressed }` on every change. The tap's `N` event is the firmware's view and goes
  to the dump and the tests; both agree for `"no"` contacts and differ only by the inversion for `"nc"`;
- the firmware's state from the tap's state event: `Firmware { at_ns, state }`, `state` one of `idle`, `run`, `hold`,
  `jog`, `home`, `alarm`, `door`, `check`, `tool`, `sleep`;
- the homing phase while the state is `home`: per axis, a step toward its switch while it is released is `seek` until that
  switch was pressed once in this cycle and `locate` after; a step away is `pull_off`; `Homing { at_ns, axis, phase }` on
  every change (an axis without a switch is `seek` throughout);
- `Homed { at_ns, axes, ok }` from the tap's `H` event, and `Alarm { at_ns, code, text }` from the tap's `A` event (kthx),
  `text` from one table in `machsim-core`, our own words for grblHAL's codes 1 to 22 (`alarms.h` of the pinned core).
The app draws each switch beside the travel box, lights it while pressed, names the state and the phase in the chip, shows
"Homed" and the alarm; the readout keeps showing the machine's position, which equals the firmware's `MPos` after a homing
whose settings match the model.

**Events (amends f8dh 5).** `N` and `H` as f8dh says; the state event is `<tick> R <state>` (the names above), because `Q`
is the power event of ADR dnm7 (qrdr, merged 2026-12-16). Part A2 adds `<tick> O <axis> <min|max>`.

**Stream.** Part A1: format 15 (the next free number at merge, [specs/README.md](../README.md)): `MachineInfo.switches`
(`[{ "axis", "end", "at" }]`, mm, X before Y before Z, `min` before `max`), the messages `Switch`, `Firmware`, `Homing`,
`Homed` and `Alarm`, the warning codes `homing_without_switch` and `switches_not_simulated`. Part A2: the next free number
(16 if no other bump merged in between): `switches[].kind` (`"limit"`, `"stop"`) and `contact` (`"no"`, `"nc"`), the
message `PowerCut { at_ns, axis, end, position }`.

**Dump** (kthx, `format_version` stays 1): part A1 adds `inputs`, `states` and `homed` as the Scope says; part A2 adds
`power_cut` (`{ "time_ns", "axis", "end" }` or null).

**Sender mode and scenario files.** Homing from an outside sender needs nothing new from the sender: the switches come from
the machine, the server passes the inputs file in the sender source as it passes the probe rules today, and the catalog
homing lines are setup lines. A scenario needs no new key: its `settings` (and `--setup`) are sent after the machine's lines
and win, so `$22=0` turns homing off and `$21=1` turns hard limits on. Part A1 ships `config/scenarios/vf1-sender.toml`
(`machine = "db:unclephil-volksfraese-vf1"`, sender on 127.0.0.1:5000, like `longmill-sender.toml`). `[[fault]]` stays kthx's.

**Other controllers.** grblHAL only in parts A1 and A2. A machine file with switch keys under `fluidnc`, `linuxcnc` or
`g2core` stays refused (criterion 15); a catalog machine's assumed switches are dropped there with the `Hello` warning
`switches_not_simulated` (criterion 33), so a catalog machine that ran under FluidNC before still runs.

**Lasers (part A2).** A catalog laser with `homing = true` gets X and Y home switches as a mill does, and the setup lines
`$44=3`, `$45=0`, `$46=0` beside `$22`, `$23`, `$27` (one cycle with X and Y; Z, a phantom axis on most lasers, is never
homed; verify the cycle settings' numbers in the pinned core). A laser machine file may give X and Y switches already in
A1; its homing settings are then the scenario's.

**Changes to "Out".** Drawing switches in the 3D app is In (part A1). Still Out: the door or e-stop drawn or pressed from
the app; the firmware's `MPos` beside the machine's position in the app; homing automatically at Start in the program
source; a `start` other than 0 for catalog machines; a mechanical end stop that stalls an axis (Frage 8jfp option B);
FluidNC and LinuxCNC switches.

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

Part A: switches, homing, hard limits *(2026-12-21: criteria 1 to 10 and 12 to 15 are part A1, criterion 11 is part A2;
the Amendment adds 25 to 35 to A1 and 36 to 41 to A2)*
1. Given machine files with `limit_min` outside the travel, `limit_max` at or below `limit_min`, `start` outside the travel,
   `limit_contact = "maybe"` or `limit_min = "a"`, then loading fails with one ed3f error line naming the key; given a machine
   without the keys, every existing machine test passes unchanged. *(2026-12-21: "outside the travel" for `limit_min` and
   `limit_max` reads "more than 10 mm beyond the travel's end" (the switch zone of the Amendment); a `limit_min` 10 mm below
   `travel_min` loads, 10.001 mm below fails; `start` outside the travel still fails.)*
2. Given `limits-router`, then `machsim-core` writes `limit x min -37750 no`, `limit y min -25250 no` and `limit z max 12750 no`
   (with `start` 150, 100, -50 at 250 steps/mm) and the file equals `tests/fixtures/inputs/limits-router.txt` byte for byte.
   *(2026-12-21: its first line is `machsim-inputs 1`, the file part A1 builds; given n030's `probe-router` without
   switches, the file is still `machsim-probe 1` byte for byte as n030's fixtures.)*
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
   (`ALARM:9`; verify); with `$22=0`, `$H` is answered as today (`error:5`; verify). *(2026-12-21: the app's side of this
   run is criterion 28.)* *(2026-12-21, lead, the customer's answer to Frage 8jfp: without any setting the built-in machine's own setup has `$22=0`: `$H` is
   `error:5`, no step, no alarm. `ALARM:9` needs the explicit `$22=9`.)*
8. Given `limits-hard.toml`, `$H`, then `G0 X-5`, then the firmware raises `ALARM:1`, the last `S` event moves X to -1.000
   (the press step), the dump's `alarms` has code 1 and `states` ends with an `Alarm` entry, `?` shows `Pn:` with `X`; then
   `$X` is answered `ok` (verify the message), `G91 G0 X2` moves X to 1.000 and `Pn:` no longer shows `X`. The same in two
   runs (step for step).
   (2026-12-21, lead: the spec's text was wrong about the firmware. On grblHAL a hard limit is a critical event, as in Grbl:
   the first `$X` does not lift the alarm (answered `[MSG:Reset to continue]` and `error:79`, or `ok`, depending on timing);
   after a soft reset (`0x18`) a second `$X` is answered `ok`, then `G91 G0 X2` moves X to 1.000 and `Pn:` no longer shows
   `X`. The simulator shows what the firmware does; this reading
   replaces the second half above.)
   (2026-12-23, lead-proposal, issue 91: the answers are not timing-dependent, the sender was. The firmware's own sequence
   after `ALARM:1` (pinned core: protocol.c `protocol_exec_rt_system`, grbllib.c, system.c): it prints `[MSG:Reset to
   continue]`, throws away its input (protocol.c:492) and from then on answers only `?`, `$` lines and 0x18; `$X` is always
   `error:79` there (system.c:1172, `sys.blocking_event`). `0x18` starts the firmware again, which throws away its input
   once more (grbllib.c:483); the line `[MSG:'$H'|'$X' to unlock]` (protocol.c:176) says that it is read again, and only then
   is a `$X` answered `[MSG:Caution: Unlocked]` and `ok`, and `G91 G0 X2` moves X to 1.000 with `Pn:` free of X. The
   `ok` that the first `$X` was "sometimes" answered with was the answer to the empty line of the test's `?` + line end
   (the firmware answers an empty line with `ok`), read as the reply to `$X`; a sender sends `?` as the bare realtime byte.
   A line sent between 0x18 and the lock message is lost without an answer when it arrives before the buffer is emptied (not reproduced in 60 runs on a loaded host, but the code allows it); a test after `0x18` waits for that message, not
   for a sleep or a status. The test reads `error:79` for the first `$X` and exactly `[MSG:Caution: Unlocked]`, `ok` for
   the second. Also, the `?` + line end of the old test held the simulated stepper at every poll (a line on its way, issue
   68), so that the back-off took 20 s to 40 s of host time and more under load; with bare `?` it takes about a second.)
9. Given `limits-home.toml` (hard limits off), `$H`, then `G0 X-5`, then no alarm is raised and the machine passes the switch;
   the core reports `out_of_travel` for X below -2 in the dump's `warnings`, as for any move past the travel.
10. Given `limits-home.toml` plus `$20=1` after `$H`, then `G0 X400` is refused by the firmware's soft limit as today
    (`ALARM:2` or `error:15` for a jog; verify) and no switch changes.
11. Given `limits-router` with `limit_contact = "nc"` on X and `$5=0`, then `?` shows `X` in `Pn:` at power-on; with `$5=1`
    (verify the mask) it does not, and `$H` homes as in criterion 4. *(2026-12-21: part A2; in part A1 `limit_contact`
    accepts only `"no"` and `"nc"` fails with "normally closed switches come with part A2", so no half-built key ships.)*
    *(2026-12-22, part A2: `"nc"` loads on an axis with a `limit_min` or `limit_max`; the tests are `acceptance_anjs_a2.rs`
    of `machsim-ctl` (power-on `Pn:`, `$5=1`, homing) with `tests/fixtures/nc-config/machines/limits-router-nc.toml`; the
    firmware's pin is active at rest with `$5=0`, and the limit interrupt's edge follows `$5`.)*
12. Given n030's `probe-router` and `tests/fixtures/tool-length.nc` (no `start` keys), then the run's events and probe results
    are those of n030 criterion 12 unchanged; given `probe-router` with `start` X 10 added, then the probe rule's box moves by
    -2 500 steps and the plate is still found at machine X 20 (dump `position`), while the firmware's `PRB` says X 10.000
    (its own `MPos`, not homed).
13. Given an event file with `N`, `Q` and `H` lines, then `machsim-core` parses them, applying them changes no position, and
    rebasing moves them like `M` and `C`; files without them parse as before. *(2026-12-21: the state event is `R`, not
    `Q`, here and in criterion 17; `Q` stays dnm7's power event and its lines parse as before.)*
14. (Nightly) Given `machsim-server --live --machine limits-router` and a sender that sends `$H`, then the server's run writes
    the same inputs file as criterion 2 and the firmware answers `ok` with `MPos:0.000,0.000,0.000`. *(2026-12-21: in the
    program source and in the sender source (`--sender`, a test client over TCP) alike; the catalog case is criterion 27.)*
15. Given `limits-router` with `--controller fluidnc` (or `linuxcnc`, `g2core`), then the run exits non-zero with one line
    naming the controller. *(2026-12-21: for machine files; a catalog machine's assumed switches are dropped instead,
    criterion 33.)*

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

*(2026-12-25, lead-proposal, part B built after kthx parts B to D; each place where the text above no longer fits, and what was built;
Proposal, vetoable at the demo. Details: [adrs.md](adrs.md), dated notes of 2026-12-25, and ADR [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md).)*
- **Where the tests start (criteria 16 to 21).** "After `$H` with `limits-home.toml`" does not fit the trigger: the limits router starts at
  X 150, inside `x = [50, 300]`, so a position fault fires while it homes (the first step of the cycle stands in the box). The tests of
  these criteria use the built-in machine, which stands at X 0 (no homing needed, `door.toml`, `estop.toml`, `input-*.toml` have no
  machine); criterion 22's `X` before `D` and criterion 24 run on the limits router after `$H`.
- **The fault kind (criterion 23 and the Scope).** `input` has `pin`, `level` and `duration` as written. A time trigger on a pin fires
  at the first step at or after it (kthx part D), so a machine that stands (in a hold, behind its door, in an alarm) never reaches one.
  What presses an input while the machine stands is a `line` trigger: the broker holds the line until the replies of the lines before
  it are in and the machine is at rest, and the tap presses the input in that idle stretch (the "fault points with `at` lines" of the
  Scope are the ones of kthx part D; the inputs file `machsim-inputs 4` has no `input` line of its own). `duration` counts on the
  firmware's own clock, as `delay` does (a held machine makes no steps, and the run clock does not advance).
- **Criterion 16: sub-states.** On the built firmware (no parking) a door in motion stops the machine with the firmware's own deceleration (249 steps, 1 mm,
  with `$120` at 500 mm/s²; 4 mm with the default settings): `?` shows `Door:2` while it decelerates, `Door:1` once it stands with the door still open (`Pn:D`), `Door:0` after the input is off
  (the door closed, the machine waits for `~`); `Door:3` belongs to the parking resume. The spec's "`Door:2` then `Door:1`" holds, and
  the tests at `--speed 0` cannot count on seeing them: the 2 s of the firmware's clock pass in a few milliseconds of host time, so
  they wait for `Door:0`, which stays until `~`, and read the rest from the dump (`inputs`, `states`, `faults[].position`). At `--speed 1`
  the demo shows all three. `Q` in "`N`, `Q` lines" reads `R`, the state event of the Amendment 2026-12-21.
- **Criterion 18.** `ALARM:10` with `[MSG:Emergency stop - clear, then reset to continue]`, the letter is `E`; `$X` is `error:79` while
  the input is on, and a soft reset shows nothing at all (the firmware stays in its alarm loop: no welcome line, no unlock). After the input is off, 0x18
  (welcome line, then `[MSG:'$H'|'$X' to unlock]`) and `$X` bring it back to `Idle`. "At a later time" is a `line` trigger (`estop-release.toml`: the input goes off before the fourth line).
- **Criterion 19.** A reset input for 10 ms in motion is the firmware's own `ALARM:3` and the machine stands at X 30.000.
- **Criterion 20.** "A start input at run time 3 s" would fire during the move (X 30 is reached at about 3 s), not after the hold; the built
  test presses the start input with a `line` trigger (the broker holds the sender's next line until the machine stands in its hold).
  `Hold:0` is shown from the end of the deceleration to the start input, which the broker gives as soon as the machine stands, so it is read from the dump's `states` and not from `?`.
- **Criterion 21.** Lines are counted from the first line the sender starts: a five-line program of moves has the door fault before its
  third and fifth line. The `N D` line lies in the idle stretch (the last idle marker before it is `I 1`), no step stands between the door
  opening and closing, and line 3 is answered `ok` and queued behind the open door.
- **Criterion 22.** The firmware prints the limit axes first (`X`, `Y`, `Z`), then the control letters in the order `R H S D E`: `Pn:XD`.
- **The e-stop capability adds a setting.** With `hal.signals_cap.e_stop` set the firmware registers `$484` ("unlock required after e-stop",
  default 1), so `$$` and the dump's `firmware.settings` of every run on the built simulator list `"484": "1"`: `tests/fixtures/dump-3axis.json`
  (kthx criterion 8) gained that one line. Nothing else of any recorded transcript or event file changed.
- **Criteria 17, 20 and 21: what is the same in every run.** On the built firmware the `S`, `N` and `R` lines are the same in two runs
  (one under load) from the start through the fault point, the deceleration and the input going back (the door's closing, the hold's pulse,
  the start input). The first steps of the acceleration after the cycle start differ by a fraction of a millisecond between runs (the
  firmware restarts the held block, with its planner and the grbl thread's pace; a sender's own `!` and `~` do the same, it is not the
  harness): the built-simulator tests compare through the input and then the number of steps and the end position. The stand-in compares
  whole runs.
- **Criterion 21: lines behind a door.** The firmware takes a motion line it gets behind an open door in and answers it when the cycle
  start has gone on with the move (`~`), not before; the broker therefore does not wait for those answers before it presses the next input.
- **Criteria 17 and the clock.** At a fault point the clock stays stopped until the firmware's grbl thread has taken the input (a reset or an
  e-stop stops the machine in that tick; a door or a hold decelerates it by the firmware's own steps), so that `N`, `R`, `M`, `C` and `A` stand
  on the tick of the stop. The end of a deceleration (`I 1`) is written when the steppers stop.

Part A1 additions (2026-12-21; the stand-in of yq50 criterion 11 and recorded event files unless marked nightly)
25. Given `db:unclephil-volksfraese-vf1`, then its machine has switches at X -1.000 (`min`), Y -1.000 (`min`) and Z 1.000
    (`max`), contact `"no"`, `start` 0, 0, 0; its facts keep the row `limit_switches` "fitted" (`own`) and gain the row
    `switch_positions` "X −1, Y −1, Z +1 mm (home)" tagged `assumed` (`HOME_SWITCHES`); `machsim-core` writes the inputs file
    `machsim-inputs 1` with `limit x min -250 no`, `limit y min -250 no`, `limit z max 250 no` (250 steps/mm `assumed`),
    equal to `tests/fixtures/inputs/vf1.txt`. Given every catalog mill of the pinned snapshot, then exactly those with
    `homing = true` have switches; one with `homing = false` and one without `homing` have none and write no inputs file
    (or `machsim-probe 1` where it has probe rules), as today.
26. Given the VF1's grblHAL setup lines, then the twelve derived lines are followed by `$22=9`, `$23=3`, `$27=1.000`, then the
    entry's own `[settings]` (verify in the pinned core that `$22` bit 3 is `force_set_origin` and `$23` bits 0 and 1 home X
    and Y toward negative); a catalog machine without switches gets exactly 95sn criterion 8's lines; a scenario's
    `settings` come after the machine's lines, so `settings = ["$22=0"]` makes `$H` answer `error:5` (verify). *(2026-12-21, lead, the customer's answer to Frage 8jfp: a machine without switches gets `$22=0`: a catalog
    machine as the line after its own `[settings]` (95sn criterion 8's lines, then this one), the built-in machine and a
    machine file without switch keys as their first line; a machine with switches never gets it.)*
27. (Nightly) Given `machsim-server --scenario config/scenarios/vf1-sender.toml` (port 0), a test client over TCP that sends
    `$J=G91 X200 Y300 Z-50 F3000`, waits for `Idle` and sends `$H`, then `$H` is answered `ok`, `?` shows `Idle` and
    `MPos:0.000,0.000,0.000`; the stream's last `Position` is X 0, Y 0, Z 0 within one step; the stream has, in this order,
    `Firmware` `home`; for Z `Homing` `seek`, `Switch` `max` pressed, `Homing` `pull_off`, `Switch` released, `Homing`
    `locate`, `Switch` pressed, `Homing` `pull_off`, `Switch` released; the same for X and Y in one cycle (grblHAL's default
    `$44`, `$45`; verify); `Homed` X, Y, Z `ok`; `Firmware` `idle`. No `OutOfTravel` message and no `out_of_travel` warning
    (the switch zone). Run twice, one under load: the rebased stream is the same message for message.
28. Given the built-in machine in the sender source with `$22=9` and `$H` (nightly), then the stream has `Firmware` `home`
    and, at the first step of the cycle, the warning `homing_without_switch` for Z with the text of ux-notes, once (not at
    every step), then the same for X and for Y when their cycle starts; then `Alarm` with the code of criterion 7 and its
    text, and `Firmware` `alarm`. Given a recorded event file of that run, then the same messages come out (no firmware
    needed). Given a machine with switches on every homed axis, then the warning never appears. *(2026-12-21, lead, the customer's answer to Frage 8jfp: given
    the built-in machine in the sender source with no setting and `$H`, then the answer is `error:5`, no `Firmware` `home`
    and no step follow, and the app shows the refused line and the readout row of "A machine without switches"; the next
    line of the sender takes the line away; on a machine with switches the line never shows.)*
29. Given criterion 8's run, then the stream has `Switch` X `min` pressed at the step to X -1.000, `Firmware` `alarm` and
    `Alarm { code: 1, text }` with the table's text; after `$X` `Firmware` `idle`, after `G91 G0 X2` `Switch` released.
    (2026-12-21, lead: as criterion 8's note, `Firmware` `idle` comes after the soft reset and the second `$X`.)
    Given every code 1 to 22, then the table has a non-empty text for it, and an unknown code gets "Alarm <n>".
30. Given `limits-router` in the server (start 150, 100, -50), then the first `Position` is X 150, Y 100, Z -50 and,
    after `$H` with `limits-home.toml`'s settings, the last is 0, 0, 0 within one step; `MachineInfo.switches` lists X `min`
    -1, Y `min` -1, Z `max` 1.
31. Given every new message, the new warning codes and a `MachineInfo` with and without `switches`, then each encodes and
    decodes to itself, one line each; a `Hello` of format 14 to this decoder fails with the existing version error;
    `FORMAT_VERSION` is the next free number at merge (15 if nothing else merged).
32. Given the event file of criterion 4's run as a recording, then playing it gives the same `Switch`, `Firmware`, `Homing`
    and `Homed` messages as the live run of criterion 30, and seeking to any time gives the switch states and the homing
    phase of that time (pure functions of the events up to it).
33. Given `db:unclephil-volksfraese-vf1` with `--controller fluidnc` (and `linuxcnc`), then it starts as before this spec,
    with no switches, no homing lines and the `Hello` warning `switches_not_simulated` ("Switches are simulated with
    grblHAL only: FluidNC runs this machine without them").
34. Given the app at 1280 x 800 with the shots of ux-notes "Screenshot check" (VF1 at rest; during the Z seek; after `$H`;
    after a hard limit on `limits-router`; the built-in machine during `$H`), then the tester views each and finds what
    ux-notes describes; the headless panel test finds no clipped text in the chip, the readout rows and the two view lines.
35. (Nightly) Given `machsim-ctl run --machine db:unclephil-volksfraese-vf1 --gcode` with a program whose first line is
    `$H` followed by `G0 X100 Y100`, then the dump's `homed` is X, Y, Z, `position` is 100, 100, 0 and `alarms` is empty:
    homing works in the program source too.

Part A2 additions (2026-12-21)
36. Given machine files with `stop_min = "a"`, `stop_max` more than 10 mm beyond `travel_max`, or `stop_max` at or below
    `stop_min`, then loading fails with one ed3f error line naming the key; given `config/machines/volksfraese-vf1.toml`,
    then `machsim-core` writes the inputs file with its `limit` and `stop` lines (header: the next number) equal to
    `tests/fixtures/inputs/volksfraese-vf1.txt`, the `stop y max` line at (911 - 455) x 250 = 114 000 steps.
37. Given `volksfraese-vf1` (hard and soft limits off) and `G0 Y500` before any homing (the machine at Y 455), then the last
    `S` event is the step that reaches Y 911.000, the event file ends with `O y max` at that tick, the simulator exits with
    status 3, `machsim-ctl run` exits non-zero with "Power cut: the shut-off switch Y max at Y 911.000" and the dump has
    `power_cut` `{ time_ns, "y", "max" }`; two runs (one under load) give the same last step. *(2026-12-22, Frage 7d31 answered B
    with a limit alarm: the simulator does not exit with status 3 and the sender's connection stays open; the last `S` is the
    step that reaches Y 911.000, `N Y` and `O y max` follow at its tick, no `S` follows for the rest of the run (the firmware
    goes on: `MPos` Y 500 after `G0 Y500`, the dump's `position` stays 911.000), and with `$21=1` the firmware's own `ALARM:1`
    and `R alarm` follow. `machsim-ctl run` exits non-zero when the program ends, with the line above; the dump has
    `power_cut` (left out of the dump when no switch cut the motors, not `null`). The file's VF1 settings are those of
    `config/scenarios/vf1-file-sender.toml`, `$21=1` among them; the criterion's "hard and soft limits off" reads: without `$21`
    the firmware raises no alarm and `?` shows `Pn:Y`.)* *(2026-12-24, issue 110: the cut step never depended on the host; the
    flake was `machsim-ctl` ending a run after 10 s of wall time or at a stale `Idle` report, on a host too busy to finish the
    move, and the killed firmware left a half line. `machsim-ctl` now waits while the reported position changes and takes
    only an `Idle` report newer than its `?` with an empty planner as the end.)*
38. Given the run of criterion 37 in the server's sender source, then the sender's connection closes, the stream has
    `PowerCut { axis: y, end: max, position: 911 }` and `LiveState` `ended`; Start brings the controller on at the machine's
    `start` (Y 455) on the same address (Frage 7d31, default A). *(2026-12-22, Frage 7d31 answered B with a limit alarm: the
    sender's connection stays open and `?` is answered (`Pn:Y`), `LiveState` does not change, the stream has `PowerCut` and,
    with `$21=1`, the firmware's `Firmware` `alarm` and `Alarm` code 1; Stop and Start switch the controller off and on again at
    the machine's `start` (Y 455), as for any run.)*
39. Given a catalog laser with `homing = true`, then it has switches X `min` -1 and Y `min` -1 only, its setup lines add
    `$22=9`, `$23=3`, `$27=1.000`, `$44=3`, `$45=0`, `$46=0` (verify the numbers), and `$H` homes X and Y to 0, 0 with no Z
    step and no `homing_without_switch` warning; a laser with `homing = false` has none. *(2026-12-22: verified on the built
    simulator: `$44` is the axis mask of the first homing cycle (X 1, Y 2, Z 4; the defaults are 4, 3, 0), so `$44=3` homes X
    and Y together and `$45=0`, `$46=0` switch the other cycles off; the `H` event of the run is `H XY 1`.)*
40. Given `MachineInfo.switches[].kind` and `contact` and the message `PowerCut`, then they encode and decode to themselves;
    a `Hello` of A1's format fails with the version error; `FORMAT_VERSION` is the next free number at merge. *(2026-12-22:
    16; `PowerCut { at_ns, axis, end, position }` means "the motors lost power".)*
41. Given the app with `volksfraese-vf1` (shut-off markers drawn as ux-notes says) and after the power cut of criterion 38,
    then the tester finds the markers and the power-cut line of ux-notes; the headless panel test finds no clipped text.
    *(2026-12-22, Frage 7d31 answered B with a limit alarm: "after the power cut" reads "after the motors lost their power";
    the chip says `Motors off` (with `Alarm 1 · Motors off` when the firmware alarmed), not `Live · Off`; the line under the
    chip is the firmware's alarm, if there is one, then "Motor power cut: the shut-off switch Y max at Y 911.000" and what to do
    next (see ux-notes); the readout has the row `Motors: off`.)*

## Fragen

None in the original spec. The customer's decisions this spec touches (firmware reuse, the tap) are covered by Frage yw06 A;
Frage j8t0 of kthx (alarms only from the firmware) applies here too and its default A is what this spec builds on.

Added 2026-12-21 (architect):

**Frage 8jfp (ENDSTOP)**: What does the simulated machine do when the firmware drives an axis that has no switch, as in a
homing cycle on a machine without switches? A: the firmware's real cycle runs on: the axis leaves the travel box until the
firmware gives up with `ALARM:9`, and the app says at once that the axis has no switch (criterion 28). B: the machine gets a
mechanical end stop a little beyond each travel end: the axis stops there and the motor loses steps, the firmware still
believes it moved, the app shows the stall; this applies to every move past the travel, not only to homing (a new
simulation-model rule with its own criteria, built after A1). C: both: A now, B as its own issue later. Recommendation: A
(after A1 every catalog machine with `homing = true` has switches, and switches are one key per axis in a machine file, so
the case is rare and the message tells why). Default: A.

**Answered 2026-12-21 (lead, the customer's answer to Frage 8jfp)**: neither as the normal case. "A machine that cannot
home is normally built so that you cannot home on it, e.g. with $H." A machine without home switches gets `$22=0` among its
setup lines and the firmware refuses `$H` itself (`error:5`); the app shows the answer and says that the machine has no
home switches. Option A's run remains only for a scenario that sets `$22=9` on such a machine. See "A machine without
switches" and criteria 7, 26 and 28.

**Answered 2026-12-21 (lead, the customer's answer to Frage 7d31)**: "B and limit alarm": the rear shut-off switch takes the
power from the motors only, the controller stays connected, and the firmware raises its hard limit alarm. Built in part A2
(2026-12-22): the alarm comes from the firmware through its limit input, the motors stop as the simulator's model says, the
app shows "Motors off" and what to do next. Criteria 37, 38, 40 and 41 carry a dated note.

**Frage 7d31 (SHUTOFF)**: What happens when the Volksfräse reaches a rear shut-off switch? A: the whole controller loses
power: no further step, the sender's connection closes, the app shows "Power cut" with the switch, and Start switches it on
again at its power-on position (as if you had moved it off the switch by hand). B: only the motors lose power: the
controller stays on and connected and keeps believing it moves, the axes stand still, its position no longer matches the
machine until you home again; the app shows "Motor power cut". Recommendation: A (what "switches the machine off" means,
and the simplest to see). Default: A.

Decided as **(Proposal)**, vetoable at the demo: one limit input per axis for both ends; the physical start position and the
core never adopting the firmware's `MPos`; the input kinds and `duration`; line-triggered inputs change while the firmware is
idle; the barrier instead of the tap locking the homing axis (ADR f8dh D stays the fallback). Added 2026-12-21: the build
order A1, A2, kthx B and D, B; the inputs file built in A1; the switch zone of 10 mm; the assumed catalog switches at
-1/-1/+1 mm with `$22=9`, `$23=3`, `$27=1.000` and `start` 0; the shut-off switch keys and the exit status 3; the state event
`R`; the homing phases derived in the core; the stream messages and warning codes; the app's display of
[ux-notes.md](ux-notes.md); the VF1 machine file's assumed positions.

## Links

Issue #54; Curvyo spec `3q0n-machine-setup-and-jog` (SIM-A1, SIM-T1, SIM-T2); ADRs
[f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md), [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md),
[neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md), [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md).
