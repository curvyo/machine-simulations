# ADR neer: Feedback from the simulation into the firmware (probe input)

**Status:** Proposed (extends ADR aafb decision change 4 and closes its open problem 2; within Frage
yw06 default A, so not `needs-customer`)

## Context

Issue #34 wants the whole tool-length process played through: tool change, measure the tool on a
fixed tool setter or a touch plate on the stock (`G38.2`), set the offset, cut. So the firmware's
probe input must switch when the simulated tool tip touches the setter or the plate. The tip is the
machine Z from the tapped steps minus the tool's gauge length from our tool table (spec n030), so a
wrong length gives a wrong measured offset, as on the machine.

What the firmware does with the input (grblHAL Simulator, core `ed377fe`): `mc_probe_cycle` reads
`hal.probe.get_state()` once before the move (triggered or not connected: `ALARM:4`), then the
stepper ISR reads it at the top of every interrupt while `Probing_Active`, before it makes that
interrupt's steps; the first read that sees "triggered" stores `sys.position` as the probe position
and cancels the motion. The simulator's driver answers from a GPIO port that only `p` on stdin
toggles (spike: untimed, aafb open problem 2). The simulator runs `-t 0` about 140 times faster than
real time, on its own 16 MHz tick.

Requirements: the trigger happens at the same step in every run (epic criterion 2); the reported
`PRB` is the first step that touches, as with a real switch sampled in the ISR; no cost outside
probing worth measuring; it works the same way for LinuxCNC later (`motion.probe-input` HAL pin),
which runs in a realtime thread that cannot wait for another process.

## Options considered

- **A. Lockstep over a pipe.** The tap patch gets a probe input fed from our side. Literally per
  simulated tick it is 16 million round trips per simulated second: impossible. The workable form is
  "ask on read": while probing, every `probeGetState` writes a query (after flushing the steps before
  it) and blocks until `machsim-firmware-io` answers from the core's contact model. Deterministic and
  0 ticks late, and the contact model can be anything (the live stock, a metal workpiece). Lost
  because: one blocking round trip per stepper interrupt while probing (thousands per `G38.2`; the
  event file is tailed by polling today, so each costs up to a poll interval); the firmware hangs if
  the answering side is slow, gone, or not started (`machsim-ctl run` without a model, a recorded
  replay tool); status reports read the pin from the core thread and would block as well; and
  LinuxCNC's realtime thread cannot block on a pipe, so the second firmware needs a different design.
- **B. Precomputed contact rules evaluated by the patched simulator on its own step counter.** At
  start, `machsim-firmware-io` writes a small rule file (from `machsim_core::probe`, out of the machine
  file and the tool table) and passes it as `-P <file>`. The patch counts the steps it already writes
  as `S` lines, and after every step pulse and every tool change it evaluates the rules for the
  current tool with integer arithmetic; `probeGetState` returns that level. A level change is written
  to the event file as `<tick> P <0|1>`. Deterministic (a pure function of the step count and the
  tool number), 0 ticks late (the level after a step is what the next interrupt reads), no channel at
  run time, no cost but a few integer compares per step. Costs: the rules are fixed for the run
  (live runs cannot reload the config anyway, spec ed3f), the contact is what a rule can say (an
  area and a height per tool, not the cut stock), and about 60 more lines in the tap patch.
- **C. "Set pin at tick T" from our side** (aafb open problem 2 as first written): our side computes
  the crossing tick from the stream and tells the simulator. Lost: our side learns of a step only after
  the firmware has made it, so without lockstep the pin comes a host-dependent number of steps late
  (non-deterministic `PRB`); with lockstep it is A.
- **D. Untimed stdin `p` toggles** (today). Lost: neither timed nor deterministic; stays as the
  manual fallback when no rule file is given.

## Decision (Proposal)

**B.** The contact model lives in `machsim_core::probe` (pure, tested); the rule file is its output in
steps, the patch only compares integers, and the core recomputes the same levels from the event
stream, so a test compares the patch's `P` events with the core's transitions step for step.

Rule file `machsim-probe 1` (text; one line per area and tool, exact syntax in the plan):
`disc <tool> <xc> <yc> <rx> <ry> <z>` and `box <tool> <x0> <y0> <x1> <y1> <z>`, all in steps of the
machine file: the probe is triggered when the tool axis is inside the area (disc in 128-bit integers,
`((x-xc)·ry)² + ((y-yc)·rx)² <= (rx·ry)²`) and the machine Z step count is at or below `z`, where
`z = floor((pad top + gauge length) · steps_per_mm)` was computed for that tool by the core. Lines with
tool `0` apply to every tool number that has none (no tool yet, or one missing from the library: the
m585 default tool, gauge 0). One probe input, the OR of all areas (setter and plate wired in
parallel). Without `-P` the simulator behaves exactly as before (stdin `p` still toggles).

Latency in ticks: the level changes at the tick of the step that reaches the threshold (same tick as
its `S` line); the firmware reads it at its next stepper interrupt, before any further step, so
`PRB` is that step's position, 0 steps after contact, every run. What a real ISR-sampled switch adds
(debounce, switch pre-travel) is not modelled.

LinuxCNC later (not built now): the same rules become a HAL netlist of standard components in the
base thread: `stepgen.N.counts` into `wcomp` and `mult2`/`sum2`/`comp` for the areas, the threshold
per tool through `mux16` indexed by `iocontrol.0.tool-number`, the result on `motion.probe-input`, no
patch and no own realtime component. Motion samples that pin in the servo thread (1 ms), so there
`PRB` is late by up to one servo period, as on a real LinuxCNC machine. FluidNC (spec 08pf) gets the
same `-P` handling in its tap.

## Consequences

- The tap patch grows by the `-P` option, the step counter, the rule check and the `P` event; the
  event parser in `machsim-core` learns the `P` tag (files without it parse as before) and idle
  rebasing treats `P` like `M` and `C`.
- `machsim-firmware-io` writes the rule file into the run's working directory before it starts the
  simulator; `machsim-server --live` and `machsim-ctl run` need the machine file and tool library to
  do so.
- Contact is tested at the tool axis against flat pads; a tool that touches a pad only with the edge
  of its diameter, the shank, probing the cut stock or a metal workpiece, and limit or door inputs are
  not covered. When one of those is specified, A ("ask on read" while probing) is the extension, with
  its own ADR, and B stays for the cases it covers.
- No new crate, no new dependency.

## Dated notes

- 2026-12-12 (spec n030, issue 34): built as decided. Measured with the real grblHAL: the probe reports the contact step
  (`[PRB:...,-30.000:1]`, the `P 1` line follows the `S` line of that step at the same tick), and the Z axis runs on 149
  to 150 steps (0.6 mm) while it stops from F200 (not the 139 steps a deceleration of 10 mm/s^2 gives), so a program
  that sets the work zero after a probe goes back to `#5063` first. `NGC_EXPRESSIONS_ENABLE=1` builds and `#5063`
  holds the probe result, so no fallback was needed. A move followed by a `G38` line is a sync point whose idle
  marker depended on the host (the state is Idle with no block for a moment); the patch now writes `I 1` at the probe
  start, so the rebased stream, and with it the `P` ticks, is the same in every run (criterion 12). The simulator's
  CPU time with `-P` was 4 percent above the same run without it (criterion 15).
- 2026-12-13 (spec anjs, issue 54): limit switches and the door, e-stop, reset, hold and cycle start inputs are not built with
  option A as the Consequences above expected: a switch is a step threshold, which B already evaluates. ADR
  [f8dh](f8dh-switches-and-control-inputs-from-the-model.md) extends B to them (and ADR [kjrm](kjrm-test-harness-scenario-dump-faults.md)
  turns the rule file into the inputs file); probe thresholds then subtract the machine's power-on `start` position.
- 2026-12-26 (architect, spec [zr2q](../../specs/zr2q-grblhal-tool-change-sequences/adrs.md) D3 and D4, issue #55; Proposal): in
  grblHAL's tool-change modes `$341=1..3` the firmware touches off before it reports the `T` event, so the rules switch to the pending
  tool the firmware passes to its own `grbl.on_probe_toolsetter` hook (applied at the next probe start; the end call's tool, the
  old one after a failed change, at once) and the tap writes `<tick> U <tool>`; the core's transitions use it. Mode 0 is unchanged. The
  probe level can be forced `on`/`off` and released (`auto`) by a scripted `input` fault with pin `probe`.
