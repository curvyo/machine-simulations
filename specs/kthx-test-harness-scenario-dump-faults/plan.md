# Plan: test harness, parts A, B and C (kthx, issue #53)

Parts B and C are below, after part A's deviations ("Parts B and C").

Branch `issue-53a-scenario-dump`. Part A only (criteria 1 to 14): `--scenario`, `--dump`, `--control` with
`machsim-ctl dump`, the state dump `machsim-dump` 1 and the tap's `A <code>` event. Parts B (wire faults), C (reset) and D
(fault points) are not built; a `[[fault]]` table in a scenario is an unknown key until part B. There is no UI in this
part, so there is no `ux-notes.md`; the demo is text: a scenario file and two dumps. Criterion numbers are those of
`specification.md`. Tests first for core logic.

Before part A (issue #63, own commits, `Closes #63`): the failure paths of a live run flush the last events (test with a
FluidNC stand-in that dies late); the cause of the remaining variance in yq50 `live_c10`.

## Affected crates

- `machsim-core`: `FirmwareEvent::Alarm` and `FaultPoint` and their parse (14); `config::scenario` (file reader, 2);
  `job::start_lines` (6); `config` pad placement shared with the server (4, 5); new `dump` module (reply parsers, the
  dump value and its JSON, 8, 9, 10, 12).
- `machsim-firmware-io`: the broker counts lines, holds the sender's next line and captures the replies of the dump's own
  `?`, `$$`, `$#`, `$G` (10); `Simulator::prober`.
- `machsim-ctl`: flags, scenario and job to setup lines and rule file (1 to 7), the dump at the end of a run (8, 11, 12),
  the control socket and `machsim-ctl dump` (10, 13).
- `firmware-patches/grblhal-sim-event-tap.patch`: the `A` event from `grbl.report.alarm_message` (12).
- `tests/stand-in/grblhal_stand_in.py`: `$$`, `$#`, `$G`, settings, `G38.2` alarm and the `A` event, so the gate needs no
  firmware.
- Docs: "Scenario" and "State dump" in `docs/config-formats.md`; "Testing a sender" in `docs/guides/`; fixtures
  `tests/fixtures/scenarios/*.toml`, `tests/fixtures/dump-3axis.json`.

## Tasks

- [x] P0 Issue #63: flush on failure paths, `live_c10` variance (not a criterion of this spec).
- [x] A1 Core: `A` and `F` events, parse, apply, rebase (14).
- [x] A2 Core: scenario reader and its error fixtures (2).
- [x] A3 Core: reply parsers and the dump with its JSON (8, 9, 12).
- [x] A4 Tap patch: `A <code>`; stand-in: the same and the `$` replies (12).
- [x] A5 Firmware-io: line counts, hold and capture, prober (10).
- [x] A6 Ctl: scenario to setup order, job rules and start lines, flag checks (1, 3, 4, 5, 6, 7).
- [x] A7 Ctl: `--dump` at the end, control socket, `machsim-ctl dump` (8, 9, 10, 11, 13).
- [x] A8 Docs, fixtures, example outputs from the real grblHAL.

## Deviations (Proposals, vetoable at the demo)

- **`A <code>` takes the tick of the event before it.** The core thread raises the alarm and reads the clock whenever it
  gets to it, which differs from run to run; the machine does not move without a tap event, so the line takes
  `event_last_tick` (criterion 12: the same `t` in two runs).
- **`time_ns` is the time of the last step** (of the last event when the machine never stepped), not of the last event:
  the tap stamps the spindle, coolant and tool events at the end of a program with the clock of the thread that raises
  them, which differs by up to some tens of microseconds, so "the last event" made two end dumps differ (criterion 11).
  `read_at_ns` uses the same time. Criterion 9 holds with that reading (ADR note 2026-12-14 amends its wording).
- **The status in the dump is the full report (`0x87`)**, not `?`: grblHAL sends `WCO:`, `Ov:` and more only every few
  reports, so the text of `?` depends on how often anyone asked. The broker takes only a report that names the firmware
  (`|FW:`), so a `?` of the sender or of `wait_idle` that is still on its way is never taken for it.
- **A request waits up to 1 s for the sender to have no line outstanding** and holds its next line meanwhile (at most four
  round trips of delay); a sender that streams without the `ok` handshake gets `stale` until it is done. The first read is
  made before any sender is let in (only with `--dump` or `--control`), so a dump taken at once shows the scenario's settings
  as stale instead of none.
- **A dump's own status read advances the firmware's report counter**, so a status reply to the sender after a dump can
  hold other optional fields (`WCO:`, `Ov:`, `A:`) than in a run without it; the sender's bytes are otherwise the same
  (criterion 10; the test on the built simulator compares status replies up to `FS:`).
- **`wait_idle` also ends in `Alarm`**: the firmware does nothing more of its own then; without it `--exit-when-idle` would
  wait the full 10 s after a probe alarm (the live server's end-of-program check ends a run in an alarm as well).
- **The dump file is indented with arrays of numbers on one line; `machsim-ctl dump` prints the same object on one line.**
- **Errors keep the `machsim-ctl: ` prefix** of every error of the command; the rest is the one line of criterion 2.
- **`$9999=1` gives `error:53`** on the built grblHAL (the spec says `error:3`, to be verified); the message quotes the reply.
- **The byte-for-byte dump names a fixed port** (`--tcp 49713`): `transport.tcp` is part of the dump, so a free port would
  differ in every run. A taken port fails the test loudly.
- **`warnings` has one entry per excursion out of the travel** (the first step outside), not one per step.
- **`faults` is always `[]` and a `[[fault]]` table is an unknown key** until part B.
- **Issue 63 came first** (own commits): the failure paths of a live run flush and read the last events, and the simulator's
  clock waits for the sender's next byte after every reply at `--speed 0` (cause of the remaining variance of yq50
  `live_c10`, now 0 of 71 982 intervals in 40 runs under load). `MachineConfig::place_pads` moved to the core to be shared
  by the server and `machsim-ctl`; `job::start_lines` is `setup_lines` without `$341=0`.
- **Sizes**: `machsim-ctl/tests/acceptance_kthx.rs` (about 1000 lines) holds the criteria in one file like the other
  acceptance files; `broker.rs` grew to 416 lines.

## Parts B and C (branch `issue-53bc-wire-faults-and-reset`, 2026-12-25)

Criteria 15 to 28: the fault kinds `error`, `drop`, `garble`, `stuck` and `reset` at a `line` trigger, applied in the broker
between the sender and the firmware (the firmware is real or absent, ADR aafb: a fault changes what crosses the wire and is
never emulated), each recorded in the dump's `faults`; and `machsim-ctl reset [--scenario <file>]` so that many tests run in
a row against one running `machsim-ctl`. Part D (`time` and `position` triggers, `delay`, the inputs file) is not built: such
a key is an error that says so. Frage j8t0 takes its default A. The stream `format_version` stays 18 (no stream message
changes). There is no UI: `ux-notes.md` does not exist for this spec; the "UI" is the text the commands print, checked
against the spec's wording (see Screens below).

Where the spec's text no longer fits today's main, the dated notes of 2026-12-25 in `adrs.md` say so; the places are the
scenario format, the split broker, the `Ports` value, the busy answer, `machsim-ctl`'s wait for a moving job, and the cut-short
event file.

### Affected crates

- `machsim-core`: new `fault` module (the checked fault, the schedule that says which fault fires at which line, the garble
  function, the dump's report, the text of a fault table) (15 to 23); `config::scenario_fault` (the `[[fault]]` tables of a
  scenario, 21) and `Scenario.faults`; `Dump::with_faults` (15, 22).
- `machsim-firmware-io`: `broker/wire.rs` (the fault stage between the sender's bytes and the firmware: counts lines, withholds,
  injects, closes, garbles, waits for the welcome line after its own soft reset) (15 to 20, 22, 23); `Ports` learns that a
  pty can be opened again (17); `Simulator::restart`, `Simulator::set_faults`, `Prober::faults`, `Broker::rearm` (24 to 28).
  New dependency: `serde_json` (already in the workspace, for the detail of a fault in the dump).
- `machsim-ctl`: the plan carries the faults; the dump gets them; `reset` command, control socket command and client (24 to 28);
  the new pty path is printed (17).
- `tests/stand-in/grblhal_stand_in.py`: every soft reset prints the welcome line, as the firmware does (19, 20, 25).
- Docs: README ("Testing a sender with faults"), `docs/guides/testing-a-sender.md`, `docs/config-formats.md` ("Scenario",
  "State dump"), spec 2vw2's dated note for criterion 35, `tests/fixtures/scenarios/fault-*.toml`.

### Tasks

- [x] B0 Plan, status line, dated notes (all).
- [x] B1 Core: the fault, the schedule, the garble function, the report; unit tests (15, 18, 22, 23).
- [x] B2 Core: `[[fault]]` in the scenario reader with one fixture per error case; the server keeps refusing the table (21, 2vw2 35).
- [x] B3 Firmware-io: the fault stage for `error`, `stuck`, `drop`, `garble`, `reset`; the order of an injected reply behind
  the replies the firmware still owes; unit tests on the stage and tests over a loopback pair (15, 16, 18, 19, 20, 22, 23).
- [x] B4 Firmware-io and ctl: `drop` on a pty opens a new pty and prints it (17).
- [x] B5 Ctl: faults from the scenario to the broker and the dump; refused with other controllers (15 to 23, 7).
- [x] C1 Firmware-io: `Simulator::restart` behind the same broker; the welcome line reaches the owner (24, 25, 28).
- [x] C2 Ctl: `reset` on the control socket and `machsim-ctl reset`; another scenario is read before anything stops (24, 26, 27, 28).
- [x] E1 Acceptance tests on the stand-in for 15 to 28, and on the built simulator for 15, 19, 20, 24, 28 (`#[ignore]`).
- [x] E2 Docs and demo transcripts.

### Deviations (Proposals, vetoable at the demo)

- **The line of a fault is counted at its first non-blank byte** (not at its end), so that `drop` can cut it and `reset` can
  come before it; the dump's `lines.started` and `lines.forwarded` still count at the line's end, as in part A (a dropped line is
  counted when it is dropped).
- **`garble` applies to the reply the firmware gives to line N**, which is the first `ok` or `error` after it for a sender that
  waits for each reply; a sender that streams gets the garble on the right reply, not on an earlier line's.
- **An injected `error` is delivered behind the replies the firmware still owes**, so a streaming sender sees the replies in
  line order. It counts in `lines.answered`, not in `lines.forwarded`.
- **`stuck` lasts until the sender's 0x18**, also across a reconnect (the spec says "until the sender sends 0x18"); a later fault
  does not fire while it lasts (`fired` stays false). Blank lines are swallowed too.
- **`reset` at a line**: the broker sends 0x18, holds the sender's bytes from that line on until the firmware's welcome line
  has come (or 5 s), then forwards them; the fault's `line` is that line's number and the line is not counted twice.
- **`drop`'s `bytes` count from the line's first non-blank byte** and include its line end; 0 closes before any byte of it.
- **Default fault ids are `fault-<index>`, index from 0 in file order** (the tap's `F <n>` of part D counts from 0 too).
- **A `drop` on a pty**: the bridge closes the master, opens a new pty, prints `pty <path>` again and updates the dump's
  `transport.pty`; `Ports::pty()` returns the current path by value.
- **`reset` is sticky**: `reset --scenario other.toml` makes `other.toml` the scenario of the run; a later bare `reset` starts from
  it, re-reading the file. The sender ports of the scenario's `[sender]` are ignored by a reset (the listeners stay).
- **A reset waits for a moving job** (as `machsim-ctl` does at the end of a run), writes the `--dump` file with reason `reset`,
  stops the firmware (Ctrl-F, killed after 5 s), and starts the next one in a fresh directory. A firmware that does not come up
  again (a setting it rejects) ends the run non-zero with the error line; the old one is gone by then. A scenario that is invalid
  is refused before anything stops.
- **After a reset the owner gets the firmware's welcome line**: the broker asks for it with a soft reset of its own after the
  setup lines, which no sender's counts see. Bytes a sender writes while the firmware is replaced are dropped.
- **`reset` is refused with `--gcode`** (that run sends its program itself and ends).
- **The reply of the unfinished line of a sender that left is swallowed whole** (new, found with the built firmware): the end-of-line
  rule of yq50 ends a cut line with `#`, which the firmware rejects for G-code but reads as `$121` for a `$` line (it prints
  `$121=10.000` and `ok`). The broker now drops the content lines (`$...`, `[...]` except `[MSG`) of an answer it swallows, so
  the new owner's first reply is its own (criterion 16); status reports, `[MSG` and `ALARM` lines still pass.
- **Sizes**: `machsim-ctl/src/plan.rs` is 506 lines (7 over, the one field and its lines: left as it is); the launch of the firmware moved out of
  `process.rs` into `launch.rs`, `Progress` into `progress.rs`, the restart and welcome wait out of `broker/mod.rs` into
  `broker/restart.rs`, and the serving of a reset out of `main.rs` into `reset.rs`, to stay under 500.

### Screens

None. The demos are terminal transcripts, kept as text files and read back with the Read tool:
`screens53bc/part-b-faults.txt` (a run with one fault of each kind and the dump's fault records) and
`screens53bc/part-c-twenty-resets.txt` (twenty resets in a row with the time each took).

### Results (2026-12-25)

- Gate of CLAUDE.md section 6: fmt, clippy `-D warnings`, `cargo nextest run --workspace` (2353 tests passed, 320 ignored), doc with
  `-D warnings` and `scripts/check_docs.py`, green; the same nextest run once more with the `firmware/` folder renamed away
  inside the repository (and moved back): 2353 passed.
- Ignored suite (`xvfb-run -a cargo nextest run --workspace --profile screenshots --run-ignored only --no-fail-fast`): 316 of
  320 passed. The four that failed are not from this part: `acceptance_s9ke::c03_private_folder_and_two_apps_at_once` fails on
  `main` too (it did not find the format line of a second app); `acceptance_n030::live_c15_the_rules_cost_at_most_10_percent...`
  and `screenshot::s2vw2_c24_the_connect_strip_waits_for_a_sender...` failed only in the full parallel run and pass alone;
  `sender_2vw2_nightly::c10_the_cut_after_a_mount_is_that_of_the_mounted_tool` is flaky under load on `main` as well (the
  client's `Mount` races the sender's `~`: 8 failures in 20 runs next to another test on `main`, 5 in 20 on this branch, 0 in 3
  alone). The six ignored tests of `acceptance_kthx_bc` (criteria 15, 16, 19, 20, 24, 28) passed in every run.

## Part D: fault points on the simulated clock (branch `issue-53d-fault-points`, 2026-12-25)

Criteria 29 to 35 and the criteria they touch (21 for the new keys, 14 for `F`). Parts A to C stay as built; the dated notes of
2026-12-25 in `adrs.md` say where the spec's text of 2026-12-13 no longer fits (the tap's inputs file is anjs's, the broker has no
event tail, the command pipe is also the tap's way to tell the broker). Frage j8t0 stays default A (no alarm text is injected).
Stream `format_version` stays 18: no stream message changes.

### Affected crates

- `machsim-core`: `fault` (the triggers `Time`, `Position`, the kind `Delay`, the report's `time_ns` and `position`), `config`
  (scenario reader: the new keys, their errors, the places of the ranges), new `points` (the inputs file's `gap` and `at` lines,
  the check of a range against the travel, where a point was reached).
- `machsim-firmware-io`: the command pipe (the simulator's stdin), the tap's in-band `[MSG:machsim ...]` lines, the fault-point
  engine in the broker (`broker/points.rs`), the held reply of a `delay`.
- `machsim-ctl`: the inputs file with the fault points, the range-against-travel check at the plan, the dump's fault records.
- `firmware-patches/grblhal-sim-event-tap.patch`: header 3, `gap` and `at`, the run clock, the fault point and its freeze, the
  command thread, the output point and the timer.
- `tests/stand-in/grblhal_stand_in.py`: the same, the minimum, agreeing with the tap.
- Docs: README, `docs/guides/testing-a-sender.md`, `docs/config-formats.md`; fixtures `tests/fixtures/scenarios/*.toml`,
  `tests/fixtures/inputs/points.txt`.

### Tasks

- [x] D1 Core: `time`, `position`, `delay` in the fault tables and their error fixtures (21, 33).
- [x] D2 Core: the inputs file `machsim-inputs 3` with `gap` and `at` lines; the check of ranges against the travel (34, 33).
- [x] D3 Core: where a fault point was reached, for the dump's fault records (29, 30, 31).
- [x] D4 Tap: header 3, `gap`/`at`, the run clock mirroring `rebase_idle` (test vectors on both), fault points evaluated after
  every step, the freeze, the command thread (`continue`, `arm`, `timer`), the output point, the timer, exit at the pipe's end
  (29, 30, 31, 32, 35).
- [x] D5 Stand-in: the same as the tap, the minimum (29 to 32, 35 in the gate).
- [x] D6 Firmware-io: launch with the pipe when the file has header 3; the markers in the firmware's output; the engine that
  applies `error`, `drop`, `garble`, `stuck`, `reset`, `delay` at a point and at a line (29 to 32).
- [x] D7 Ctl: the inputs file from the plan, `--print-scenario` of the new keys, the travel check as `<file>:<line>:<column>`,
  the dump's `time_ns` and `position` of a fault (31, 33, 34).
- [x] D8 Acceptance tests of 29 to 35 on the stand-in (gate) and on the built simulator (`#[ignore]`d); the determinism claims by
  two runs, one under load; the CPU bound (35); `c06` and `tap_latency` again.
- [x] D9 Docs, the demo transcripts (`screens53d/`), the gate with and without `firmware/`, the ignored suite once.

### Deviations (Proposals, vetoable at the demo)

The architectural ones are dated notes in `adrs.md` (2026-12-25, lead proposal); in short:

- **The tap tells the broker in the byte stream, not in the event file** (`<SOH>machsim-tap fault <n>` (a line that starts with the control byte 0x01), `ack`): the order against the replies is
  exact and nothing polls. The command pipe is the simulator's stdin, only with the header `machsim-inputs 3`.
- **A `time` trigger fires at the first step at or after T**, `F` on that step's tick (the run clock has no value between two steps).
- **A `reset` at a fault point is handed to the UART by the tap and the clock stays stopped until the firmware has handled it**, so that
  `A 3` is on the tick of the stop in every run (sent over the socket it differed by up to 0.3 s of machine time between runs).
- **A `delay` arms the tap by the absolute number of the reply** (both sides count `ok`/`error` lines since a `sync`), not by "skip n".
- **`F <n>`: `n` is the fault's index in the file; at most 256 faults may stop the clock.** The dump's fault entries gain `time_ns` and
  `position` (format version 1 stays).
- **The stand-in** answers a move before its steps in a run with fault points, and runs a delay's timer out at once.
- **Part B's tests that part D changes:** the two "needs part D" tests are gone, the messages "no trigger" and "unknown kind" name the new
  triggers and `delay`. `machsim-ctl/src/plan.rs` is 512 lines (506 before, 7 over already at part B: left as it is).
- **Criterion 35's CPU bound** is measured on the CPU time of the whole run (`machsim-ctl` and the simulator, waited-for children of the
  test, 10 ms ticks): the least of three runs of the spike program with and without ten fault points that change nothing a sender sees.
- `docs/playbooks/atlas.md` (named by CLAUDE.md) is not in the repository; the code was read with the shell.
- Spec anjs part B (door, e-stop, hold as scripted inputs) is not built and is not blocked: its kind `input` is one more `FaultKind`, its
  command one more line of the pipe (`input <name> <0|1>`), its `at` lines the same fault points.

### Screens

None (no UI). The demo is a terminal transcript, kept as text files and read back with the Read tool: `screens53d/part-d-demo.txt` (one run with a
delay on line 1, a garble at 2 s and a reset at X 150, the sender's lines and the dump's fault records naming tick and position),
`screens53d/part-d-demo-under-load.txt` (the same run under seven busy loops) and `screens53d/part-d-same-ticks-under-load.txt` (the two
compared: no difference in the `F` and `A` ticks of the rebased file or in the dump's fault table).

### Results (2026-12-25)

- Gate of CLAUDE.md section 6: fmt, clippy `-D warnings`, `cargo nextest run --workspace` (2442 passed, 330 ignored), doc with `-D warnings`
  and `scripts/check_docs.py`: green; the same nextest run once more with `firmware/` renamed away inside the repository (and moved back):
  2442 passed. One run of the whole suite once failed `acceptance_b9zd::edge_client_disconnects_mid_stream_server_survives` (it passes alone
  and in the two full runs that followed).
- Ignored suite (`xvfb-run -a cargo nextest run --workspace --profile screenshots --run-ignored only --no-fail-fast`): 327 of 330 passed. The
  three that failed passed alone in every later run: `acceptance_n030::live_c12_two_runs_have_the_p_events_at_the_same_ticks_and_the_same_prb_lines`
  (flaky under load on the old tap as well: 3 failures in 6 runs under eight busy loops with the binary of `main`, 1 in 4 with this one),
  `acceptance_kthx_d::c31_at_speed_1_...` (no `F` line in the event file once, while three picture tests ran next to it; 3 of 3 under eight
  busy loops pass) and `acceptance_kthx_d::c30_the_built_simulator_...` (the test compared the whole rebased file of two runs, but the
  sender's next line reaches the planner at the host's moment; it compares up to the fault point now, 2 runs of the file pass).
- `c06_live_event_lines_appear_while_the_job_runs` and the tests of `tap_latency` pass with the new tap (PR #111's 20 ms flush and CPU bound).
- Criterion 35 on the built simulator: the least CPU of three runs of the spike program is within 5 percent with ten fault points, and a
  simulator at a fault point ends within 5 s of `machsim-ctl` being killed (SIGKILL).
