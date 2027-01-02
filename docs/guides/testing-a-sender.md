# Testing a sender against the simulated grblHAL

Spec [kthx](../../specs/kthx-test-harness-scenario-dump-faults/specification.md), issue 53. A connector test (Curvyo's
or anyone's) starts the simulated grblHAL from one file, talks to it over TCP or a pty as to a machine, and reads its
state as JSON. Nothing needs a sleep: every time in a dump is simulated time. Parts A (scenario, dump, control socket), B
(wire faults at a line), C (`reset`) and D (faults at a simulated time or position, and `delay`) are built.

```text
machsim-ctl run --scenario tests/fixtures/scenarios/settings.toml --events /tmp/e.txt \
    --dump /tmp/end.json --control /tmp/m.sock --tcp 0 --exit-when-idle
tcp 127.0.0.1:41233
control /tmp/m.sock
```

- The scenario file (format: [`docs/config-formats.md`](../config-formats.md#scenario-specs-kthx-and-2vw2)) names a job and the
  `$<n>=<value>` settings. They are sent before the first line is printed, so the first `$$` of the test already shows
  them (`$110=5000.000`).
- `machsim-ctl dump --control /tmp/m.sock` prints the state as one JSON line while the test runs: position, time,
  settings, offsets, tool, alarms, and how many lines the sender has sent. The sender sees nothing of it (its next line waits
  for the answers of the dump's own `?`, `$$`, `$#`, `$G`).
- `--dump <file>` writes the same at the end of the run; two runs of the same test write the same bytes, also under load,
  except `transport`: it names the listening address, so `--tcp 0` (a free port) or `--pty` makes it differ. To compare two
  dumps byte for byte, pin the port (`--tcp 49713`) or leave `transport` out of the comparison.
- An alarm is in the dump only when the firmware raised it (`A <code>` in the event file): a probe without contact gives
  `ALARM:5`, a soft reset in motion `ALARM:3`; the next `?` says `Alarm`.
- The socket is private (mode 0600), `machsim-ctl run` refuses a path that exists and removes it at the end.

What to know: a request waits up to one second for the sender to have no line outstanding, so a sender that streams its
whole program at once (no `ok` handshake) gets `firmware.settings.stale: true` while the machine runs; `$$`, `$#` and `$G`
are read only in `Idle` and `Alarm`. `time_ns` is the time of the last step. Scenarios, `--dump` and `--control` are for
`--controller grblhal` only.

## Provoking the hard cases: faults at a line (spec kthx part B)

A scenario can break the wire on purpose, at a line number. The broker sits between your sender and the real firmware and
changes only what crosses the wire; the firmware itself is never faked. Write `[[fault]]` tables in the scenario
([format](../config-formats.md#faults-fault-spec-kthx-parts-b-and-c)):

```text
[[fault]]  kind = "error"   line = 3  code = 3          the third line gets error:3, the firmware never sees it
[[fault]]  kind = "drop"    line = 5  bytes = 4         `$110` reaches the firmware, then the cable is cut
[[fault]]  kind = "garble"  line = 2  mode = "flip" byte = 0 bit = 0    the reply `ok` arrives as `nk`
[[fault]]  kind = "stuck"   line = 9                    no reply and no forwarding until your sender sends 0x18
[[fault]]  kind = "reset"   line = 11                   the broker sends 0x18 first; the line follows the welcome line
```

- Every line your sender starts is counted, across reconnects (`?`, `!`, `~`, 0x18 and bytes from 0x80 up are not lines;
  blank lines are not counted but a blank line is answered `ok` by the firmware, so poll with a bare `?`, never `?` and a
  line end). A fault fires once.
- Read the result in the dump: `faults` lists every fault in file order with `fired`, the line it fired at, its `effect`
  (`injected`: the firmware never saw it; `firmware`: the firmware reacted as on a machine) and a `detail`.
- **An injected `error` is not the firmware's own error.** grblHAL repeats its last error for every later G-code line until a
  `$` line (see below); an injected `error:3` never reaches the firmware, so the line after it gets its normal answer. In
  the dump an injected error is a `faults` entry (`detail.replied`) and `lines.forwarded` stays below `lines.started`; an
  error the firmware repeated is in no entry.
- A `drop` over TCP closes your connection; connect again (a connection that writes while the old owner's close is still
  being handled is told `[MSG:busy: another sender is connected]`, so a reconnect that gets it tries again). The firmware
  got the first `bytes` bytes and then `#` and a line end, and its whole reply (the `ok` or `error`, and the lines of a
  `$` read such as `$121=10.000`) is swallowed, so the new owner's first reply is its own. If the cut line was G-code, the
  firmware's own rule applies to the new owner: its last error is repeated for G-code lines until a `$` line, so start the
  new session with one (`$X`, `$G`). Over `--pty` the old path ends (reads fail) and `machsim-ctl` prints a second `pty <path>`.
- A `reset` fault in motion is the firmware's own soft reset: what it does (`ALARM:3` when the steppers were stopped
  mid-move, otherwise a plain reset; the built grblHAL does either, depending on the moment) is in the event file (`A 3`)
  and the dump's `alarms`. Wait for the end position of a move before you trust it: after `ok` it may not have started.
- No alarm text is made up: a test that "the connector shows Alarm" gets a real one from a probe without contact
  (`ALARM:5`), a soft reset in motion, or (spec anjs) a hard limit.

```text
machsim-ctl run --scenario tests/fixtures/scenarios/fault-all-kinds.toml --events /tmp/e.txt --dump /tmp/end.json \
    --control /tmp/m.sock --tcp 49714
```

## The steps are the same in every run, and where that ends (issue 139)

The firmware's planner recalculates the block in execution from the segment its preparation has reached whenever a line is planned, so a
line that arrives one segment earlier or later moves the last steps of that block by a few ticks. A controller's main loop runs many
times between two segments and two serial bytes, and the simulator keeps that order: its interrupts (stepper, SysTick, UART) run on the
simulator thread, the grbl thread is the main loop, and the stepper waits for the grbl thread at these points (`mcu.c`, `simulator.c`):

- from the `ok` or `error` of a line until the sender's next line is read and planned (five passes of the grbl thread without a new
  block; a full planner, a feed hold, a door or a jog cancel ends the wait: the machine has to move or stop);
- after every segment, until the grbl thread has refilled the buffer (two heartbeats);
- after a feed hold, an override, a door or a jog cancel arrived, until the grbl thread has taken it;
- an empty line (`?` followed by a bare newline, as some senders poll) plans nothing and holds nothing;
- the simulated clock itself waits for the sender after every `ok`: at most 300 ms of real time at `--speed 0`, at most 50 ms at any
  other speed. Time spent so is paid back at a speed-up (the following frames sleep less), so a line-by-line sender that answers
  within the wait does not slow the run down. A `?` without a line end inside the wait is no answer: at a speed-up the wait goes
  on for the line behind it (a `?\n` is a line of its own that the sender waits for the reply to, and `~`, `!` and the overrides are
  commands of the machine: both end it), at `--speed 0` the
  clock goes on and the stepper keeps waiting for the line (up to 200 ms);
- a line end of `\r\n` (or `\n\r`) is one line end, as in grblHAL: the second byte gets no reply and holds nothing.

Two runs of the same program with a sender that answers inside the wait give the same step lines on a busy host too (the four
recordings `laser-raster`, `laser-frame`, `3axis-lines`, `3axis-realtime` are checked that way); the lengths of the rests the sender
causes are its own. **The limits:**

- A sender that is slower than the wait (300 ms at `--speed 0`, 50 ms at a speed-up) lets the machine run on, as a real one does, and
  the steps then depend on when its line arrives, as they would on a real controller. A `--speed 1` run with a sender that answers
  later than 50 ms is not repeatable to the tick, a `--speed 0` run with one later than 300 ms neither.
- A sender that polls `?` every 20 ms or faster on a host with every core busy can still shift a few steps by a tick: the replies to
  the polls wait in front of the `ok` and the wait's real-time limit (200 ms) can run out. Poll every 100 ms or slower, or not
  while it is sending lines. A poll that falls inside the 50 ms wait of a speed-up does not matter (the wait goes on).
- A line that fails with an `error:` and ends with `\r\n` is followed by a second `ok` for the `\n`, as grblHAL does; the simulator
  expects it.
- The waits cost real time: about 10 % more CPU at rest for raster and frame programs, and on a host with every core busy 1.6 to 3 times
  the wall time. A lone move or the last line of a program starts up to 50 ms (real time) later at a speed-up (measured at `--speed 1`, five
  runs of `G1 X1 F600`: 34 ms of wall time beyond the machine time, the simulator before #139 needs 36 ms).
- A sender that sends a status poll `?` behind every line of a long program at `--speed 1` pays about 4 ms of real time per poll
  in the wait for its next line: the report is sent at the baud rate ahead of the next `ok`, and the stepper waits from the write of
  that `ok` (100 lines at 50 ms between them: 0.4 s on 13.6 s). Without polls the pace is the old one.
- The test hooks `MACHSIM_TAP_PLAN_LATE_PASSES=n` and `MACHSIM_TAP_REPLY_LATE_PASSES=n` make the grbl thread run `n` more passes
  between reading a line and planning it, and between noting an `ok` and writing it, as a host does that schedules the thread late;
  the tests of issue 139 set twelve and 24 and the steps stay the same. A host that stalls the grbl
  thread for longer than 200 ms of real time (the limit of the wait for a line) is outside what is held.
- The test hook `MACHSIM_TAP_DELAY_LATE_PASSES=n` makes the grbl thread run `n` passes between the call of a delay (the two delays of 50 ms of a homing
  cycle before its first step) and its start. The tap learns of a homing delay in the same step, under the handler lock, as the delay
  is set; before, a SysTick in between wrote the delay once into the stretch before it and once as a stretch of its own, and every
  step after the first group of `tool-change-mode3` moved by the odd part of it (+10 790 ticks in one run of a hundred beside busy
  loops; the test `tap_homing_delay_139`).
- The test hook `MACHSIM_TAP_STEPPER_LATE_US=n` makes the step that presses a limit switch the last one of its segment and the
  simulator thread sleep `n` us after the stepper interrupt's waits and before the interrupt runs. The grbl thread stops the steppers
  meanwhile (`st_reset` after the locate phase of a homing cycle), and the handler used to run on the empty buffer, set a cycle stop and
  fail the cycle with `ALARM:8` in the pull-off. A timer that was stopped while its interrupt waited does not fire now
  (`timer_isr_run`, and `stepperGoIdle` under the handler lock); the test `tap_homing_delay_139`.
- A `?` that the sender writes right behind a setting such as `$112=3001` (same packet) is answered after the line's `ok`, in every
  run: that holds for a line that runs no realtime pass between its line end and its reply. The simulator thread delivers the byte
  after a line end only when the grbl thread has taken the line end from its buffer and beaten once more (`rx_eol_holds`; at most 32
  beats of a grbl thread that does not read, so `!` and `?` get through while it is at an earlier line). Before, a beat of a pass that
  had looked at the buffer too early let the `?` follow at once and the status report came before the `ok` (6 runs of 70 of
  `c31_at_speed_1_...` at rest; the simulator before #139 has it too and hid it behind the baud pace of the bytes at `--speed 1`).
  The test hook `MACHSIM_TAP_READ_LATE_US=n` stalls the grbl thread `n` us after the last byte of a line and after taking the line
  end, as a host does that takes it off its core there; the test `reply_order_139`.
- For a line that makes realtime passes before its reply (`G0 X1`: `mc_line` checks the realtime flags before it plans the block;
  `G4 P1`, `$H`, a move that waits for room in the planner) the order of `?` and `ok` in the same packet is not fixed: the report
  can come first or second, as on a controller whose receive interrupt flags the `?` at once, and for a dwell it regularly comes
  first. A sender test must accept both, or send the `?` only after it has the `ok`.
- The order of the lines of one tick is the order in which the firmware does things, in every run (issue 140). Three faults gave
  another order in some runs of the same program, no step moved: the `W` of a message was written by the simulator thread when the
  last byte had left the simulated UART (about 9 byte slots after the firmware had put it in its send buffer), while `T` and `R` are
  written by the grbl thread, so the empty `W` of the last `M6` came before, between or after `T 2` and `R idle` (now always `W`,
  `T 2`, `R idle`; `W` means "the firmware put the message in its send buffer"); the press of an input with a `duration` starts a
  timer in simulated time while the line it lets go comes in host time (the release, `F` and `N -`, was written before, during or
  after that line's `R run`); and the message attached to a block in motion (`G1 X20 (msg,hi)` after another move) is posted by the
  stepper interrupt as a foreground task that the grbl thread says on a later pass, while the interrupt went on stepping (the `W` came
  after a different `S` line and with another tick; 12 of 200 runs beside eight busy loops). Now the clock stands after such a press
  until that line has come at the pace of the baud rate and the grbl thread has taken it, and again before a release until the grbl
  thread has made 20 passes with nothing unread and no pending realtime state, so that `R run` falls between the press and the
  release; and the next step waits until the grbl thread has said the message. Limits:
  - the waits for a line are bounded in real time (2 s for the first byte of the line, 0.25 s for each later one, so a sender that
    stops inside a line can still get another order);
  - the two waits before a release and after the line's end are bounded by 20 000 sleeps of 100 us (2 s at least, about 3 s with the
    sleep overhead) and by 200 beats of the grbl thread for a line it does not read: a grbl thread that is suspended (door, hold) or
    waits for room in a full planner cannot take a line while the clock stands, so the wait ends after 200 passes (about 20 ms);
  - a press with a `duration` at a door, a hold, an alarm or an e-stop is not waited for, a soft reset does not end the wait for the
    line it drops, and a `?` that the sender sends behind the press is answered late by up to the bound of the wait;
  - the wait for a message ends after 200 ms of real time when its task never runs (a soft reset dropped it); the test hook
    `MACHSIM_TAP_MESSAGE_LATE_PASSES=n` makes the grbl thread run `n` passes before it says the message (test `order_140`);
  - a release that falls among steps is at the same tick in every run only because the press is applied right after a byte slot (a
    reasoned limit, not measured beyond `duration` 0.01 and 0.05: up to one byte slot of 1380 ticks for other values).

## Faults at a simulated time or position, and a late reply (spec kthx part D)

A fault can also fire at an exact moment of the machine instead of at a line: the simulated clock of the real firmware stops
there, the fault is applied, and the clock goes on, so that the fault is at the same tick, step and position in every run
(also on a busy host). Triggers `time = <seconds>` and `position = { x = [50, 300] }` (machine mm), and the new kind `delay`:

```text
[[fault]]  kind = "reset"   position = { x = [50, 300] }    a soft reset at X 50 in motion: ALARM:3 at step 12 500, always
[[fault]]  kind = "garble"  time = 2.0  mode = "flip" byte = 0 bit = 0     the first ok after 2 simulated seconds arrives as nk
[[fault]]  kind = "delay"   line = 3    delay = 1.5         the reply to line 3 comes 1.5 simulated seconds late
```

```text
machsim-ctl run --scenario tests/fixtures/scenarios/fault-points-all.toml --events /tmp/e.txt --rebased /tmp/r.txt \
    --dump /tmp/end.json --control /tmp/m.sock --tcp 49715
```

- **What "at a time" means.** The clock is the one of the rebased event file (`--rebased`): the first step of a run lies `--idle-gap`
  (1 s) after 0 and every pause for the sender is one gap, so a time is the same in every run. A `time` fault fires at the first
  step at or after it (a dwell has no time of its own, it is added to the next step). A `position` fault fires at the first step
  after which the machine stands inside the box, bounds included.
- **What happens at the fault point.** `error` and `stuck` apply to the next line your sender starts after it, `drop` closes the
  connection there, `garble` and `delay` take the next `ok` or `error` the firmware writes, and `reset` is a soft reset the firmware
  gets at that tick (the broker never sends a byte for it): the firmware's own `ALARM:3`, spindle off and welcome line follow, and
  the event file has `F <n> M C R A` on one tick. "Next line your sender starts" is a line that starts after the fault point
  has been reached, in simulated time: a sender that streams ahead of the machine has lines behind it already. To test a
  point, send the line you expect it to hit after the dump says the fault `fired` (`machsim-ctl dump` until `faults[].fired`), as the
  tests of this repository do.
- **Read it in the dump.** A fault on the clock has `time_ns` (its `F` event's time in the rebased file) and `position` (where the
  machine was), `effect` as before. In the raw event file the fault is a line `<tick> F <n>`, `n` the fault's index in the file; a
  `delay` has two of them, exactly the delay apart in ticks (1.5 s is 24 000 000 ticks at 16 MHz).
- **`delay` costs little wall time at `--speed 0`:** the simulated clock runs on without waiting (the firmware is idle, so it skips the
  time; the demo's 1.5 s took 330 ms of wall time), and your sender sees the reply and everything behind it (a `?` right after the line too, in order) after the delay.
  At `--speed 1` the delay is real time. The firmware never knows about the delay.
- A time that the program never reaches never fires (`fired` false); a `position` range outside the machine's travel, or with `lo`
  above `hi`, is refused when the scenario is loaded with its place in the file.
- The simulator waits for the broker at every fault point: if `machsim-ctl` dies, the simulator ends with it.

## Many tests against one machine: `reset` (spec kthx part C)

```text
machsim-ctl reset --control /tmp/m.sock                      # the run's own scenario again
machsim-ctl reset --control /tmp/m.sock --scenario other.toml
{"reset":"ok"}
```

A reset ends the run (its dump goes to `--dump` with `reason` `"reset"`), starts a fresh firmware with the scenario's settings,
arms the fault script again and restarts the line count; your connection stays open, owns the machine, and receives the
welcome line `GrblHAL 1.1f ['$' or '$HELP' for help]` as after a real reset (a connector's reconnect logic sees what it
would on a machine). Settings your test wrote, the position and the event file are gone; your sender's own 0x18 is not a
reset in this sense (the firmware keeps its settings, fired faults stay fired, the line count goes on). A scenario that has an
error is refused with its error line and nothing changes. A reset takes the time of a firmware start: 147 to 166 ms
on the built simulator in the demo of twenty in a row (`screens53bc/part-c-twenty-resets.txt` of the PR, which also shows
one simulator process and one run directory after them).

## A machine that loses steps (spec ds2m, part A)

A machine file can say at what rate and acceleration an axis stalls ([`docs/config-formats.md`](../config-formats.md#lost-steps-spec-ds2m-part-a)):
the head then slips by a scripted number of steps, the firmware never knows, and the dump shows it. Curvyo's step-up test (speed
and acceleration level by level, "did the head come back to the mark?") can be tried without a machine. Three commands, one run
per level because the firmware refuses a `$` line while a jog runs; each sends Curvyo's pattern (30 `$J=G90 G53 G21 ...` legs of
10 mm, three rounds of X, Y and the diagonal out and back, each ending with a square) to the model machine `model`, which stalls
above 1030 mm/min:

```text
for level in 781 976 1220; do
  machsim-ctl run --speed 0 --exit-when-idle --config tests/fixtures/lost-steps-config --machine model \
      --gcode tests/fixtures/lost-steps-pattern-$level.nc --events /tmp/lost-$level.txt --dump /tmp/lost-$level.json
  jq -c '{near: [.warnings[]|select(.kind=="near_limit")]|length, lost: [.warnings[]|select(.kind=="lost_steps")]|length,
          lost_steps, commanded: .commanded.x, position: .position.x}' /tmp/lost-$level.json
done
tcp 127.0.0.1:40535
{"near":0,"lost":0,"lost_steps":{"x":0,"y":0,"z":0},"commanded":100.0,"position":100.0}
tcp 127.0.0.1:44099
{"near":24,"lost":0,"lost_steps":{"x":0,"y":0,"z":0},"commanded":100.0,"position":100.0}
tcp 127.0.0.1:33929
{"near":24,"lost":24,"lost_steps":{"x":-384,"y":-384,"z":0},"commanded":100.0,"position":98.464}
```

Level 3 (781/31) is silent, level 4 (976/38) warns one level before the loss (`near_limit`, cause `rate`, 12 on X and 12 on Y), level 5
(1220/47) loses steps (`lost_steps`, 12 on each axis) and ends 1.536 mm off the mark. The levels are those of Curvyo's
`setup_test_run/levels.txt`; the programs set `$110`, `$111`, `$120` and `$121` themselves. A limit that suits this pattern lies above
the last good level and at most that level / 0.9: `model.toml` has 1030 (976 / 0.9 is 1084). Limits on acceleration are harder to
choose, because grblHAL exceeds its own `$120` on joined jogs by 1.3 to 1.4 times: see "What the rule cannot see" in the format
document.

**A second test run in the same process.** The offset of a stall stays until the axis is homed (`$H`), the run is reset
(`machsim-ctl reset --control <path>`: a new run with no offset) or the machine is started again; a sender's own `0x18` does not
clear it. So a test that runs several levels one after the other against one live machine counts either the change of `position`
(compare it before and after the level; a level that lost nothing leaves `position - commanded` as it was) or only the
`lost_steps` warnings whose `time_ns` is later than the level's first step.

## Watching the sender in the app

Spec [2vw2](../../specs/2vw2-sender-mode-and-server-file/specification.md), issue 75, part A. `machsim-server` lets a sender
in as `machsim-ctl run` does, and shows what the sender makes the machine do:

```text
machsim-server --live --machine probe-router --job probe-demo --tcp 127.0.0.1:5000
tcp 127.0.0.1:5000
machsim-app          # second terminal: the Connect strip, the Received log, the tool, the cut
```

- The server prints `tcp <addr>` (and `pty <path>` with `--pty`) after the firmware has answered its setup lines, so a test
  can read the address and connect at once. A taken port is `the sender port 127.0.0.1:5000 is taken` (exit 1); a flag that
  cannot go with another one is exit 2 and names it.
- Everything the sender sends is logged in the app (`SenderLine` in the stream), numbered from 1 per power-on; `?` and the
  broker's own status requests are not. A line answered with something other than `ok` shows its answer (`error:22`).
- The server never presses cycle start for you. A tool change (`M6` with a manual changer), `M0`, `M1` and the sender's `!`
  are told to the app as a hold, found from the firmware's status; the hold ends when your sender sends `~`. If the sender never
  asks for the status itself, the server asks every 500 ms without the sender seeing the reply. In the app, **Mounted tool**
  says which tool was put in (the run then cuts with it, as with `Continue` in a program run); nothing is sent to the firmware.
- `Stop` in the app is a soft reset and the controller off: TCP senders are disconnected and a new one reads
  `[MSG:machsim: the controller is off; press Start in the app]`. `Start` brings it back on the same address (a pty keeps its
  path), with a fresh stock.
- A second TCP sender that writes while another one owns the port is told `[MSG:busy: another sender is connected]` and
  disconnected; one that has written nothing may stay (at most 32 connections; the oldest idle one makes room).
- A sender that leaves while the machine still moves does not end the run; the next one is let in and the log goes on.
- Non-loopback addresses need `--open-to-network` (also for `machsim-ctl run --tcp`); the server prints the warning once.

## One error answers every later G-code line

Issue 78. After `G999` (`error:20`) the line `G0 Z5` is answered `error:20` too, and so is every G-code line after it. This is
the firmware's own rule, not the simulator's, the event tap's or the broker's: in the pinned core
(`firmware/grblhal-sim/src/grbl/protocol.c`) the main loop keeps the result of the last line in `gc_state.last_error`
(lines 252-270) and, `#if COMPATIBILITY_LEVEL == 0` (lines 265-267, "Block if error is active and not tool change pending"),
runs a G-code block only while it is `Status_OK` (or `Status_GcodeToolChangePending`); otherwise the block is not run and the
old error is reported again (line 285). `COMPATIBILITY_LEVEL` is 0 unless the build sets it (`config.h:103`), and neither
`scripts/build_grblhal.sh` nor the simulator's files set it, so this build is a normal grblHAL build (driver builds that do not define it
keep that default, which is what controllers ship; a build with a level above 0 behaves like GRBL 1.1 and does not block). What a sender has to do:

- Stop streaming at the first `error:n`; the lines sent before the error was read are refused
  with the same error and did not run.
- Clear it with any `$` line (`$X`, `$G`, `$#`; it answers `ok`), an empty line (`ok`) or the cancel byte (`protocol.c:215-217`),
  then go on. A refused `$H` (`error:5`) is an error of its own and blocks the G-code lines after it: send `$X` (or any `$` line).
- `?` and the other realtime bytes neither set nor clear it.

`machsim-firmware-io/tests/all/repeated_error.rs` pins it (nightly) on the patched build through the broker, on the patched
firmware alone, and on the unpatched firmware alone (`firmware/grblhal-sim-unpatched`): all three answer the same.

## Homing and limit switches

Spec [anjs](../../specs/anjs-limit-home-door-estop-inputs/specification.md), parts A1 and A2. A machine with switches (a machine file with
`limit_min`/`limit_max`, or a catalog mill with `homing = true`: the Volksfräse VF1 among them) lets your sender home the way it
does on the real machine:

```text
machsim-server --scenario config/scenarios/vf1-sender.toml
tcp 127.0.0.1:5000
```

- Send `$H`: it is answered `ok` when the cycle ends, `?` shows `Home` meanwhile and `Idle` with `MPos:0.000,0.000,0.000` after.
  Z is homed first, then X and Y together (grblHAL's default cycles); the app lights each switch while it is pressed and
  shows the phase (`seek`, `pull-off`, `locate`) in the chip. Without `$22` (`$22=0` in the scenario's `settings`) `$H` is
  `error:5`; the scenario's `settings` come after the machine's own lines. A machine without home switches has `$22=0` by
  itself: `$H` is `error:5` there and the app says that the machine has no home switches. (grblHAL then answers every
  G-code line with that error until a `$` line such as `$X` or an empty line comes: its own rule after any error.)
- `$21=1` turns the hard limits on: a move into a switch stops on it with `ALARM:1`, `?` shows `Pn:X` while it is pressed.
  The firmware calls this alarm critical (`[MSG:Reset to continue]`): `$X` is `error:79` until a soft reset (0x18), then it
  unlocks, and a move off the switch releases it. What a sender has to do (the same on the real controller, issue 91):
  poll with the bare `?` byte, not `?` and a line end (an empty line is answered `ok` and shifts every reply after it); the
  firmware throws away what it has received at the alarm and again when the soft reset starts it, so send `0x18`, then wait
  for the line `[MSG:'$H'|'$X' to unlock]` (it follows the welcome line), and only then send `$X` (`[MSG:Caution: Unlocked]`,
  `ok`) and the move off the switch. A line sent in between can be lost without any answer.
- A machine without switches (the built-in one) answers `$H` with the firmware's own `ALARM:9` after it drove the axis on for
  1.5 times `$13x`; the app says at once that the axis has no switch.
- The dump (`--dump`, `--control`) has `inputs`, `states` and `homed`; `position` is the machine's, `firmware.status.mpos` the
  firmware's belief, and they agree after a homing whose settings match the machine file.
- A catalog machine runs without its assumed switches under FluidNC (`switches_not_simulated` in `Hello`); a machine file with
  switch keys is refused there.
- Part A2: `machsim-server --scenario config/scenarios/vf1-file-sender.toml` runs the customer's VF1 as a machine file with
  shut-off switches at the rear (X 561, Y 911, Z -146 mm). A move into one (`G0 Y500` from the middle) stops the machine on the
  switch: the firmware, with `$21=1`, raises `ALARM:1` (`?` shows `Pn:Y`; it needs a soft reset), and its position runs on to
  where it believes it went. Whatever it is told afterwards the machine does not move: **Stop** and **Start** in the app
  switch the controller off and on again at the start position (your sender is disconnected by Stop). The stream has `PowerCut`
  for it; `machsim-ctl run` ends non-zero with `Power cut: the shut-off switch Y max at Y 911.000`.
- A normally closed contact (`limit_contact = "nc"`) shows its input in `Pn:` while the switch is released unless `$5` inverts
  it; a catalog laser with `homing = true` answers `$H` after homing X and Y only (`$44=3`).

## Door, e-stop and the other inputs (spec anjs part B)

A scenario can press the firmware's own control inputs: the door, the emergency stop, reset, feed hold and cycle start, at a position, a
simulated time or a line of your sender (`kind = "input"`, [`docs/config-formats.md`](../config-formats.md), "Control inputs"). The firmware
is the real grblHAL; what it does is what a machine does, so your connector sees the same states and texts.

```text
machsim-ctl run --scenario tests/fixtures/scenarios/door.toml --events /tmp/e.txt --rebased /tmp/r.txt --dump /tmp/end.json --control /tmp/m.sock --tcp 0 --speed 1
```

| Input | What the sender sees | What it does to recover |
|---|---|---|
| door `on` in a move | the machine slows down with the firmware's own deceleration (`$120`) and stops (4 mm at F600 and the default settings); `?` shows `<Door:2|...|Pn:D>` while it decelerates, `<Door:1|...|Pn:D>` (door open), after the input goes off `<Door:0|...>` (closed, waiting); `[MSG:Check Door]`; the spindle and coolant go off | `~` (cycle start) once the door is closed: `Door:0` is left and the move goes on to its end. A line sent meanwhile is answered `ok` and queued. |
| feed hold `on` | `<Hold:0|...|Pn:H>` when the machine has stopped (a few hundred steps later) | `~`, or the cycle start input |
| e-stop `on` | in motion the last step is the one that pressed it; `ALARM:10`, `[MSG:Emergency stop - clear, then reset to continue]`, `<Alarm|...|Pn:E>`; every G-code line is refused | neither `$X` (`error:79`) nor a soft reset unlock while the input is on (the reset byte shows nothing then: no welcome line). Release it, then `0x18`, wait for `[MSG:'$H'|'$X' to unlock]`, then `$X` (`[MSG:Caution: Unlocked]`, `ok`): the state is `Idle` |
| reset `on` in a move | as after `0x18`: the steppers stop on that step, `ALARM:3` (position lost), the welcome line | `$X`, home again |
| cycle start `on` | resumes a hold or a door that is closed: `Pn:S` while it is on | none |

- **Where the input is pressed.** `position = { x = [50, 300] }` and `time = T` press at the first step in the box or at or after T
  (the clock stands there until the firmware has taken the input, so the step and every later step are the same in every run, also
  on a busy host). A machine that stands makes no step, so what presses an input while it waits is `line = N`: the broker holds your
  line N until it has answered every line before it and the machine is at rest, presses the input, waits until the firmware has
  taken it, then forwards the line. The dump's fault has `time_ns` and `position` of that moment.
- **`duration`** sets the input back after that long on the firmware's own clock (also while the machine waits behind its door). At
  `--speed 0` those seconds pass in milliseconds of host time: poll for the state that stays (`Door:0` until `~`), or run at `--speed 1`
  to see `Door:1` for the whole duration. The dump's `states` and `inputs` list the changes whatever the speed. After a press with a
  `duration` the simulated clock waits for the line that the press let go (see "Limits" of the repeatable order above), so the
  `R run` that line brings is between the press and the release in the event file.
- **Polling.** Send the bare `?` byte, not `?` and a line end (an empty line is answered `ok` and shifts every reply). After an `ok` a move may
  not have started: wait for the end position or for the state you test. A critical alarm (e-stop, hard limit) answers `?` about once a second
  of host time on the built simulator, so allow it.
- `Pn:` prints the pressed limit axes first (`X`, `Y`, `Z`), then the control inputs in the order `R H S D E`: `Pn:XD`.

## The same setup from one file

Spec [2vw2](../../specs/2vw2-sender-mode-and-server-file/specification.md), part C. The flags above can live in a scenario
file ([format](../config-formats.md#scenario-specs-kthx-and-2vw2)); the app is then only for watching:

```text
machsim-server --scenario config/scenarios/longmill-sender.toml
tcp 127.0.0.1:5000
machsim-server --scenario config/scenarios/longmill-sender.toml --machine hobby-router   # flags win
machsim-server --live --machine probe-router --tcp 127.0.0.1:5000 --print-scenario       # the flags as a file
```

- `machsim-ctl run --scenario` reads the same file (its `recording` is refused: `machsim-ctl runs a firmware; a recording is
  for machsim-server`); `--print-scenario` prints the same text in both.
- The app's **Save setup as file** (Job tab, Files; Ctrl+Alt+S) writes the setup of the run it shows to
  `<config>/scenarios/<name>.toml` and shows the line `machsim-server --scenario <path>` to copy.
- A file with an error is refused before anything starts: `<file>:<line>:<column>: <message>`; a non-loopback `tcp` needs
  `open_to_network = true` under `[sender]`.

## A laser cutter

Spec [qrdr](../../specs/qrdr-laser-cutter-support/specification.md), parts A and B. A laser machine (a machine file with
`kind = "laser"`, or a laser of the machine database) runs the same way; the server sends `$32=1`, `$30=<s max>`, `$31=0` to
grblHAL first, so the sender sees laser mode (`M3` and `M4` power from `S`, power 0 outside `G1`, `G2` and `G3`).

```text
machsim-server --scenario config/scenarios/laser-sender.toml
tcp 127.0.0.1:5000
```

The app shows the head, the beam while the output is on and `S` is above 0 (its strength is `S` / `S max`) and the line
`Laser M4 · S500 · 50 % · 5.0 W`. The event file has `Q <S> <duty> <period>` for every change of power the firmware applies,
so a test of the sender's power values can read them from the state dump (`spindle.rpm` is the S in effect) or from the
event file. See [`docs/config-formats.md`](../config-formats.md) for the keys of the laser file.

## Tool changes (spec zr2q)

grblHAL's own tool change is the one a real machine does; the simulator runs it and adds no move, state or message (ADR aafb).
`$341` has five values: 0 normal (a manual change: the machine stops in `Tool`, nothing moves), 1 manual touch-off, 2 manual
touch-off at G59.3, 3 automatic touch-off at G59.3, 4 ignore `M6`. Part A-i of the spec is mode 3 (the built-in senders drive it);
modes 1 and 2 need a sender that probes with `$TPW` and are driven by a test sender over TCP, see "Modes 1 and 2 step by step" below;
the shipped example of mode 3 is
`tests/fixtures/scenarios/tool-change-mode3.toml` (the limits setter router, the homing settings of `limits-home.toml`,
`$341=3`):

```text
machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-mode3.toml --tcp 0 --dump end.json
```

- **The setup.** The machine file's `[tool_setter]` needs `touch_off_z` (see `docs/config-formats.md`); the harness then sends
  `G10 L2 P9 X<x> Y<y> Z<touch_off_z>` after the scenario's settings, so G59.3 is the setter's position (`$#`: `[G59.3:`). A
  sender that sets `$341` itself and the position itself gets no such line from the harness: it sets `$341=3` and its own
  `G10 L2 P9`, as on the machine. `P8` is G59.2. The machine must be homed (X, Y and Z, `$H`): `T2 M6` unhomed is `error:46`.
- **What a sender must do at `Tool`.** `T2 M6` is answered `ok`; `?` then says `Tool`, with Z at its home and X, Y where they
  were. Send **0xA3** (the firmware's tool-change acknowledgement, `CMD_TOOL_ACK`) **and then `~`**: only then is the `~` the
  tool-change handler's. The machine goes to the setter (XY at the home Z, then Z down to G59.3), probes down (`[PRB:` with the
  setter's X, Y and the contact Z), pulls off 2 mm, probes again, and returns (Z to its home, XY back, Z to the old Z plus the
  offset). `?` says `Tool` through all of it; `Idle` comes after the return, with `T:2`. The first change sets the reference
  (`$#`: `[TLR:<z>]`, `[TLO:0.000,0.000,0.000]`), a later one the tool length offset (`[TLO:` the difference of the two probe
  heights). A `T2 M6` with tool 2 already in the spindle does nothing. `machsim-ctl run --gcode` and the server's Start send
  0xA3 then `~` for `$341=3` and only `~` for every other mode, byte for byte as before; for `$341` 1 and 2, which wait for a
  `$TPW` probe cycle, they refuse the run in one line (use a sender over TCP).
- **The probe model.** The simulated probe measures with the tool the firmware changes to: the tap writes `<tick> U <tool>` at the
  start of the first probe of a touch-off (grblHAL's `on_probe_toolsetter` hook), and the event file has `T <tool>` after the
  return. The setter's pad is at its gauge length for that tool; a touch-off with the old tool would have found nothing.
  Event files of other modes have no `U` line.
- **Characterised firmware behaviour** (a firmware bump may change these; the tests name them):
  - A `~` **without 0xA3** in mode 3 ends the change at once as in mode 0: `T 2`, `Idle`, no step toward the setter, `$#`
    unchanged (criterion 10).
  - In `Tool` the firmware **reads no line in any mode until 0xA3** (also in mode 0, where nothing else moves): a `$J=G91 X5 F600`
    gets no reply and does not move; after 0xA3 a `$J=G91 Y5 F600` gets `ok` and moves; the X jog sent before 0xA3 is run after
    `~` and answered then (criterion 11). A sender that wants to jog, probe or send a line while the machine waits must send
    0xA3 first. Mode 0 has no sequence of its own: the machine stands where the program left it.
  - `?` is answered in `Tool` at any time (it is a realtime byte); poll with the bare `?`.
  - A **feed hold** (`!`) during the touch-off is final: after 0xA3 the handler traps cycle start for its own wait, so neither `~`
    nor 0xA3 then `~` releases it (`?` stays `Hold:0`, nothing moves). Only a soft reset (0x18) ends it, and a reset during the
    touch-off clears the tool length reference (`$#` has no `[TLR:`) and the homing (the next `M6` is `error:46` until `$H`).
    A tool number outside the tool table touches off with `U 9` and ends in `ALARM:5` (no pad found), no `T` event.
- The states in the event file and the dump: `R tool` when the firmware enters `Tool` and `R idle` when the change is over (the
  firmware's own passes through idle and run between the moves of the touch-off are not written, but a state the firmware
  really enters is: a probe alarm (`ALARM:4`, `ALARM:5`) or an e-stop inside the touch-off writes `R alarm`, and `$X` then
  `R idle`); mode 0 and runs without a touch-off write none of these.

### When the setter fails (spec zr2q part A-ii)

A connector test needs the setter's two failures at a moment it can name, the same in every run. The pin `probe` of the fault kind
`input` (`docs/config-formats.md`, "The probe input") forces the probe input closed or open; everything the sender sees is the
firmware's own:

```text
machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-probe-closed.toml --gcode tests/fixtures/tool-change-fail.nc --dump end.json
machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-probe-open.toml   --gcode tests/fixtures/tool-change-fail.nc --dump end.json
```

- **Closed before the probe move: `ALARM:4`.** The change reaches the setter (`Tool` through the retract and the move), the first
  probe cycle finds the probe closed and the firmware raises `ALARM:4`; `?` says `Alarm` with `Pn:P`, the machine stands at the setter
  at the G59.3 Z, there is no `T` event, the dump's `tool` stays the old one (`?`
  has no `T:` field in `Alarm`). A sender that waits for `Idle` after `~` must
  also end its wait at `Alarm`.
- **Never hit: `ALARM:5`.** The machine probes down the whole `$342` (default 30 mm below the G59.3 Z), then `ALARM:5`; `$#` says
  `[PRB:<x>,<y>,<z>:0]` with the search end; `?` has no `Pn:P`.
- **Recovery (the firmware's sequence; send it, do not shorten it).** Send 0x18, wait for the unlock message
  `[MSG:'$H'|'$X' to unlock]`, then `$X`; send the modal state again (`G90`, `G21`, `G94`: a reset forgets it); the next `T2 M6` with
  0xA3 and `~` runs the whole sequence again. If the probe is still forced closed or open it fails again: a scenario gives it back
  to the machine model's rules with a fault `level = "auto"` (the pin stays forced through a reset).
- **Characterised firmware behaviour** (ran 2026-12-27; a firmware bump may change it, `acceptance_zr2q_a2` c14 names it): `$X`
  **without** the soft reset is not a recovery. The next `T2 M6` with 0xA3 and `~` ends at once with `T 2`: no touch-off, no
  `P`, no `U`, the machine stands at the retract height over the setter, `$#` has no `[TLR:` (no touch-off ever succeeded) and a
  following `G0 Z-10` moves Z only. A soft reset first (0x18, unlock message, `$X`) gives the full sequence.
- **The probe model after a failure.** The tap writes `U <new tool>` at the probe start and, after the alarm, `U <old tool>`: the
  hook's end call gives the model the firmware's tool again. A `G38.2` to the setter after the recovery therefore stops at the old
  tool's height, though the spindle may physically hold the new tool (a known limit: the firmware does not know either).
- **A fault at a line waits for the whole change.** `line = N` before a `T<n> M6` is applied once the machine rests, and a tool change
  counts as running from the sender's cycle start until the handler ends, so a fault at the next line never falls into the touch-off.

### The firmware's messages (spec zr2q part A-iii)

A sender that compares what its connector shows with what the firmware said needs the messages in the same order the wire carried
them. While `$341` is 1, 2 or 3 (or a macro changer runs) the tap writes every `[MSG:...]` line the firmware sends as an event line
`<tick> W <text>`, and the dump has the texts in `messages` (no times: only text and order are promised; `docs/config-formats.md`,
"The firmware's messages"):

```text
machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-mode3.toml --gcode tests/fixtures/tool-change-mode3.nc --dump end.json
```

gives `"messages": ["", "Reference tool length offset established"]`: the empty `[MSG:]` the firmware prints at the end of `$H`, then the
reference of the first touch-off (a later change sets the tool length offset and says nothing). A run in `$341` 0 or 4 has no
`messages` key and no `W` line. A program's `(msg, ...)` comment is a message too (`(msg, drop T1)` is `drop T1`; the firmware
trims the space after the comma). The text is cut at 200 bytes and every byte that is not text is U+FFFD; a message is written
before the sender can read it, so a dump taken after the sender read a message has it.

**Send ASCII only, in comments too** (ran 2026-12-27, `edges_zr2q_a3_tester` has the `µ` and the `ß`). grblHAL looks at the bytes 0x80 to 0xBF
wherever they stand in a line, acts on them as realtime commands or drops most others; every UTF-8 character outside ASCII has one. `(msg,5 µm)`
only loses a byte (the wire and the `W` line have `5 ` + U+FFFD + `m`), but other characters act on the machine:

| In a comment | Byte | What the firmware does |
|---|---|---|
| `ß` | 0x9F | soft e-stop: `ALARM:10`, the message is lost |
| `Ä` | 0x84 | safety door: `Door`, `[MSG:Check Door]` |
| `€` | 0x82 | feed hold: `Hold` |
| `Ö` | 0x96 | rapid override 50 % |
| `✓` | 0x93 | feed override + 1 % |

### A macro changer: `T2 M6` on the ATC router (spec zr2q part B)

grblHAL has no magazine of its own (fact 3 of the spec); a real machine with one runs a macro, and so does the simulator: `atc-router`
has `[changer] macro = "atc-router"`, and the firmware's macro plugin runs `config/macros/atc-router/tc.macro` for every `M6`. One
command shows it (the run takes about a minute of wall time, the simulator's pace):

```text
machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-macro.toml --gcode tests/fixtures/tool-change-macro.nc --speed 0 --exit-when-idle --events raw.txt --rebased run.txt --dump end.json
```

The program tells the firmware T1 is in the spindle (`M61 Q1`), moves, and sends `T2 M6`. The machine lifts Z, drops T1 at slot 1,
picks T2 at slot 2, measures on the setter (X 420, Y 330: probe down, up), goes back to where the change started and ends with `M61 Q2`;
`T 2` is in the event file after the last move. `end.json` has `tool` 2, `messages` `["drop", "pick", "measure", "return"]` (the macro's
`(msg, ...)` lines) and `changer` (`in_spindle` 2, slot 2 `present` false). Two runs, one beside eight busy loops, write the same
event file.

The macro stops spindle and coolant and puts back the program's units, distance mode, feed and `G1` (it works in `G21 G90`); a tool that
is in no slot, or a tool in the spindle that no slot holds (`M61 Q9`), is refused with `error:2` before anything moves. After `T0 M6` the
macro still drops the tool it left in the spindle (it notes it in `#1000`; a tool set by `M61 Q` alone is not noted). When the setter's pin makes the probe fail (`ALARM:4` or `5`, then `error:9`)
the macro is aborted where it stands: after the recovery (0x18, `$X`) send `G21 G90 G94` and the program's own modal state again,
as after any reset.

What to know, all firmware behaviour:

- The state is never `Tool`: the whole change is inside the one line `T2 M6`, whose `ok` comes after the return. The built-in senders
  need nothing special; a test sender waits for the reply of that line (a minute, so raise its read timeout).
- No `$341`: the harness sends none (the firmware answers it `error:53`), and a scenario that sets one fails at load. `$I` has `ATC=1`.
- `T2 M6` with T2 already in the spindle does nothing (no event); `T0 M6` makes the firmware's tool 0 (event `T 0`) without a macro.
- A `[MSG:...]` of the macro is printed when the firmware reads the block, before the moves in front of it; the tap writes them in that
  order and the dump keeps order only. The `L` events and `Ln:` of the status show the macro file's line numbers during a change.
- The probe is the firmware's `G38.2`: a closed setter (pin `probe` forced on, `tool-change-macro-closed.toml`) is `ALARM:4`; one that is
  never hit (`off`, `-open`) is `ALARM:5`, `[MSG:Warning: error 9 in macro P99.macro]` and `error:9` for the line, the machine stands at
  the end of the search (Z -120). The tool stays the old one (`T 2` never came) and every later G-code line is `error:9` until `$X`.
- The probe model's tool is the firmware's own: the macro measures before its `M61`, so the gauge length at the setter is the one of the
  tool that leaves (the shipped library has 0 for every tool).
- The dump's `changer` is a model from the machine file and the `T` events, not firmware state; the firmware knows no slot. Slot empty and
  tool not released are not scriptable (spec fact 9, Frage kbxs default A).

### Modes 1 and 2 step by step (spec zr2q part A-iii)

Mode 1 (`$341=1`, manual touch-off) and mode 2 (`$341=2`, manual touch-off at G59.3) wait for the sender to probe: the built-in senders
refuse them in one line (`$341` 1 and 2 need `$TPW`, which they never send), a test sender over TCP drives them. The shipped
scenarios are `tests/fixtures/scenarios/tool-change-mode1.toml` and `tool-change-mode2.toml` (the limits setter router; mode 2 gets
`G10 L2 P9` from the harness, mode 1 stands where the program left X, Y). The steps, as the firmware does them (the messages are
its own words; `tests/fixtures/tool-change-mode{1,2}.transcript.txt` is the whole dialogue, recorded by
`tests/support/record_manual_tool_change.py`):

1. Home (`$H`; `T2 M6` unhomed is `error:46`), move, send `T2 M6`: answered `ok`. The firmware retracts Z to its home (`Tool`
   follows) and in **mode 2** then goes on to G59.3 (XY at the home height, then Z down), so `?` says `Tool` at the setter from the
   `M6` on. In **mode 1** it stands over the old X, Y with Z at its home. Poll with a bare `?`.
2. In `Tool` the firmware reads **no line until 0xA3**. Send it first, then your lines (jogs, settings are not accepted while it is not
   idle: `$342` is `error:8`; set it in the scenario).
3. A `~` now, before any probe, is the firmware's warning and nothing else: `[MSG:Warning: Perform a probe with $TPW first!]`, the state
   stays `Tool`, nothing moves (a `~` without 0xA3 would end the change as in mode 0).
4. Bring the tool to the setter. Mode 2 is there. In mode 1 the sender does it (`$J=G90 G53 X250 Y150 F5000`, then Z; the jog is
   read after 0xA3 and `?` says `Jog` while it runs).
5. `$TPW` probes down at most `$342` from where the tool stands, pulls off, probes again, pulls off, and prints a prompt before its
   `ok`: `[MSG:Press cycle start to continue.]` (mode 2) or `[MSG:Remove any touch plate and press cycle start to continue.]` (mode 1).
   The two `[PRB:<x>,<y>,<z>:1]` lines say where it touched (the setter at the gauge length of the tool being changed to). `?` still says
   `Tool`.
6. `~` is now the handler's: the machine returns (Z to its home, XY back, Z to the old Z), the firmware prints an empty `[MSG:]`, `?` says
   `Idle` with `T:2`, and the event file has `T 2` (and the dump's `tool` is 2). After this first change `$#` shows
   `[TLO:0.000,0.000,0.000]` and the probe in `[PRB:`.

`$TPW` that touches nothing (characterised firmware behaviour, ran 2026-12-27; a firmware bump may change it; `acceptance_zr2q_a3_modes`
c17 names it): in mode 1 over no setter or in mode 2 with a `$342` that does not reach the pad, no alarm is raised: the firmware answers
`[PRB:<x>,<y>,<z>:0]` with the search end, `[MSG:Probe failed, try again.]` and `error:47`, the machine stands at the search end and the
state stays `Tool`. A `~` then is the same warning as before the first probe, and another `$TPW` goes down another `$342` from there. After
such a probe the firmware has not synced its planner: a jog without a Z word takes Z from before the probe (the recorded jog to the
setter ends at Z 0 where the probe stood at -30), so give every axis a word.

A sender reading the replies must not take a stray status line for a reply (every `?` answer and the status the firmware prints during
`$TPW` come between the lines) and must wait for `ok` or `error:<n>` of `$TPW`: it comes after the prompt.
