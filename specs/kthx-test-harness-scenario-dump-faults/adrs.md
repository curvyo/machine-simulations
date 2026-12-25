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

Dated notes (2026-12-14, lead proposal, from the tester and review findings of part A; each reversible in one PR):

- **Criterion 9 and `time_ns`.** The spec says the time of the last event; the build gives the time of the last step (plan.md
  Deviations). The tap stamps the spindle, coolant and tool events at a program's end with the clock of the thread that
  raises them, so "the last event" differs by some microseconds between runs and two end dumps would not be byte-identical
  (criterion 11). Criterion 9 reads: "`steps`, `position` and `time_ns` equal what `machsim-core` computes from the rebased
  event file: the time of the last step, or of the last event when the machine never stepped". The spec's `time_ns` row and criterion 9
  carry the same wording now.
- **Column of an element in a scenario error.** An error naming an array element points at the element's first character
  (`settings = [5]`: column 13), not at the array's `[`; the line is the element's own line. Every message is one line: a
  line break in the quoted text is shown as `\n`.
- **Control socket path.** A path of 108 bytes or more (the size of `sun_path`) is refused at the start, in the same check
  as an existing path, before any firmware or listener starts.
- **Dumps one at a time.** Two requests (the control socket and the end dump) are served one after the other; the broker
  holds one query at a time. A sender's own 0x18 forgets the lines it had outstanding (the firmware drops them unanswered).
  Lines a sender wrote during a dump's hold reach the firmware when the hold ends, even if the sender left meanwhile.
- **Units in the core's dump API.** `run_time` returns `Ns`, `Reads.read_at_ns` is `Option<Ns>`, positions of `?` and `$#` are
  `Mm` (in the unit the firmware reports in: inches with `$13=1`, not converted). Feed and speed are `FeedRate` and
  `SpindleSpeed` newtypes (2026-12-14, replaces "stay `f64`": CLAUDE.md section 5 has no exception for them); the dump's
  JSON is unchanged (a newtype serialises as its number).
- **`--exit-when-idle` with an open client** waits until the client has disconnected (yq50 criterion 9 says "after the
  client finished"); a test closes its client first.
- **Criterion 10 and optional status fields.** The bytes the sender gets are the same except that a status line the firmware
  reports on its own (the spike sends no `?`) may carry other optional fields (`H:`, `WCO:`, `Ov:`, `A:`): grblHAL sends them every few reports and
  the dump's own `0x87` is a report in that count. This cannot be hidden without changing the firmware; the criterion reads
  "the same bytes, status lines compared up to `|FS:`". The harness has no way to avoid it short of a tap patch that
  restores the counter, which is not worth a patch.
- **Criterion 3's reply.** The built grblHAL answers `$9999=1` with `error:53`, not `error:3`; criterion 3 says so now. The
  `error:3` in the Part B and C criteria is the fault script's own `code`, not a reply of the firmware.
- **Criterion 10, correction (2026-12-14, lead proposal).** The note above said the sender asked for the status itself; it
  does not. In the compared runs (sender line 34, `<Idle|MPos:30.000,20.000,5.000|Bf:100,1023|FS:0,0|A:|...|T:2>`) the only
  difference was the `|H:0` field, present only in the run without a dump, which is the counter effect described. The
  "up to `|FS:`" wording stays; the reason is the report counter, not a sender query.
- **Criterion 11 was flaky under load (2026-12-14); fixed in issue 68, see the note after this one.** `c11_two_runs_one_under_seven_busy_loops_...`
  failed in about 1 of 12 runs with the dumps differing only in `time_ns` (steps, state and settings equal): from one step on, the
  later step times are shifted by a constant (456 ticks, 28.5 us in one reproduction). The raw event files show single step
  intervals that differ by a few ticks to a few hundred ticks at a block boundary (first at the step before `L 10`, in a ramp), then the
  rebased time base carries the shift on. Likely cause (not proven): the segment buffer and the planner's look-ahead depend on when the
  grbl thread runs relative to the simulator thread (`st_prep_buffer`, the next block arriving in the planner), which the stepper hold in
  `mcu.c` (`stepper_may_fire`) only bounds for "a segment exists", not for "the planner holds the same blocks". A root-cause fix is a
  lock-step between the simulator and the grbl thread in `firmware/grblhal-sim`, which is a larger change than this story and needs the
  customer's scope decision. The test is correct and stays unchanged; until the lock-step exists a red c11 under load is this debt, not a
  new regression. Reproduction: run the spike dump (`--scenario tests/fixtures/scenarios/settings.toml --gcode
  tests/fixtures/grblhal-3axis.nc --speed 0 --dump ...`) 12 times under 7 busy loops and compare.
- **Criterion 11, cause and fix (issue 68, 2026-12-16).** Reproduced 4 times in 28 runs of the built-simulator test (the
  test's own seven busy loops), the dumps differing only in `time_ns` and the times that follow it. The raw event files differed in
  three step intervals (5, 283 and 168 ticks) at the end of the ramp of the block before `L 10`, nowhere else. That is the
  planner's recalculation of the block that is executing when the next block is added, and it moves with the step the machine is
  at when the line reaches the planner. The line reached it at a machine time that depended on the host: after the clock's wait
  for the sender's next byte (issue 63) the line is delivered one byte per grbl pass, and the stepper was allowed 1 ms of machine
  time per pass the simulator saw, so the machine ran on while the grbl thread was slow to read, parse and plan the line. The fix is
  in `mcu.c` and `simulator.c` of the patch: from the moment the connection has bytes of a line until the grbl thread has run
  twice after its end, the stepper waits (a full planner lets it go, and 200 ms of real time at most); the waiting ticks are
  left out of the event ticks like the other stepper holds. The wait for the next byte is 300 ms instead of 100. Result: the
  same test 60 times in a row without a difference (0 of 60, against 4 of 28), and the runs take about twice as long
  (9 s against 4 s for the two runs of the test).
- **Criterion 10, cause and fix (issue 89, 2026-12-22).** The nightly c10 on the built simulator got no reply for 20 s twice in
  about 80 runs. No reply line was lost: the `ok` of `M5` (it waits for the move before it) came when the move ended, and on a
  host with no free core the move took 20 s and more of real time. The stepper may run 1 ms of machine time per pass of the grbl
  thread (`STEPPER_PACE_TICKS`), and every pass hands the CPU to the simulator thread and back; with eight busy loops each
  hand-over waited for the time slices of the loops, a move of 0.6 s of machine time took 10.7 s (0.02 s on a quiet host). The pace
  is now 10 ms (a segment is about 10 ms and the buffer holds several, so the stepper still cannot run dry): the same move takes
  0.1 to 0.5 s under the eight loops. The held line of issue 68 still keeps the stepper back from the first byte of a line until
  it is planned, so the machine time at which a line reaches the planner is unchanged.

Dated notes (2026-12-25, lead proposal, building parts B and C against today's main; each reversible in one PR):

- **The scenario format grew.** Spec 2vw2 part C added `machine`, `tools`, `material`, `controller`, `speed`, `config`, a source (`program`,
  `recording` or `[sender]`) and `machsim-server --scenario`. The sentence "a `[[fault]]` table in a scenario is an unknown key until
  part B" of part A's plan no longer holds: `machsim-ctl` reads the table (`Scenario.faults`), and `machsim-server` refuses it with
  "faults are for machsim-ctl run" (that clause of 2vw2 criterion 35 was already built by `parse_server_scenario`; 2vw2's dated note is
  updated). A key that belongs to part D (`time`, `position`, `delay`) or to spec anjs (`input`) is an error that names the spec that
  adds it; any other unknown key in a fault table is `unknown key`.
- **The broker was split** (`machsim-firmware-io/src/broker/{mod,state,wire}.rs`, sender ports in `ports.rs`); where the spec says "the
  broker's fault actions" the fault stage is `broker/wire.rs`, and the pure parts (the fault, the schedule, the garble function, the
  report) are `machsim-core::fault` as ADR 0nvx wants.
- **The inputs file is `machsim-inputs 1`/`2` (spec anjs).** Part D adds `gap` and `at` lines to what anjs built and bumps the
  header; nothing of it is in this build, and criterion 34's fixture starts with the number that is current when part D is built.
- **The sender ports are the `Ports` value** (spec 2vw2): a `drop` on a pty makes `Ports` hold a new slave path
  (`Ports::pty()` returns it by value, `Ports::on_pty_reopened` tells whoever listens, `machsim-ctl` prints `pty <path>` again
  and the dump's `transport.pty` follows).
- **A peer that writes without owning the port gets `[MSG:busy: another sender is connected]` and is disconnected** (issue 112). Criterion
  16's "a new client connects, owns the machine" holds because the dropped connection is the owner's: it leaves, and the next
  sender that writes owns the machine. A test that connects the new client before the drop must not write with it before.
- **grblHAL repeats the last error until a `$` line** (docs/guides/testing-a-sender.md, issue 78). An injected `error` never reaches
  the firmware, so the next line gets its normal answer; a repeated error is the firmware's. The dump tells them apart: an injected
  one is a `faults` entry with `effect` `"injected"` and `detail.replied`, and `lines.forwarded` stays below `lines.started`; a
  repeated one is in no fault and `forwarded` equals `started`. Frage j8t0 takes its default A: no alarm text is injected.
- **The event file may be cut short** (`event_file_cut`, issue 112). A reset writes the ended run's dump while the old firmware still
  runs and stops it afterwards, so that dump is read as a request is; only the end dump of a run that had to be killed carries the warning.
- **`machsim-ctl` waits for a moving job** (`wait_idle_while_moving`). A reset does the same before its dump: a move that is still on
  completes (criterion 28), and a firmware that is not idle after the stop timeout is killed.
- **A sender polls with the bare `?`** and "after `ok` a move may not have started": the tests of this part send `?` alone, and wait
  for the end position before they reset or compare positions.
- **The stream `format_version` stays 18**: no stream message changes in parts B and C.
- **The welcome line after a reset** is the firmware's own: the broker sends its own soft reset behind the setup lines and waits for
  the line (`GrblHAL 1.1f ['$' or '$HELP' for help]` on the built firmware, verified 2026-12-25); the stand-in prints the same
  line on every 0x18 now (it printed it after a critical alarm only).
- **Criterion 20 and `ALARM:3` (verified 2026-12-25 on the built firmware).** The harness sends the soft reset; whether the firmware then
  raises `ALARM:3` is the firmware's own and depended on the moment in the runs of this build: with the move stepping (`<Run|`,
  `MPos` above 0) the built grblHAL printed the welcome line and went `Idle` (no `A 3`) in 9 of 10 runs, and raised `ALARM:3` in the
  one that ran next to other tests. The criterion's "then the firmware raises `ALARM:3`" cannot be asserted from the harness, so the
  built-simulator test asserts what is the harness's (the welcome line, line 5 forwarded after it and answered, the fault's `effect`
  `"firmware"` and `line` 5, `lines.started` 5) and, when the dump has an alarm, that its code is 3. The stand-in test checks the order
  of the bytes the firmware gets (the line before, `0x18`, line 5). Reading for the customer: the demo of a reset fault in motion shows
  whichever the firmware did, as the dump records it.
- **The refusal line keeps the tool prefix (lead proposal, 2026-12-24).** Criteria 2 and 21 write the line as
  `<file>:<line>:<column>: <message>`; the line `machsim-ctl` prints is `machsim-ctl: <file>:<line>:<column>: <message>`, as for every
  other error of the command (plan.md; the Part A tests and `acceptance_kthx_bc` read it so). The spec means the line after the
  prefix; the tester's `c21_the_refusal_line_starts_with_the_file_as_the_spec_writes_it` strips the prefix. The answer of
  `reset` (`{"error": ...}`) carries the bare `<file>:<line>:<column>: <message>`, and the client of `machsim-ctl reset` adds the prefix.
- **A scenario file name on the control socket (lead proposal, 2026-12-24).** The control protocol is one command per line, so
  `machsim-ctl reset --scenario <file>` refuses a name with a line break, a name with a blank at either end and a name that is not text
  (it would be another file after the trip) before it connects.

Dated notes (2026-12-25, lead proposal, building part D against today's main; each reversible in one PR). They record where the text of
2026-12-13 (the spec, ADR kjrm decisions 3 to 5) no longer fits what is built; the older text is not followed where they differ:

- **The inputs file is anjs's, and part D gives it header 3.** `machsim-inputs 1` (probe and `limit` lines) and `2` (`stop` lines) exist since spec
  anjs, written by `machsim_core::probe::Rules::text`; part D keeps every line of them and adds `gap <ticks>` and `at <n> time <ticks>` /
  `at <n> box <x0> <y0> <z0> <x1> <y1> <z1>`, written by `machsim_core::points::inputs_text`, which is the only writer of the new header
  `machsim-inputs 3`. A run without a fault that needs the tap (a `time` or `position` trigger, or kind `delay`) gets the file it got before, byte for
  byte, and an event file without `F`. The tap reads headers 1, 2 and 3 and `machsim-probe 1`; a reload of the file (a tool change) keeps the state
  of the fault points. Criterion 34's fixture is `tests/fixtures/inputs/points.txt` (header 3, the probe lines, `gap`, the `at` lines).
- **No event tail in the broker; the tap tells it in the byte stream.** ADR kjrm 4 has the broker read the event file for `F` and for the acknowledgement
  of every command. The event file is read late (the file is written in 20 ms batches in a paced run, and any reader polls), and a fault
  point must be ordered against the replies the firmware wrote before and after it ("the next `ok`" must be the same reply in every run). So the tap
  writes `F <n>` to the event file as before (the dump reads time and position from it) and then one line into the byte stream it writes to
  the broker, `<SOH>machsim-tap fault <n>` (a line that starts with the control byte 0x01), which the broker never forwards; replies written before it come before it. The two commands that
  need an answer (`sync`, `arm`) are answered `<SOH>machsim-tap ack` in the same stream. The other commands have no answer: the tap is stopped
  when they come, and the pipe is in order.
- **The command pipe is the simulator's stdin** (ADR kjrm 4), only with header 3: the keyboard keys of the console are off then. Commands:
  `continue`; `reset` (a soft reset, below); `sync` (the reply counter starts at 0); `arm <n> <seq>` (a fault point after the `seq`th reply line the firmware
  writes); `timer <n> <ticks>` (a fault point that many ticks after the one just reached). When the pipe closes the simulator ends (criterion 35,
  also for `SIGKILL` of `machsim-ctl`). `machsim-firmware-io` opens the pipe when the inputs file text starts with `machsim-inputs 3`; `Config` has no new field.
- **A `time` trigger fires at the first step at or after T** (spec: "the first tick at or after T at which the firmware is not idle"). The run
  clock has no value between two steps: the rebased stream puts every event in an idle group on the tick of the event before it, and a dwell's
  length is added to the next step. So the fault point is evaluated after every step, with the run time that step has in the rebased file; `F`
  stands on that step's tick, after its `S` line. A `position` trigger is evaluated after the same step. The run clock (`rc_idle`, `rc_step`
  in the patch) does the arithmetic of `rebase_idle` on the lines as they are written; `machsim-firmware-io/src/rebase.rs` has the test
  vectors that run both on the same marker sequences, and criterion 30's test checks the C code on the built simulator.
- **The stop is between two ticks of the simulator loop, never inside an interrupt** (`sim_tap_attend`): a fault point in the stepper
  interrupt is only recorded (F line, pending list). The grbl thread sleeps instead of yielding while the clock is stopped (CPU, criterion 35),
  and the time spent stopped is left out of the loop's pace.
- **`reset` at a fault point is delivered by the tap, not sent over the socket.** The broker sends `reset` and `continue`; the tap hands 0x18 to the UART
  interrupt at the tick the clock stands at and keeps the clock stopped until the grbl thread has handled it (twenty heartbeats, nothing left to execute,
  not moving), so that `M`, `C`, `R alarm` and `A 3` that the reset makes the firmware write all stand on the tick of the stop. With the byte
  sent over the socket (tried first) the byte slot and the grbl thread's heartbeat decided where the clock was when the firmware handled it, and the
  tick of `A 3` differed by up to 0.3 s of machine time between two runs. The firmware's own reaction is still the firmware's: its welcome line
  and `ALARM:3` reach the sender as on a machine, and what the firmware does when a soft reset finds it not moving is as in part B.
- **A `delay` counts replies, not lines.** The tap counts the reply lines (`ok`, `error`) it writes since `sync`; the broker counts the same
  from the firmware's output. A delay on a line arms the tap, before the line end goes upstream, for reply number `replies read + replies owed + 1`
  (`arm <n> <seq>`, answered `ack`); a delay at a time or position arms for the next reply. The tap stops after that reply (F `n`), the broker holds
  the reply and everything behind it, sends `timer <n> <ticks>` and `continue`; the timer's F is stamped exactly `ticks` after the first (a timer
  is due on the firmware's own clock, which runs while the core is idle, and the simulator loop never jumps over it), the broker releases the held
  bytes and sends `continue`. Several delays at once are held in order. Both `F` lines of a delay carry the fault's index `n`.
- **`F <n>`: `n` is the fault's index in the file** (the default `id` is `fault-<n>`), also for a delay's second line. The scenario reader allows at
  most 256 faults that stop the clock (the tap's table).
- **The dump's fault entries** (`format_version` stays 1): `time_ns` is the rebased run time of the first `F <n>` of the fault, and the new key
  `position` is the machine's position then (mm, three decimals); both only for a fault point that fired. `trigger` is `{ "time": s }` or
  `{ "position": { "x": [lo, hi], ... } }` as written, `detail` of a delay is `{ "delay": s }`.
- **A range outside the travel is checked when the machine is known** (criterion 33): `machsim-ctl`'s plan, with the scenario's place of the
  range (`<file>:<line>:<column>: ...`); `lo` above `hi`, a non-number and a missing range are the scenario reader's. A `position` on an axis
  the machine does not have is outside its travel.
- **The stand-in** (`tests/stand-in/grblhal_stand_in.py`) keeps the same rules for the gate: the run clock, the stop at a fault point, the pipe. It
  answers a move before its steps when the run has fault points (as the firmware does), runs a delay's timer out at once, and ends when the pipe
  closes. What it cannot show (the grbl thread, the paced clock) is in the `#[ignore]`d tests on the built simulator.
- **Tests of part B that part D changes:** the two tests that expected "needs part D" for a `time` trigger and for kind `delay` are gone (the
  fixtures are `fault-reset-time.toml` and `fault-delay-line.toml` now); the message of "no trigger" names all three triggers; the list of kinds
  in "is not one of" has `delay`.
- **`docs/playbooks/atlas.md` does not exist** (CLAUDE.md names it for ProjectAtlas); the code was read with the shell.

Dated notes (2026-12-25, lead proposal, from the tester and review findings of part D; each reversible in one PR):

- **The tap's lines start with the control byte 0x01.** The first build wrote `[MSG:machsim-tap fault <n>]`, which a sender can make the
  firmware print itself: grblHAL echoes a G-code comment `(MSG,<text>)` as `[MSG:<text>]`, so a program could forge a fault point or an
  `ack`. grblHAL throws away control characters of what it is sent (also inside comments), so no sender can print a line that begins with
  one, and no line of the firmware begins with one. Lines are `<SOH>machsim-tap fault <n>` and `<SOH>machsim-tap ack`; the stand-in and the
  broker's tests use the same bytes.
- **The `F` lines of a delay at a fault point are three, not two.** A `delay` with a `time` or `position` trigger writes the trigger's `F <n>`
  (criterion 30's "the `F` event"), then the pair of the delay: the stop after the next `ok` or `error` and the timer's, exactly the delay
  apart in the raw event file (criterion 31's pair is the same two lines of a delay at a `line`). The rebased file puts both lines of a delay
  that runs while the firmware is idle on one tick (the rebase puts every event of an idle group on the tick before it), so a test of the
  length reads the raw file. The tester's `edge_trigger_during_a_tool_change_hold_...` and `edge_position_passed_twice_...` expected one
  `F`; they now expect the trigger and the pair, and the pair's length in the raw file.
- **The next reply is the next reply of anyone.** A delay at a time or position arms for `replies read + 1`. When that reply is one of the
  broker's own queries (a dump's `ok`) or one to drop (`swallow`), the clock still stops after it and the timer runs, but the sender is given
  nothing: the reply is not held for it, so no stray `ok` reaches the sender later and the sender's own next reply is not delayed. A reply a
  garble waits for is held already garbled (the fault's detail is written when it is). Two delays armed for the same reply are both taken
  (the tap writes a stop for each, in the order they were armed, and the broker holds the reply until both timers are over).
- **A garble of a fault point is for the very next reply,** also when a garble of a line waits behind other replies of earlier lines
  (`ahead` above 0): it is applied at the first reply, the line's garble at its own.
- **The tap's tables are as large as the points.** The arms and the timers hold 256 entries (`FAULT_ARMS_MAX`, `FAULT_TIMERS_MAX`), the most
  faults the scenario reader allows to stop the clock (a fault arms once and sets one timer), so no `arm` or `timer` is dropped. The bound of
  256 `at` lines is checked on the first load of the inputs file only: a reload (tool change, feed hold) keeps the points.
- **The `ack` of an `arm` sent at a fault point is counted.** The broker sends that `arm` from the thread that reads the firmware's output
  and cannot wait for its `ack` there (the tap is stopped, the pipe is in order, so the `arm` is carried out before the `continue`); it counts
  the `ack` as one to come, so that the next wait (`arm` of a line, `sync`) waits for its own. Bytes that waited behind a reset's welcome line
  are forwarded on a thread of their own for the same reason when one of them carries a delay.
- **Criterion 35 on the stand-in measures the simulator process.** The tester's test summed `machsim-ctl` and its children with the 10 ms
  clock of `utime`, which is more than 5 percent of the 0.09 s a run of the stand-in costs; it reads the simulator's own
  `/proc/<pid>/schedstat` (nanoseconds) now, which is what the criterion says ("the simulator's CPU time"). The stand-in checks fault points once
  per step in the loop instead of calling a function that visits every point. The SIGKILL test makes the stand-in wait at a fault point for
  real (`STAND_IN_FREEZE_PAUSE`: it pauses between its `F` line and its line in the byte stream, the test stops `machsim-ctl` with SIGSTOP
  in that gap, so no `continue` comes) and checks that the simulator is alive and still before it kills `machsim-ctl`.
- **A time trigger fires in a homing cycle** on the stand-in as on the firmware (every step is a fault point's step). The `error` of such a
  fault is for the next line; the failed cycle's `$H` got no `ok` or `error:` (only `ALARM:9`), so a reply injected for the next line waits
  behind that reply (the injected reply of an `error` fault goes after the replies of the lines the firmware still owes, part B); the edge test checks that the fault fired
  and when, not the reply.

- **Lead-proposal note, 2026-12-25 (criterion 35 on the stand-in).** The stand-in's CPU for a run of three 10 mm round trips is 0.04 to 0.06 s,
  mostly the interpreter's start; ten delay faults add a nearly constant 10 to 15 ms (twenty waits for the broker, 0.1 ms of Python each plus the
  wake-ups). That is 9 to 40 percent of such a run, so the criterion's 5 percent cannot be resolved on it; batching the stand-in's event flushes
  did not change it. The test (`machsim-ctl/tests/tester_kthx_d.rs`) now uses 200 mm moves (0.25 s of CPU) with the bound unchanged; the cost of a
  fault point is not changed. The built simulator's measurement (`acceptance_kthx_d.rs`, ignored) is load-sensitive (5.2 percent once beside the
  parallel screenshot tests, 4 of 4 alone green): run it alone, as `docs`/`.config/nextest.toml` say (`--profile nightly`).

## Note 2026-12-25: lead decisions at the end of part D

- A `delay` on a `time` or `position` trigger writes three `F` lines (the fault point, the start of the
  hold and its end). Intended: the two outer lines are what criterion 31 measures.
- Criterion 35 on the stand-in uses 200 mm moves so that 5 percent is above the measurement's noise.
  The bound is unchanged; the test on the built simulator is the one that decides.
- A failed `$H` gets no `ok`; the removed `$$` assertion after it was wrong, not weakened.
- Not covered by a black-box test and left for a later issue if a sender needs it: two delays on one
  reply, a delay meeting a dropped reply, garble with delay on the same reply.
