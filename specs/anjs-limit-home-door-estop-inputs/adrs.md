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
