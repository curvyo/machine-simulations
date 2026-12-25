# Test harness: scenario file, state dump, fault script and reset

Status: In progress (part D); parts A to C Done (part A: PR #66; parts B and C: PR #117); Frage j8t0 built with default A
Priority: Must
Origin: Customer (issue #53, filed by the Curvyo lead session for the connector tests, 2026-12-13); the scenario referencing
a job, the fault kinds' exact semantics, the control socket and the dump schema are Proposals

Issue: https://github.com/curvyo/machine-simulations/issues/53. Answers part of #10. Blocks #54 (spec
[anjs](../anjs-limit-home-door-estop-inputs/specification.md)). Decisions: [adrs.md](adrs.md), ADR
[kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md).
Depends on: [yq50](../yq50-front-ends-run-alone/specification.md) (broker, sender, rebasing, Done),
[ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (config files, Done),
[n030](../n030-tool-length-sensor/specification.md) (rule file in the tap, Done),
[hzak](../hzak-job-setup-in-the-app/specification.md) part A (job files `config/jobs/*.toml`, being built; must be merged before
part A here) and part B for the start tool and work zero (criterion 6).
*(2026-12-21, architect: kthx now blocks only anjs part B. anjs part A1 builds the inputs file first, as `machsim-inputs 1`
with the probe and `limit` lines through `-P`; part D here adds its `gap` and `at` lines and bumps the header to the next
number when it merges, so criterion 34's fixture starts with that number. Everything else of part D stays here. See anjs
"Amendment 2026-12-21" and ADR kjrm's dated note.)*

## Goal

A connector test (Curvyo's, or anyone's) starts the simulated grblHAL from one file, talks to it over TCP or a pty as to a
machine, has failures happen at a chosen line, simulated time or position, reads the machine's state as JSON at the end or at
any moment, and resets it to the file's start for the next test. Nothing in such a test needs a wall-clock sleep: every time
in the script is simulated time.

## Users

- A Curvyo developer whose connector tests (spec `3q0n` slices 1 to 3: read and write the `$` table, locks, Load/Save) must run
  in CI without a machine, including the failure paths: a write that gets `error:3`, a cable that drops mid-write, a reply that
  never comes.
- A maker or developer who wants a reproducible "this machine, these settings, this failure" run next to a recorded one.

## Parts (each is a demo; build in this order)

- **Part A: scenario file and state dump.** `--scenario`, `--dump`, `--control` and `machsim-ctl dump`; the tap's `A` event.
  Demo: a scenario with three settings runs the spike program; `machsim-ctl dump` mid-run and the end dump show position,
  time, settings and the tool.
- **Part B: wire faults at a line.** `drop`, `error`, `garble`, `stuck`, `reset` with `line` triggers, in the broker. Demo: a
  sender writes five settings, the third gets `error:3`, the cable drops in the fifth, a reconnect reads `$$`.
- **Part C: reset.** `machsim-ctl reset [--scenario <file>]`. Demo: twenty tests in a row against one running `machsim-ctl`.
- **Part D: fault points on the simulated clock.** `time` and `position` triggers and `delay`, through the tap's inputs file
  and the freeze handshake. Demo: a soft reset at X 50 gives `ALARM:3` at the same step in two runs; an `ok` comes 1.5 s
  (simulated) late.

## Scope

In:
- **Scenario file** (Proposal; ADR kjrm A): any path, `--scenario <file.toml>` on `machsim-ctl run`; ed3f rules (UTF-8, TOML
  1.1, `format_version = 1`, unknown keys, types and ranges are errors `<file>:<line>:<column>: <message>`, nothing partly
  applied). Keys, all optional except `format_version`:
  - `job`: a job name of hzak (`<config>/jobs/<name>.toml`, `--config` as today). Its machine, tools, material, plate and
    setter positions are used as `machsim-ctl run --job <name>` would; its `confirm` and `mount` entries are ignored
    (`machsim-ctl` answers every tool change with `~`, as today).
  - `settings`: an array of strings `$<n>=<value>` (`n` 0 to 65535, the value non-empty, printable, no line break, each `n` at
    most once), sent in order before any sender can connect.
  - `[[fault]]`: the fault script (below).
- Precedence: flags (`--setup`, `--machine`, `--tools`, `--material`), then the scenario (its settings, its job), then the
  files, then the built-ins. `--setup` lines are sent after the scenario's settings, so they win.
- **Setup order at start and at every reset**: the scenario's settings, the job's start lines (hzak part B: `M61 Q<n>`,
  `G10 L2 P1 ...`), the `--setup` lines; each must be answered `ok`.
- **Fault script** (Proposal; ADR kjrm): `[[fault]]` tables with `kind`, exactly one trigger, and the kind's own keys.
  Triggers:
  - `line = N` (1 to 1 000 000): the Nth line the sender starts after the run's start or the last reset, counted by the broker
    across reconnects; realtime bytes (`?`, `!`, `~`, 0x18, 0x80 and above) and the harness's own lines do not count.
  - `time = T` (seconds, 0 to 1 000 000, Part D): the run clock, the time base of the rebased event stream (`--rebased`,
    spec yq50); fires at the first tick at or after T at which the firmware is not idle.
  - `position = { x = [lo, hi], y = [lo, hi], z = [lo, hi] }` (machine mm, omitted axes unbounded, each range inside the
    axis travel, Part D): fires at the first step at which the machine's position lies inside the box (bounds inclusive).
  Kinds (`effect` says whether the firmware ever sees it):

  | Kind | Keys | At a `line` trigger | At a `time` or `position` trigger | Effect |
  |---|---|---|---|---|
  | `error` | `code` (0 to 255) | line N is not forwarded; the sender gets `error:<code>` | the next line the sender starts | injected |
  | `drop` | `bytes` (default 0) | the first `bytes` bytes of line N reach the firmware, then the sender's connection is closed | the connection is closed at the fault point | injected |
  | `garble` | `mode` `"flip"` (`byte`, `bit` 0 to 7) or `"truncate"` (`byte`: bytes kept) | applies to the reply to line N (the first `ok` or `error` line after it) | the next `ok` or `error` line | injected |
  | `stuck` | none | line N and every later line are neither forwarded nor answered until the sender sends 0x18 | from the fault point | injected |
  | `delay` | `delay` (seconds, above 0, at most 600; Part D) | the reply to line N, and every byte behind it, reaches the sender after `delay` of the firmware's own clock | the next `ok` or `error` line | injected |
  | `reset` | none | the broker sends a soft reset (0x18) to the firmware before line N | 0x18 at the fault point | firmware |

  A fault has an optional `id` (`[a-z0-9-]{1,32}`, unique; default `fault-<index>`), fires at most once per run, and two
  `line` faults on the same line are an error. `injected` faults never change the firmware's state by themselves; `firmware`
  faults make the firmware do what it does on a machine (a soft reset in motion is the firmware's own `ALARM:3`). Spec anjs
  adds the kind `input` (door, reset, e-stop, hold and cycle start inputs; effect `firmware`).
- **Drop on a pty**: the bridge closes the master (the sender's reads end), opens a new pty and prints `pty <path>` again on
  stdout; the dump names the current path.
- **State dump** (Proposal; ADR kjrm M): `--dump <file>` writes the dump at the end of every run (stop, `--exit-when-idle`,
  `--gcode` finished, a reset); `machsim-ctl dump --control <path>` prints one at any moment. Schema below.
- **Control socket** (ADR kjrm J): `--control <path>` opens a Unix domain socket (mode 0600, refused if the path exists,
  removed at exit) and prints `control <path>` on stdout; `machsim-ctl dump --control <path>` and
  `machsim-ctl reset --control <path> [--scenario <file>]` are its clients.
- **Reset** (Part C): stops the firmware (Ctrl-F when idle, otherwise killed after the stop timeout), writes the ended run's
  dump, empties the event file, starts the firmware in a fresh run directory, applies the setup order, re-arms the fault
  script and restarts the line count; the broker, its TCP listener, the pty and every connected sender stay. A sender's own
  0x18 is a firmware soft reset, not this: it keeps the firmware's settings and the fault script's state (SIM-S2).
- **Tap** (patch file `firmware-patches/grblhal-sim-event-tap.patch`, ADR kjrm): `<tick> A <code>` when the firmware raises an
  alarm (Part A); the inputs file `machsim-inputs 1` with `gap` and `at` lines, the run clock, fault points, the command pipe
  on stdin and `<tick> F <n>` (Part D). `machsim-core`'s parser learns `A` and `F`; rebasing treats them like `M` and `C`.
- Docs: "Scenario" and "State dump" sections in `docs/config-formats.md`; `tests/fixtures/scenarios/*.toml`; an example dump
  `tests/fixtures/dump-3axis.json`; a "Testing a sender" section in `docs/guides/` naming the commands of this spec.

Out:
- FluidNC, LinuxCNC (#57) and g2core: `--scenario`, `--dump` and `--control` are refused with `--controller` other than
  `grblhal` (one line naming the controller); their taps have no fault points.
- `machsim-server` and the app: no scenario, dump or faults there (a later spec if the app should show a fault script).
- Injected alarm text that the firmware did not raise (Frage j8t0); faults on output other than `ok`/`error` lines (status
  reports, `[MSG:...]`, the welcome line); several faults on one line; a fault that fires more than once.
- Limit, home, door, e-stop, feed hold and cycle start inputs: spec anjs. A "true" steps per mm different from `$100` (SIM-C1),
  laser power curves (SIM-C2), a scripted workpiece (SIM-C3), crash keep-outs (SIM-T5): later issues.
- A wall-clock or speed contract for the sender: how fast a sender sees the bytes is the host's; only order and simulated time
  are promised.

## State dump, `format_version` 1

One JSON object, keys in this order, no wall-clock values. Lengths are mm as JSON numbers rounded to 0.001, times integer
nanoseconds of the run clock. New keys keep the version; removing a key or changing its meaning bumps it.

| Key | Meaning |
|---|---|
| `format` | `"machsim-dump"` |
| `format_version` | `1` |
| `reason` | `"end"`, `"request"` or `"reset"` |
| `controller` | `"grblhal"` |
| `scenario`, `job` | the scenario path as given and the job name, or null |
| `time_ns` | run time of the last step the core has placed (rebased), of the last event if it never stepped |
| `steps` | `{ "x", "y", "z" }`: summed tapped steps, integers |
| `position` | `{ "x", "y", "z" }`: the machine's position from the steps (`machsim-core`), not the firmware's `MPos` |
| `tool` | tool number from the tap's `T` events, or null |
| `spindle`, `coolant` | `{ "on", "ccw", "rpm" }`, `{ "flood", "mist" }` from the tap's `M` and `C` events |
| `warnings` | the core's warnings in run order, e.g. `{ "kind": "out_of_travel", "axis": "x", "time_ns": ... }` |
| `firmware.status` | the last `?` reply, raw, and parsed: `state` (e.g. `"Door:1"`), `mpos`, `wpos` or `wco`, `pins` (the `Pn:` letters, `""` if none), `feed`, `speed` |
| `firmware.settings` | `{ "read_at_ns", "stale", "values": { "<n>": "<value as printed by $$>" } }` |
| `firmware.offsets` | the `$#` lines by name (`"G54": [x, y, z]`, `"TLO": ...`, `"PRB": { "position": [...], "ok": true }`), plus `raw` |
| `firmware.parser` | the `$G` line, raw, and `tool` (the `T` word) |
| `alarms` | `{ "code", "time_ns" }` per `A` event, in order: only alarms the firmware raised |
| `faults` | one entry per `[[fault]]` in file order: `id`, `kind`, `effect`, `trigger` (as written), `fired`, and when fired `line` (the line count then), `time_ns` (fault points only) and `detail` (e.g. the bytes a garble changed, the lines a `stuck` swallowed) |
| `lines` | `{ "started", "forwarded", "answered" }` counted by the broker since the run's start |
| `transport` | `{ "tcp": "127.0.0.1:<port>" or null, "pty": "<path>" or null }` |

## Acceptance criteria

Tests that need the real simulator are `#[ignore]` (nightly) and name the criterion; the rest use the stand-in of yq50
criterion 11, recorded transcripts and event files. Timing claims measure CPU time, never wall time. Fixtures named here are
created by the part that first needs them.

Part A: scenario file and state dump
1. Given `tests/fixtures/scenarios/settings.toml` (`job = "probe-demo"`, `settings = ["$110=5000", "$111=4000", "$112=3000"]`)
   and `machsim-ctl run --scenario <it> --events e.txt --dump d.json --control c.sock`, then stdout prints `tcp ...` and
   `control c.sock` only after all three settings were answered `ok`, and a client's first `$$` lists `$110=5000.000`,
   `$111=4000.000` and `$112=3000.000` (the firmware's formatting; verify the decimals), with no setting reply ahead of it.
2. Given scenario files with an unknown key, `format_version = 2`, `settings = ["G0 X1"]`, `"$5"` without `=`, a duplicate
   setting number, a job that is not in `config/jobs/`, and `job = 5`, then each run exits non-zero with exactly one line
   `<file>:<line>:<column>: <message>` naming the key or element, and no simulator process was started; one fixture per case,
   line and column written by hand.
   (2026-12-25, lead: the line on stderr starts with the program's name, `machsim-ctl: <file>:<line>:<column>: <message>`,
   as every error line of the binaries does; criterion 21 reads the same.)
3. Given a scenario with `"$9999=1"`, then the run exits non-zero with one line naming the scenario's line and column, the
   setting and the firmware's reply (`error:53` on the built grblHAL: the number is out of range), and no simulator process remains.
4. Given the scenario of criterion 1 and `--setup '$110=4000'`, then `$$` lists `$110=4000.000`; given `--machine
   probe-router` and a scenario whose job names `hobby-router`, then the rule file is the one of `probe-router`.
5. Given `job = "probe-demo"`, then the run's rule file is byte-identical to the one hzak criterion 26 gives for `probe-demo`.
6. Given a job with `start_tool = 2` and the anchor `front-left`, then after the settings the firmware got `M61 Q2` and the
   job's `G10 L2 P1` line (`$#` shows the G54 offset, `$G` shows `T2`); before hzak part B is merged such a job is refused
   with one line naming the key.
7. Given `--controller fluidnc` (or `linuxcnc`, `g2core`) with `--scenario`, `--dump` or `--control`, then the run exits
   non-zero with one line naming the flag and the controller.
8. Given the scenario of criterion 1, `--gcode tests/fixtures/grblhal-3axis.nc` and `--dump d.json`, then d.json equals
   `tests/fixtures/dump-3axis.json` byte for byte: `reason` `"end"`, `position` 0.000, 0.000, 5.000, `tool` 2 (`T2 M6` on
   line 33), spindle and coolant off, `firmware.status.state` `"Idle"`, `firmware.settings.stale` false with the three
   settings, `alarms` and `faults` empty, `lines.started` 37 (every non-blank line, as the sender of spec 8s5x sends them).
9. Given the same run, then `steps`, `position` and `time_ns` of the dump equal what `machsim-core` computes from the run's
   rebased event file (`--rebased`): parse, apply all events, the time of the last step (of the last event if there was none; ADR note 2026-12-14).
10. Given a sender streaming the spike program with an `ok` handshake and `machsim-ctl dump --control c.sock` sent while it
    runs, then `machsim-ctl dump` prints one JSON line with `reason` `"request"` and exits 0; the bytes the sender received
    are the same as in a run without the request, status lines up to `|FS:` (none of the dump's own `?`, `$$`, `$#`, `$G` replies reach it); while the
    state was `Run`, `firmware.settings.stale` is true and `read_at_ns` is the time of the last read.
11. Given two runs of criterion 8, one of them with 7 busy loops on the host, then the two dump files are byte-identical.
12. Given `tests/fixtures/probe.nc` (a `G38.2` with no probe contact) on the built-in machine, then the event file has one
    `A 5` line, the dump's `alarms` is `[{ "code": 5, "time_ns": t }]` with the same t in two runs, and `firmware.status.state`
    starts with `Alarm`.
13. Given `--control c.sock`, then the socket's mode is 0600; given an existing `c.sock`, the run exits non-zero before
    starting the firmware; after the run the path is gone; `machsim-ctl dump --control missing.sock` exits non-zero with one
    line naming the path.
14. Given an event file with `A` and `F` lines, then `machsim-core` parses them (`FirmwareEvent::Alarm`, `FaultPoint`),
    applying them changes no position, and rebasing moves them like `M` and `C`; files without them parse as before.

Part B: wire faults at a line (sender: a test client with an `ok` handshake; every scenario has the settings of criterion 1)
15. Given `kind = "error"`, `line = 3`, `code = 3` and a sender writing `$110=5001`, `$111=4001`, `$112=3001`, then the
    replies are `ok`, `ok`, `error:3`, the next `$$` lists `$112=3000.000` (line 3 never reached the firmware), and the dump's
    fault has `fired` true, `effect` `"injected"`, `line` 3.
16. Given `kind = "drop"`, `line = 2`, `bytes = 4` over TCP, then the firmware receives `$111` and then the end-of-line rule of
    yq50 (the unfinished line is ended with a word the firmware rejects, its `error` swallowed), the sender's connection is
    closed by the broker, `$111` keeps its value, a new client connects, owns the machine and its first line is line 3.
17. Given the same fault over `--pty`, then the sender's reads on the old path end, stdout prints a second `pty <path>` with a
    new path, a sender opening it gets `$I` answered, and the dump's `transport.pty` is the new path.
18. Given `kind = "garble"`, `line = 2`, `mode = "flip"`, `byte = 0`, `bit = 0`, then the reply to line 2 arrives as `nk`
    (0x6F with bit 0 flipped); given `mode = "truncate"`, `byte = 1`, then the sender receives `o` without a line end, followed
    directly by the next output line; a `?` sent between line 2 and its reply is answered unchanged.
19. Given `kind = "stuck"`, `line = 4`, then lines 4 and later get no reply and do not reach the firmware, `?` is still
    answered and `!`, `~`, 0x85 are forwarded; after the sender's 0x18 the firmware's welcome line reaches it (verify the text)
    and the next line is forwarded and answered; the dump's `detail` lists how many lines were swallowed.
20. Given `kind = "reset"`, `line = 5` and a program whose line 4 is `G1 X100 F300`, then the firmware raises `ALARM:3` (the
    event file has `A 3`, the dump's `alarms` has code 3, the fault's `effect` is `"firmware"`), and line 5 is forwarded after
    the reset.
21. Given two faults with `line = 3`, a fault with `line = 0`, two triggers in one fault, no trigger, an unknown kind or a
    `garble` without `mode`, then loading fails as in criterion 2.
22. Given a `line = 50` fault and a 10-line session, then the dump lists it with `fired` false; given a fault that fired, a
    second sender session in the same run does not fire it again.
23. Given two runs of a scenario with one fault of each kind of this part and the same sender transcript, then the bytes the
    sender receives (without `?` replies) and the two dumps are byte-identical.

Part C: reset
24. Given a run in which the sender changed `$110`, moved to X 20 and fired the `line = 3` error, when `machsim-ctl reset
    --control c.sock` returns 0, then `--dump` holds that run's dump with `reason` `"reset"`; afterwards `$$` lists the
    scenario's `$110=5000.000`, `?` shows `MPos:0.000,0.000,0.000`, the event file holds only events of the new run, and the
    third line after the reset gets `error:3` again.
25. Given a TCP sender connected during the reset, then its connection stays open, it receives the firmware's welcome line,
    and it remains the owner.
26. Given `reset --scenario other.toml` with valid content, then the other scenario's settings and faults apply; given an
    invalid one, the reset is refused with the error line of criterion 2 and the running firmware, its state and the event
    file are unchanged.
27. Given a sender's own 0x18 instead, then settings it wrote stay (`$$`), fired faults stay fired, the line count goes on.
28. Given a reset while `G1 X100 F300` runs, then it completes, and twenty resets in a row leave exactly one simulator
    process, one listening socket per front end and one run directory.

Part D: fault points on the simulated clock
29. Given `kind = "reset"`, `position = { x = [50, 300] }` and `G1 X100 F300` from X 0, then the rebased event file has
    `F 0` at the tick of the first step with X at or above 50.000 (step 12 500), identical in two runs (one under load); the
    steps between `F 0` and the stop, and the `A 3` tick, are identical in both.
30. Given `kind = "garble"`, `time = 2.0` and the spike program, then the `F` event's run time is the first busy tick at or
    after 2.000 s, the garbled reply is the first `ok` or `error` after it, and both are the same in two runs.
31. Given `kind = "delay"`, `line = 3`, `delay = 1.5` and a sender that sends `?` right after line 3, then the reply to line 3
    reaches the sender before the `?` reply, the two `F` events of that fault in the raw event file are exactly 24 000 000
    ticks apart (1.5 s at 16 MHz), and at `--speed 0` the whole test uses under 2 s of CPU time; at `--speed 1` (nightly) the
    reply comes at least 1.5 s of wall time after line 3 was sent.
32. Given `error`, `drop` and `stuck` faults on `time` triggers, then each applies to the next line the sender starts after its
    `F` event (error, stuck) or at the `F` event (drop), the same in two runs.
33. Given a `time` trigger after the program's end, then its fault has `fired` false; a `position` range outside the axis
    travel, or with `lo` above `hi`, fails loading as in criterion 2.
34. Given `tests/fixtures/scenarios/points.toml` with `job = "probe-demo"`, then `machsim-core` writes the inputs file equal to
    `tests/fixtures/inputs/points.txt` byte for byte, and its probe lines are those of criterion 5.
35. Given a run with ten fault points, then the simulator's CPU time is at most 5 percent above the same run without them;
    given `machsim-ctl` killed with SIGKILL while the simulator waits at a fault point, then no simulator process remains
    after 5 s (it exits when its command pipe closes).

*(2026-12-25, lead-proposal, part D built: where the text above no longer fits is listed with its reasons in
[adrs.md](adrs.md), dated notes of 2026-12-25. In short: the inputs file is `machsim-inputs 3` (spec anjs built 1 and 2); the tap tells the broker
in the byte stream it writes, not in the event file; a `time` trigger fires at the first step at or after T (criterion 30 reads "the first step
at or after 2.000 s"); a `reset` at a fault point is handed to the firmware by the tap, with the clock stopped until the firmware has handled
it, so that criterion 29's `A 3` tick is the tick of the stop; a `delay` counts replies; `F <n>` is the fault's index in the file and at most
256 faults may stop the clock; the dump's fault entries have `time_ns` and `position`; criterion 35's CPU bound is measured on the CPU time of
the whole run, the least of three. Frage j8t0 is built with default A. Stream `format_version` stays 18.)*

## Fragen

**Frage j8t0 (ALARM)**: Issue #53 lists "an alarm" among the faults. A: only alarms the firmware itself raises: here a soft
reset in motion (`ALARM:3`), in spec anjs hard limit (`ALARM:1`), e-stop (`ALARM:10`), homing failures; probe alarms 4 and 5
and soft limits (`ALARM:2`) already work; the dump never shows an alarm the firmware did not raise (recommended: a test of
"the connector shows Alarm" stays true for the next `?`, which says `Alarm` too). B: also inject any `ALARM:<n>` text on the
wire while the firmware stays as it is (every code testable at once, but the next `?` contradicts it). Default: A.

Decided as **(Proposal)**, vetoable at the demo: the scenario references a job instead of repeating its keys; the fault
kinds' exact semantics in the table above; the line count across reconnects; a drop on a pty opens a new pty; the dump's
keys and rounding; the control socket's commands; a reset keeps sender connections.

## Links

Issue #53; Curvyo spec `3q0n-machine-setup-and-jog` (SIM-G1, SIM-G2, SIM-G3, SIM-S2); ADRs
[kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md), [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md),
[neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md), [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md),
[0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md).
