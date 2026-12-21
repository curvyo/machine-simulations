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
