# ADRs for "Test harness: scenario file, state dump, fault script and reset"

- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md) (new, Proposed): the scenario references a job; faults
  act in the broker; time and position triggers and delays are fault points with a freeze handshake in the tap; the inputs
  file `machsim-inputs 1`; the `A` and `F` events; the dump `machsim-dump` 1; the control socket. This spec builds all of it.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): the firmware stays a separate process; the tap
  patch stays one file and grows by the `A` event (Part A) and the fault points (Part D). Proposed; Frage yw06 A.
- [neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md): option B (rules evaluated in the tap on its own step
  counter) is reused for time and position triggers; the rule file becomes the inputs file, its probe lines unchanged.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): scenarios are a further TOML kind with `format_version`,
  like jobs (spec hzak); they live wherever the caller keeps them (`--scenario <path>`), jobs stay in `config/jobs/`.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): pure in `machsim-core`: scenario parsing and validation, the fault
  schedule and the line-fault state machine, the inputs-file writer, parsing `?`, `$$`, `$#`, `$G` replies, building the
  dump; in `machsim-firmware-io`: the broker's fault actions, the event-file tail (moved from `machsim-server/src/live.rs`),
  the command pipe, reset of the simulator behind the broker; in `machsim-ctl`: flags, the control socket and its two
  client commands. `machsim-firmware-io` gains `machsim-core` as a normal dependency. No new crate.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): the patch is ours and applied at build time; nothing is linked.

Dated notes (2026-12-13, architect, Proposal; each reversible in one PR):

- **Why the line count runs across reconnects.** A connector test that drops the cable at line 2 and reconnects means
  "line 3" for the next line it sends; a count per connection would make every fault after a drop renumber. A reset (Part C)
  restarts the count, a sender's 0x18 does not (it is the firmware's reset, not the harness's).
- **Why no injected `ok` on `error`.** An `error` fault does not forward the line, so the firmware's settings stay as an
  `error:3` from the firmware would leave them; forwarding the line and replacing its `ok` would make the dump and the
  sender disagree on what the firmware did. One behaviour, no option.
- **Garble only on `ok`/`error` lines.** Status reports change with every poll, so a garbled `?` reply could not be matched
  between two runs; the reply to a line is the one a connector test reasons about.
- **Mid-run dumps hold one sender line.** The broker sends its `?`, `$$`, `$#`, `$G` only when the owner has no line
  outstanding and holds the owner's next line until the four replies are in; at most four round trips of delay for the
  sender, no interleaving. In `Run`, `Jog`, `Hold`, `Homing`, `Tool` and `Door` only `?` is sent (grblHAL may answer the
  others with `error:8` there; verify), so the settings carry `stale`.
- **The run clock for triggers, the firmware's raw clock for delays.** A trigger time a test writes is the time it later
  reads in the dump and the rebased stream; that clock does not run inside idle gaps, so the tap fires at the first busy tick
  after it. A delay must also run while the firmware is idle (the reply to a `$` write), so it counts raw ticks, which at
  `--speed 0` pass in host time; its length in firmware time is still exact.
- **Rebasing is the reference.** The tap's run clock mirrors `rebase_idle`; Part D adds test vectors that run both on the
  same marker sequences, so the two cannot drift apart.
- **Reset restarts the process.** grblHAL keeps settings, offsets and the tool in `EEPROM.DAT`; a fresh run directory is the
  only reset that restores exactly the scenario's start (the same reason hzak gives for a fresh directory per Start).
- **The welcome line after a reset reaches the sender.** That is what a sender sees after a real reset; the broker does not
  hide it, so a connector's reconnect logic is tested as on a machine.
