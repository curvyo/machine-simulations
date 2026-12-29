# ADR f8dh: Limit switches and control inputs driven from the machine model

**Status:** Proposed (spec [anjs](../../specs/anjs-limit-home-door-estop-inputs/specification.md), issue #54; extends ADR
[neer](neer-feedback-from-simulation-into-firmware.md) and [kjrm](kjrm-test-harness-scenario-dump-faults.md); within Frage yw06
default A, so not `needs-customer`)

## Context

Issue #54 wants limit/home switches per axis in the machine file, `$H` homing with the firmware's own settings, hard-limit
`ALARM:1`, door, e-stop, reset, feed hold and cycle start inputs at a scripted line, time or position, `Pn:` as grblHAL
reports it, and every pin change at the same step in two runs. ADR neer drove the probe input from rules in the tap and said
that limit or door inputs would need "ask on read" (its option A) with their own ADR. This is that ADR.

How the grblHAL Simulator (`63fd410`, core `ed377fe`) wires these inputs today, read from its source:

- Limits: one input per axis on GPIO port `LIMITS_PORT0` (the second port exists only with `SQUARING_ENABLED`, off), read by
  `limitsGetState` in `src/driver.c`; a rising edge raises `Limits0_IRQHandler` → `limit_interrupt_handler`
  (`machine_limits.c`), which for hard limits calls `mc_reset()` and sets `ALARM:1` in interrupt context. Nothing drives the
  port: `simulate_hardware` (`src/simulator.c`) and `grbl_per_tick` (`src/grbl_interface.c`) hold only a commented-out
  placeholder and a TODO; the keys `x y z X Y Z` on stdin toggle the bits.
- Homing: `homing_cycle` (`machine_limits.c`) runs on the grbl thread, polls `hal.homing.get_state()` and writes
  `sys.homing_axis_lock`, which the stepper interrupt applies to the next step (`stepper.c`). The grbl thread runs on wall
  time and the stepper may run up to 1 ms of simulated time ahead of it (`stepper_may_fire`, `src/mcu.c`), so the lock comes
  a host-dependent number of steps after the switch.
- Control: `CONTROL_PORT` bits reset, feed hold, cycle start, door are passed bit for bit as `control_signals_t` by
  `systemGetState`; the e-stop key sets bit 4, which is grblHAL's `block_delete`, outside `CONTROL_MASK`, and
  `hal.signals_cap.e_stop` is not set, so there is no e-stop today. Reset and e-stop are handled in interrupt context
  (`control_interrupt_handler` → `mc_reset()`); door, hold and cycle start set flags the grbl thread executes.

## Options considered

- **A. Ask on read** (neer option A): the firmware asks our side for the level of every input it reads. Lost for neer's
  reasons, and worse here: `limitsGetState` and `systemGetState` are read for every status report, and LinuxCNC's realtime
  thread cannot block.
- **B. Switch thresholds and scripted inputs evaluated in the tap**, as the probe: switches are per-axis step thresholds (a
  pure function of the step counter), scripted inputs are actions on kjrm's fault points (time, position) or a pipe command
  (line). The level changes at the tick of the step that crosses the threshold; for inputs the firmware handles in interrupt
  context (hard limit, reset, e-stop) the reaction follows in the same tick, deterministic. For inputs the grbl thread
  handles (homing switches, door, hold, cycle start) a **barrier** makes it so: after an input change the stepper waits until
  the grbl thread has made one full pass (two heartbeats of `sim_process_realtime`) before its next step. Held ticks do not
  count in the tap's ticks (issue 27), so the barrier costs no simulated time.
- **C. The broker toggles stdin keys when it sees the position in the event file.** Lost: up to seconds of simulated time
  late at `--speed 0`, different every run.
- **D. The tap locks the homing axis itself** (clears `sys.homing_axis_lock` when the switch closes). Deterministic for
  homing without a barrier, but the driver writes the core's state, and door, hold and cycle start would still need B's
  barrier; kept as the fallback if the barrier does not hold in the pinned core.

## Decision (Proposal)

**B with the barrier; D as fallback for homing only.**

1. Machine file (whf1, ed3f rules), per axis: `start` (power-on position, default 0), `limit_min`, `limit_max` (the
   position at or beyond which the switch at that end is pressed, optional), `limit_contact` (`"no"` default, `"nc"`). Both
   ends of an axis drive its one input, as on most GRBL boards; NC means the input is active while the switch is not pressed.
2. The core's position is physical: `start` plus the tapped steps. The firmware's `MPos` after homing is the firmware's own
   belief and is never adopted; when its settings (`$22`, `$23`, `$27`, `$130..$132`) match the machine file the two agree,
   otherwise the dump shows both. Probe thresholds (neer) and fault-point boxes (kjrm) subtract `start`.
3. Inputs file (kjrm), grown to `machsim-inputs 2`: `limit <axis> <min|max> <steps> <no|nc>` (pressed when the step counter
   is at or below / at or above `steps`; `steps = floor((limit_min - start) * steps_per_mm + 1e-9)` for `min`,
   `ceil((limit_max - start) * steps_per_mm - 1e-9)` for `max`) and an `input <pin> <on|off> [<ticks>]` action on `at` lines
   (pins `door`, `reset`, `estop`, `hold`, `start`; the optional ticks switch it back after that long). The step counters
   count every step, with or without probe lines.
4. E-stop: the patch maps the sim's e-stop pin to `control_signals_t.e_stop`, adds it to `CONTROL_MASK` and sets
   `hal.signals_cap.e_stop`; reset stays reset.
5. Events: `<tick> N <letters>` after every input change (the active inputs in grblHAL's `Pn:` letters, `-` for none),
   `<tick> Q <state>` on every firmware state change (chained `grbl.on_state_change`), `<tick> H <axes> <0|1>` when homing
   ends (chained `grbl.on_homing_completed`). The core parses them; rebasing treats them like `M` and `C`; they move nothing.
6. Without `-P` the keyboard keys work as before; with it, stdin is kjrm's command pipe, which gains `input <pin> <on|off>`.

LinuxCNC later (issue #57, not built here): the same thresholds as a HAL netlist of standard components, `stepgen.N.counts`
into `wcomp` per switch, onto `joint.N.home-sw-in`, `joint.N.neg-lim-sw-in` and `joint.N.pos-lim-sw-in`; e-stop through
`iocontrol.0.emc-enable-in`; LinuxCNC has no door input in its core (a `halui` pause or `motion.feed-hold` pin stands in).
Motion samples them in the servo thread, so there a switch is late by up to one servo period, as on a real LinuxCNC machine.

## Consequences

- The tap patch grows by the thresholds, the input actions, the barrier in `src/mcu.c`, the e-stop mapping and three events.
  The barrier is per input change, so a run without switches or inputs costs nothing more.
- `machsim-core`: machine-file keys, the physical start, threshold and inputs-file writer, three event tags.
  `machsim-server --live` writes the same inputs file, so a live run with a switch machine behaves as `machsim-ctl run`.
- Separate home switches (grblHAL's home inputs beside the limits), two inputs per axis, switch hysteresis and debounce
  bounce are not modelled; the switch releases at the first step back.
- No new crate, no new dependency.

## Dated notes

- 2026-12-21 (architect, spec anjs "Amendment 2026-12-21"; Proposal): the decision stands; five amendments. (1) Order: part A
  is split into A1 and A2 and no longer waits for kjrm's fault points: A1 grows the probe rule file into `machsim-inputs 1`
  (probe lines unchanged, `limit` lines), passed with `-P` as today, and kjrm's `gap` and `at` lines, anjs B's `input`
  action and A2's `stop` lines each bump the internal header to the next number when they merge (decision 3 above names
  `machsim-inputs 2`; read "the next number"). The barrier is built like the tap's existing wait for a planned line (issue
  68). (2) Decision 1: a switch may lie up to 10 mm beyond the travel's end (the switch zone), because grblHAL's envelope
  after homing with `force_set_origin` is the travel and the switch closes the pull-off beyond it; the core does not report
  `out_of_travel` between the travel and such a switch. (3) Decision 5: the state event is `<tick> R <state>`, since ADR
  [dnm7](dnm7-laser-model-and-power-from-the-firmware.md) took `Q` for power. (4) Shut-off switches (`stop_min`,
  `stop_max`, part A2) are not a firmware input: at the step that reaches one the tap writes `<tick> O <axis> <min|max>` and
  the simulator exits with status 3 (the controller lost power; spec Frage 7d31, default A); the firmware's e-stop of
  decision 4 is another thing and stays for part B. (5) The app now draws switches and shows the homing state (from the
  `R`, `H` and `A` events and the core's own threshold check); `machsim-app` changes, still no new crate (ADR
  [0nvx](0nvx-crate-layout-core-io-app.md): the switch states and phases are pure functions in `machsim-core`). Catalog
  machines with `homing = true` get assumed home switches at -1/-1/+1 mm and the setup lines `$22=9`, `$23=3`, `$27=1.000`.
  No new ADR is needed for the input pins in the tap: this ADR is that decision.
- 2026-12-22 (implementer, spec anjs part A2; the customer's answer to Frage 7d31, 2026-12-21: "B and limit alarm"; Proposal
  for the details): amendment (4) above is replaced. A shut-off switch takes the power from the **motors** only; the
  controller stays on and connected. In the tap the `stop <axis> <min|max> <steps>` lines (`machsim-inputs 2`) are rules like
  the `limit` lines: they drive the axis's limit input, so the firmware raises its own hard limit alarm through that input
  (real firmware or nothing, ADR [aafb](aafb-reuse-real-firmware-tap-at-the-step-layer.md): the alarm is the firmware's, with
  `$21=1`), and at the step that reaches one the tap writes `<tick> O <axis> <min|max>` and sets `motors_off`: no further
  step pulse moves the machine, is counted or is written, so the position of the core stays on the switch while the firmware's
  `MPos` runs on, until the run is stopped and started again (a new simulator). The simulator no longer exits with status 3;
  `machsim-ctl run` ends non-zero with the switch named instead. A normally closed contact (`limit <axis> <min|max> <steps> nc`)
  makes the axis's input active while none of its switches is pressed, and the limit interrupt's active edge follows `$5`
  (falling for an inverted pin), as a microcontroller driver sets it. A limit and a shut-off switch may not share an end of
  an axis (one marker and one `Switch` message per end). Catalog lasers with `homing = true` get X and Y home switches and
  `$44=3`, `$45=0`, `$46=0`.
- 2026-12-22 (implementer, review round of part A2; Proposal): the limit interrupt's edge is set again in the driver's
  `settings_changed`, as real drivers do, not only in `limitsEnable` (the core calls that on `$21`, a reset and a homing cycle),
  so a `$5` written after `$21` without a reset reaches it. The tap also checks the shut-off rules at power-on, after the
  limit levels: a machine that stands on a shut-off switch has no motor power from the start (`O` at tick 0, no step moves it).
- 2026-12-25 (lead-proposal, spec anjs part B; Proposal): decision 3's `input` action on `at` lines and decision 6's pipe command are built as kthx part D
  made the machinery: the inputs file of a run that presses inputs is `machsim-inputs 4` (part D's lines, no `input` line), the broker applies an `input`
  fault at a fault point (`input <pin> <on|off>`, the clock standing, `timer <n> <ticks>` for a `duration`) and at a line of the sender (`input <pin>
  <on|off> <n>`: the tap waits for the machine to be at rest, stamps `F <n>`, presses, and answers `ack` in the byte stream). The e-stop mapping of decision 4 is
  built as written. At a fault point the clock stays stopped until the grbl thread has taken the input, and the control interrupt arms the barrier of decision 1.
  `N` lists the limit axes then `R H S D E` (the order of `Pn:`). In a scripted run (header 4) the tap writes every state change; in every run (issue 135) it treats a machine that stands in
  a hold, behind its door, in an alarm or in a program stop as waiting. The door's states on the built firmware (`--speed 1`): `Door:2` while the machine decelerates, `Door:1` once it stands with the door open, `Door:0` when the door is closed (waiting for `~`); `Door:3` (restoring) is the parking resume and not seen without parking.
