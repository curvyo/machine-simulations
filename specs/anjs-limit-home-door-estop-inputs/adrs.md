# ADRs for "Limit, home, door and e-stop inputs from the machine model"

- [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md) (new, Proposed): switch thresholds and scripted
  inputs evaluated in the tap (neer's option B, not "ask on read"); the barrier for inputs the grbl thread handles; the
  e-stop mapping; the physical start position; `machsim-inputs 2`; the `N`, `Q`, `H` events; the LinuxCNC netlist for #57.
  This spec builds all of it.
- [neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md): its consequence "limit or door inputs ... A is the
  extension, with its own ADR" is answered by f8dh with B instead (a switch is a step threshold, exactly what B evaluates);
  neer gets a dated note pointing there. Probe thresholds subtract the new `start`.
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): the inputs file, fault points, command pipe and the dump of
  spec kthx; f8dh adds the `limit` lines, the `input` action and the dump keys `inputs`, `states`, `homed`.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): decision change 4 ("inputs flow back: probe,
  limit and door pins are driven by our machine model") is completed by this spec for grblHAL; the firmware stays a separate
  process and the patch one file. Proposed; Frage yw06 A.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): the machine file gains four optional keys per axis, same
  `format_version` (every existing file keeps its meaning).
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): keys, thresholds, the physical start and the event tags in
  `machsim-core`; passing the inputs file in `machsim-firmware-io` (both `machsim-ctl` and `machsim-server --live`); no change
  in `machsim-app` (Out: drawing switches). No new crate.

Dated notes (2026-12-13, architect, Proposal; each reversible in one PR):

- **Why the core never adopts the firmware's `MPos`.** A real machine is where its motors took it; the firmware's
  coordinates after homing are a convention of `$22`, `$23`, `$27` and `$130..$132`. Keeping the physical position lets a
  test see a misconfigured homing (the dump shows `position` and `firmware.status.mpos` apart), as SIM-C1 later wants for
  steps per mm. Before this spec both start at 0, so nothing changes for existing machines.
- **One input per axis.** The simulator has one limit port without squaring; two switches in parallel (NO) or series (NC)
  on one input is the common GRBL wiring and what the firmware's `Pn:X` reports. Two inputs per axis need `SQUARING_ENABLED`
  and are out of scope.
- **Line-triggered inputs wait for idle.** The broker cannot know at which step the firmware is when it forwards a line;
  waiting for the tap's `I 1` makes the change land at a fixed point (after the previous move) in every run. A test that needs
  an input during a move uses a position or time trigger.
- **The barrier, measured before relying on it.** Part A's first nightly test records the homing steps with and without the
  barrier under load; if the lock still varies, the fallback (f8dh D: the tap clears the axis in `sys.homing_axis_lock`) is
  built for homing and the barrier kept for door, hold and cycle start; the lead decides, the criteria stay.

Dated notes (2026-12-21, architect, Proposal; the spec's "Amendment 2026-12-21" has the details):

- **No new ADR.** [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md) is the decision on input pins in
  the tap and gets a dated note: part A split into A1 and A2; the inputs file built in A1; the switch zone; the state event
  `R` (dnm7 took `Q`); shut-off switches as a power cut (`O` event, exit status 3); the app's display.
- **Part A without kthx part D.** A switch is a step threshold, like the probe; the probe rule file already reaches the tap
  in `machsim-ctl run` and in the server's program and sender sources. A1 grows it into `machsim-inputs 1` and counts every
  step; it builds no fault point, run clock, freeze or command pipe. kthx part D reuses the file
  ([kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md) gets a dated note); part B still needs kthx B and D.
- **[dnm7](../../docs/adr/dnm7-laser-model-and-power-from-the-firmware.md)**: its `Q` (power) event stays; nothing changes
  there. The tap patch it grew is the one A1 extends; lasers home X and Y only (part A2, `$44=3`, `$45=0`, `$46=0`).
- **[aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md)**: unchanged; the customer's "real firmware
  or nothing" is why a machine without switches gets a warning and not a refused `$H` or a changed setting, and why a
  shut-off switch ends the firmware process rather than faking an alarm.
- **[whf1](../../docs/adr/whf1-machine-config-and-stock-model.md)**: dated note for the keys (`stop_min`, `stop_max` in A2) and
  the switch zone; `format_version` stays 1.
- **[0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md)**: the bullet above saying "no change in `machsim-app`" no longer
  holds: the app draws switches and shows the homing state. Switch states, homing phases and alarm texts are pure functions
  in `machsim-core` (from events and thresholds); the app only draws them. No new crate, no new dependency.
- **The switch zone.** grblHAL with `$22` bit 3 (`force_set_origin`) and `$23` homing X and Y toward negative has the
  envelope X 0..`$130`, Y 0..`$131`, Z -`$132`..0 after `$H` (`limits_set_work_envelope`, pinned core), and its switch
  closes `$27` beyond that. Putting a catalog machine's switches at -1/-1/+1 mm (outside the 95sn travel) makes the
  firmware's `MPos` and the machine's position agree before and after homing and leaves the travel box as it is. The other
  option, switches at the travel's end, would leave the two 1 mm apart after every homing and let the firmware's envelope
  reach 1 mm past `travel_max`; extending the catalog travel by 1 mm would change the box and its label ("561 x 911").
- **`start` 0 for catalog machines.** A catalog machine powers on 1 mm off its switches: every existing run on it (program
  source without `$H`) cuts where it cut before. A machine file sets `start` to show a long homing (`limits-router`,
  `volksfraese-vf1`).
- **Shut-off switch as a power cut.** Alternatives: grblHAL's e-stop input (the controller stays on, `ALARM:10`), which is
  not what the customer's machine does; only the motor power (Frage 7d31 B), which needs steps the firmware sends but the
  tap drops. The exit keeps the tap simple and deterministic: nothing after that step exists.

Dated notes (2026-12-21, lead-proposal, from the tester and review round of part A1; Proposal, vetoable at the demo):

- **Wire form of an axis.** `MachineInfo.switches`, `Switch`, `Homing` and `Homed` carry an axis as the index 0, 1, 2, as every
  existing message does (`Position`, `Step` arrays); the letters in the spec's examples (`axis: y`) are prose. The app and
  the dump turn the index into a letter for the customer.
- **`$X` after a hard limit.** Criterion 8 says `$X` is `ok` (verify), `G91 G0 X2` backs off and `Pn:` loses X. That half is
  not reproducible on the pinned core: the hard limit is a critical event (`sys.blocking_event`); `$X` does not lift it
  (`G91 G0 X2` then answers `error:79`), and after a soft reset with the switch still pressed the firmware either unlocks or
  raises the alarm again, depending on host timing; `$21=0` is refused in the alarm (`error:9`). The real-firmware test
  asserts what holds: the press at X -1.000, ALARM:1, `Pn:X`, the alarm and `Firmware` `alarm` in the stream and the dump, and
  the same steps in two runs. The stand-in answers `$X` with `error:79` until a soft reset and then unlocks, so that the
  default suite sees the unlock and the release. A limits-override input would be a later spec (a new input kind, so the
  customer's call).
- **Steps after a hard limit.** The limit ISR of the simulator set the alarm first and called `mc_reset()` second, and
  `mc_reset()` stops the steppers only while the state is still a motion state; when the grbl thread took the alarm in
  between, the stepper ran on for a host-dependent number of steps (0 to 10 after the press). The tap now stops the steppers
  in the ISR itself (`st_go_idle()`), as on a microcontroller, where the handler cannot be interrupted by the main loop.
- **Homed after a failed cycle.** "Axes of the last successful `H`" is the rule everywhere: the core's snapshot, the folded
  stream, the dump and the Homed row keep the last successful cycle; a failed `$H` does not clear it (the Alarm line
  says it failed).
- **Z marker tick.** The three home switches of a catalog machine lie within a millimetre of the front left top corner, so
  ticks that all point out of the box drew them on one another. X ticks point out of the front, Y ticks out of the left
  face and Z ticks upward (along the edge); the markers stay on the edges the ux-notes name.
- **Idle marks in a homing cycle.** The tap writes `I 1` when the steppers stop in a homing cycle (not at the next SysTick),
  so every debounce delay lies inside an open group and the rebased ticks no longer depend on the host. It also evaluates
  the limit thresholds at power-on, so a switch pressed at step count 0 is active in the firmware from the start (`N`
  at tick 0), as the core's `HomingRun` already assumes.

Dated notes (2026-12-21, lead-proposal, second review round of part A1; Proposal, vetoable at the demo):

- **What grblHAL answers after a hard limit (the spec's verify rule for criterion 8, recorded).** Measured on the built
  simulator with `limits-hard.toml`, 3 runs of the same sequence and 5 more with 50 ms after the reset, all the same:
  `$H` ok; `G0 X-5` answers `ok`, then `ALARM:1`; `?` shows `<Alarm|MPos:-1.000,...|Pn:X>`; `$X` answers `ok` (some runs and
  hosts `error:79`, the lead's earlier measurement; the c08 test accepts both) and the state stays `Alarm` with `Pn:X`;
  `G91 G0 X2` then answers `ok` and does nothing (no step, MPos stays -1.000). After `0x18` the state is still `Alarm` (banner,
  `Pn:X`), `$X` answers `ok` and the state is `Idle`, and `G91 G0 X2` moves X to 1.000 (state `Run`, then `Idle` with no `X`
  in `Pn:`). So the criterion's second half holds on the pinned core with one soft reset between the press and `$X`. The
  earlier note above ("after a soft reset ... depending on host timing") was not reproduced in these 8 runs; the c08 test now
  runs the whole chain on the built simulator and compares both runs step for step including the back-off. The spec text of
  criterion 8 (and 29) still says `$X` is ok; changing it to "after a soft reset" is the customer's call (acceptance criteria).
- **The broker steals no status report.** A homing cycle answers no status request until it ends and then writes one report for
  all that came meanwhile; the broker's own full-report query (`0x87`, every 500 ms of quiet) took that line for itself and
  the sender's `?` waited for ever (the nightly c27 under load). The broker now hands the line to the sender too when it asked.


Dated notes (2026-12-21, lead-proposal, third review round of part A1; Proposal, vetoable at the demo):

- **Criterion 8 and 29 read "after a soft reset" (taken by the lead as a dated note on both criteria, 2026-12-21: it is the firmware's behaviour, not a choice).** The spec text still says `$X` is
  `ok` and then `G91 G0 X2` backs off; the pinned grblHAL answers that first `$X` with `ok` but stays in `Alarm` with `Pn:X`
  (a hard limit is a critical event), and the back-off moves only after a soft reset (`0x18`) and a second `$X`. This is a
  fact of the firmware, not a defect of the simulator, so the tests keep the soft reset and the spec text is wrong as
  written. Proposed wording for both criteria: "... `Pn:` shows `X`; `$X` is answered `ok` and the alarm stays; after a soft
  reset (`0x18`) a second `$X` is answered `ok` and `G91 G0 X2` moves X to 1.000 and `Pn:` no longer shows `X`"; in
  criterion 29 "after the second `$X` `Firmware` `idle`". The first `$X` is answered `[MSG:Reset to continue]` and
  `error:79` or `ok` depending on timing (lead's run of c29, 2026-12-21: `error:79`), so the tests accept both.

Dated notes (2026-12-22, implementer, part A2; the customer's answer to Frage 7d31 (2026-12-21) is B with a limit alarm; Proposal for the details):

- **Shut-off switch: the motors lose their power, nothing else.** ADR [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md)
  has the dated note: the tap writes `O` at the step that presses a shut-off switch and then drops every step (no `S` event,
  no count), the controller stays on and connected, the switch is also on the axis's limit input so the firmware raises its
  hard limit alarm itself (`$21=1`), and the motors stay off until the run is stopped and started again. The earlier note
  "a shut-off switch ends the firmware process rather than faking an alarm" (2026-12-21) is replaced: the alarm is not faked, it
  is the firmware's own, and the process lives on. ADR aafb is kept: real firmware or nothing.
- **Why "until Stop and Start".** A real machine's motors come back when the switch is released, but the operator moves the
  gantry off it by hand, which the simulator cannot do and the app may not (Out: pressing inputs from the app). Starting the
  run again is the existing way to put the machine at its `start` with the controller reset, as for a lost connection; the
  line under the chip says so.
- **One end, one switch.** A limit switch and a shut-off switch may not sit at the same end of an axis: the stream's `Switch`
  message names an axis and an end, and the app lights the markers by it. A machine that needs both at one end can put them
  in the switch zone on either side; it has not been asked for.
- **A shut-off switch has no contact field.** It shares the axis's limit input and so its contact (`limit_contact`), which
  needs a `limit_min` or `limit_max` on the axis to be written in the `limit` lines.
- **Format 16, header 2.** `machsim-inputs 2` only when a `stop` line is there (the fixtures of A1 keep `machsim-inputs 1`);
  `FORMAT_VERSION` 16: `MachineInfo.switches[].kind` and `contact`, `PowerCut`. The VF1's firmware settings live in the
  scenario `config/scenarios/vf1-file-sender.toml` (a machine file carries no settings), including `$21=1`.

Dated notes (2026-12-22, lead-proposal, review round of part A2; Proposal, vetoable at the demo):

- **A shut-off switch pressed at power-on.** The power model says a pressed shut-off switch means the motors have no power, so
  it holds at step 0 too: the tap checks the shut-off rules after the limit levels at power-on and writes `O` at tick 0, before
  any step; the core reports `PowerCut` at the start position and `machsim-ctl run` ends non-zero with the switch named. The
  loader still accepts a `start` on or beyond a shut-off switch (inside the switch zone), as before. Spec text unchanged
  (it is silent); the test is `c37_a_machine_that_powers_on_on_its_shut_off_switch_has_no_motor_power`.
- **A laser machine file with Z switches.** Spec line "Lasers": Z is never homed. A laser file may carry `limit_*` or `stop_*`
  keys on its `[axis.z]`; they are part of the model (inputs file, `Switch` messages), and with the laser's cycle lines (`$44=3`)
  no homing cycle looks for them, so `$H` homes X and Y, moves no Z step and raises no `homing_without_switch`. Not an error of the
  spec, only unstated; the test is `c39_a_laser_file_with_a_z_switch_homes_x_and_y_and_never_moves_z`.
- **A limit and a shut-off switch at one end of an axis** stay refused (the implementer's Proposal above; the spec's keys do not
  forbid it, the `Switch` message and the markers do). The refusal is tested at load in `machsim-core` (`c36_bad_shut_off_keys_...`:
  `limit_max = 300` with `stop_max = 301`, and the low end); the shut-off-while-homing edge in `machsim-ctl` runs on a copy
  without the Y home switch because both cannot be on one end. Nothing is added: the combination cannot be built.
- **The limit edge follows `$5` at every settings change** (see ADR f8dh's note of today): a `$5` after `$21` with no reset between
  them alarms as the other order does.

Dated notes (2026-12-25, lead-proposal, part B built; each reversible in one PR):

- **No new ADR.** [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md) decided the input pins in the tap (decision 4, the e-stop
  mapping, and 6, the pipe command); kthx part D built the pipe and the fault points the inputs ride on. f8dh and [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md)
  get a dated note each.
- **The inputs file has no `input` line.** f8dh 3 had an `input <pin> <on|off> [<ticks>]` action on `at` lines. Part D made the broker the one that
  applies a fault at a fault point (`F <n>`, the tap's marker line in the byte stream, `continue`), so an input fault is one more kind the broker
  applies there: it sends the pipe command `input <pin> <on|off>` (and `timer <n> <ticks>` for a `duration`, and `input <pin> <off|on>` at the timer's own
  fault point) before `continue`. The file only gets the header `machsim-inputs 4` (so the tap knows it presses inputs); the `at` lines are the ones of part D.
- **The pipe command has two forms.** `input <pin> <on|off>` sets the pin now (the clock stands at a fault point, or the broker switches back after a
  duration); `input <pin> <on|off> <n>` is for a fault at a line: the tap waits until the firmware is at rest (the idle mark `I 1` is written, nothing is
  planned or stepping, no real-time flag pending), writes `F <n>` (so the dump has time and position), sets the pin, waits until the interrupt has run
  and the grbl thread has passed its main loop a few times, and answers `pressed` in the byte stream (see the note of 2026-12-25 below: not `ack`). The broker holds the sender's line like it holds one
  behind its own soft reset (`Wait`, the bytes behind it kept), sends the command only when every line before it is answered (otherwise "at rest" would be
  true before the firmware has read them), and lets the line go on when the `pressed` came (a welcome line of a reset input does not end that wait).
- **The clock stays stopped until the firmware has taken the input** (`fault_input_settle`, like `fault_reset` of part D): after `continue` the tap runs the
  pending pin change interrupt itself (`mcu_gpio_service`), and the grbl thread's next 20 passes, before the simulated clock goes on. Without it the
  alarm's, the spindle's and the coolant's lines of an e-stop were stamped with whatever tick the host's grbl thread reached (a few ms of machine time apart
  in two runs); with it they stand on the tick of the stop. The control interrupt is also the barrier of ADR f8dh 1 for these inputs
  (`mcu_input_changed` from `Control_IRQHandler`): the stepper waits for the grbl thread to take a door, a hold or a cycle start before its next step.
- **Idle marks and states in a scripted run** (the `R` lines of every state change are header 4 only, so that every other run keeps them out of its event file; since issue 135 the idle
  mark is not: in every run a machine that waits in a hold, behind its door, in an alarm or an e-stop, in an `M0` or in a probe alarm waiting for `$X`, is idle for the tap, as it
  is in a tool change, so that the sender's wait is never part of the rebased time); `I 1` is also written when the steppers stop at the end of a hold's
  or a door's deceleration (like in a homing cycle), so the spindle and coolant lines the core writes then lie in an idle stretch and the rebase puts them
  on the tick of the last step. Every state change is an `R` line in such a run (`run`, `hold`, `door`, `alarm`, `idle`): the firmware's own sequence, in which
  a resume after a door is `idle`, `run`, `idle`, `run` in one tick. Other runs keep the stretch from a homing cycle or an alarm to idle.
- **`$484`.** The e-stop capability makes the core register its setting `$484` (unlock required after e-stop, default 1): the built firmware's `$$`
  lists one more line, and the dump fixture of kthx criterion 8 (`tests/fixtures/dump-3axis.json`) has it. The stand-in does not list it.
- **The e-stop mapping** is f8dh 4 as written: the simulator's pin bit 4 (it was `block_delete` in the core's signal word) is `control_signals_t.e_stop`, the
  pin is in `CONTROL_MASK`, `hal.signals_cap.e_stop` is set. The firmware's option list gains `ES`; no recorded transcript of the firmware contains it.
- **A `duration` is on the firmware's own clock**, not the run clock: a held machine makes no step and the run clock does not advance. The tap's timer of kthx
  part D (`timer <n> <ticks>`: exactly `ticks` after the fault point just reached, also while the core is idle) is what sets the pin back.
- **Machine-less fixtures.** Criteria 16 to 21 run on the built-in machine; the limits router starts at X 150, inside the range of the position triggers.
- **Properties kept.** The tap's whole-line flushes, the 20 ms step flush, the 10 ms stepper pace and the held-line rule are untouched; `busy()` and the state
  lines only differ in a scripted run; `limit_update` writes the same `N` lines as before when no control pin is active.
- **Review corrections (2026-12-25, lead-proposal, after the tester and review findings of part B; each reversible in one PR).**
  - **The answer to a held `input` line is `pressed`, not `ack`.** The tap answers `arm`, `sync` at once from the command thread, but the press only when
    the machine is at rest, on a thread of its own. Counting `ack`s let the `ack` of a later `arm` (a `delay` fault with a `time` or `position` trigger sent
    meanwhile) pass for the press: the line was released while the machine still moved and the door opened one line late. The tap now writes
    `<SOH>machsim-tap pressed`; the broker takes only that line (and only after it sent the command) as the answer, and the press no longer counts in `acks`.
  - **A `duration` of a press at a line is timed by the tap at the press.** The command is `input <pin> <on|off> <n> [<ticks>]`; the tap sets the timer of fault
    `n` while the clock still stands at the press (as `timer <n> <ticks>` does at a fault point), so the release is exactly `ticks` after the `F` line whatever the
    host does meanwhile (at `--speed 0` the clock used to run on for a host-dependent number of ticks before a separate `timer` command arrived). The broker
    registers the switch back when it sends the command.
  - **`~` and a soft reset end the wait behind a door only when the door input is off.** grblHAL ignores a cycle start while the door is ajar and is behind
    the door again after a reset with it open; the broker used to forget the wait at the first `~`, so a later line-triggered `input` that would close the
    door was never sent. `Points::door_open` follows the door input (set at a press, a fault point and the switch back).
  - **A door during a jog (observation, not a criterion).** The firmware stops the jog at the door (decelerates, the position stands) and stays in state `Jog`:
    no `Door` state in the `R` events, and it does not resume without `~`. That is the built firmware's answer and the simulator reports it as it is; the
    tap does not change states the firmware does not change. `edge_door_opens_during_a_jog_and_nothing_alarms` records it and stays as it is.
  - **`~` is a barrier like an input.** At `--speed 1` two runs of criterion 16 differed in the steps right after the resume (the stepper ran on a block the
    grbl thread was still preparing). The tap's stepper now waits for two heartbeats of the grbl thread after it delivers `~`, as it does after an input level
    changes (`mcu_input_changed`, f8dh 1).
  - **The dump's `inputs` is left out when no input changed** (spec anjs part A1, `docs/config-formats.md`); the tester's edge test expected an empty list and
    is corrected. `inputs[].active` lists the control inputs in the order `Pn:` prints them (R H S D E); `PinMask::pins` yields that order and the two
    `Pin::ALL`-order assertions of the tester's tests are corrected.
  - **Module sizes (CLAUDE.md section 5).** `Pin` and `PinMask` moved from `fault.rs` to their own module `pin.rs` (the `N` event no longer depends on the fault
    script); the `input` fault at a line is `broker/press.rs`; the faults applied at a line's first byte are `broker/line_fault.rs`. `points.rs`, `wire.rs` and
    `fault.rs` are under 500 lines before their tests again and no function is over 60 lines.
- **Criterion 17 at `--speed 1` after the resume (2026-12-25, lead-proposal, second review round of part B; Proposal, vetoable at the demo).** Two heartbeats were
  not enough for `~`: under four busy loops the second step after the cycle start moved by about 27 ms in 3 of 5 runs, because the stepper took a second segment
  before the grbl thread had re-planned the held block and filled the segment buffer. The tap's barrier for `~` (`mcu_cycle_start_taken`) now waits for 20 passes
  of the grbl thread and until the cycle start is executed (`sys.rt_exec_state` empty), and is let go after the same 200 ms of real time. With it
  `c17_whole_run_is_the_same_at_real_speed` passed 10 of 10 runs under four busy loops. The note of the spec's "Criteria 17, 20 and 21: what is the same in every
  run" (the first steps after a cycle start may differ by a fraction of a millisecond) stays true for a sender's own `!` and `~` at other moments; it is no longer
  needed for the built simulator's door resume at the tested speeds, and the built-simulator tests keep comparing the way they do.

## Note 2026-12-26: lead's check at the end of part B

Found under load after the last fix round and fixed at the cause (commits `cc22505`, `16b82f5`, `94f2241`):

- A `?` in the same read as a line that waits for an input press was kept back with the line; realtime bytes now pass at once.
- A start press that came in the pass that ended a hold's deceleration was ignored by the firmware; a press now waits for
  the end of the hold and for the `R` line of the state it finds.
- An input at a line could overtake a realtime byte the sender had sent before that line and that still waited in the
  connection; the tap applies the input only when the firmware has taken every earlier byte. The stand-in does the same.

Not explained, recorded in issue #118: one run of the stand-in test of criterion 21 that hit the 90 s limit and one
stand-in run of spec 95sn's c17 with no first reply, each once inside a full parallel run and never alone. The CPU
criteria (24 here, 35 of kthx) are measured on a quiet host; beside other tests they vary by more than their bound.
