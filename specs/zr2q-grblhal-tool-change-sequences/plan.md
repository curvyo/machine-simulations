# Plan: grblHAL tool-change sequences (zr2q, issue #55), part A-i

Branch `issue-55a1-mode3-touch-off` (from `issue-55-atc-spec`). Part A-i only: the real grblHAL's tool change with automatic
touch-off, `$341=3`, happy path. A-ii (pin `probe`, alarms), A-iii (messages, modes 1 and 2) and part B (macro) are not in
this branch. Criterion numbers are those of `specification.md`; the dated notes of ADRs aafb, neer and kjrm and
`adrs.md` D1 to D9 are the source of every choice below. There is no `ux-notes.md`: part A-i adds no screen; the app plays
the events like any other run (see "Validation").

## Affected crates

- `firmware-patches/grblhal-sim-event-tap.patch`: `busy()` and the idle mark for the `Tool` state of modes 1 to 3, the hook
  `grbl.on_probe_toolsetter`, the `U` line, the `R` stretch.
- `machsim-core`: `event`/`parse`/`state`/`probe` (`Mounted`, the `U` line, `transitions`), `config` (`touch_off_z`), new module
  `tool_change` (the effective `$341`, the `G10 L2 P9` line, the refusals).
- `machsim-firmware-io`: `sender` (0xA3 before `~`: `ToolEnd`, `send_program_with`, `send_program_held_with`).
- `machsim-ctl`, `machsim-server`: the setup line, the checks with file, line and column, the sender's end of a tool change,
  the refusal of `$341` 1 and 2 for a program.
- `config/machines/limits-setter-router.toml`, `tests/fixtures/tool-change-mode3.nc`, `tests/fixtures/`, the stand-in,
  `README.md`, `docs/guides/testing-a-sender.md`, `docs/config-formats.md`.

No new crate, no new dependency, stream `format_version` stays 18 (`U` is an event-file line, not a stream message).

## Tasks

- [x] T1 (criterion 1, first task, before any other work) Measure whether a mode 3 touch-off is the same in two runs, one under
  load; apply the fallback when it is not; measure again (numbers below).
- [x] T2 (criteria 3, 5) Tap: hook `on_probe_toolsetter`, `U` line, pending tool switched at the probe start, end call at once.
- [x] T3 (criterion 3) Tap: `R tool` once from entering `Tool` until the end call, then `R idle`.
- [x] T4 (criteria 3, 5) Core: `FirmwareEvent::Mounted`, the `U` parser, `probe::transitions` with the latest `Mounted` or
  `ToolChanged`.
- [x] T5 (criterion 6) Machine file key `[tool_setter] touch_off_z` (range check with file, line, column); `tool_change`
  module: effective `$341`, `G10 L2 P9 X<x> Y<y> Z<touch_off_z>`; `machsim-ctl` and `machsim-server` send it after the
  settings; refusals (no setter, no key, magazine without macro) name the `$341` setting's file, line and column
  (`machsim-ctl` and, at load, `machsim-server`; a later `Configure` of the server is refused at `Start` in one line).
- [x] T6 (criteria 7, 9, 11) Sender: 0xA3 then `~` only for `$341=3`, `~` alone otherwise (byte for byte as before); a
  program with `$341` 1 or 2 is refused in one line (`machsim-ctl run --gcode`, the server's `Start`).
- [x] T7 (criteria 2, 3, 4, 5, 6, 10, 11) Real-simulator tests `machsim-ctl/tests/acceptance_zr2q_a1.rs` (`#[ignore]`);
  default-suite tests on the stand-in (0xA3 logged in `.realtime`) and on the recorded run
  `tests/fixtures/tool-change-mode3.*`.
- [x] T8 (criterion 9) Guards of `adrs.md` run, not rewritten; recordings and event files of mode 0 unchanged.
- [x] T9 (criterion 26, A-i part) README, testing guide section "Tool changes (spec zr2q)", `docs/config-formats.md`,
  fixtures README.
- [x] T10 Gate, gate without `firmware/`, ignored suite, screenshots.

## Criteria

| Criterion | Task | Where it is tested |
|---|---|---|
| 1 | T1 | `acceptance_zr2q_a1::c01_*` (ignored; two runs, one under eight busy loops) |
| 2 | T7 | `c02_*` (ignored): `error:46`, no step, MPos unchanged |
| 3 | T2, T3, T7 | `c03_*` (ignored), `tool_change_zr2q::criterion_3_*` (recorded run, default suite) |
| 4 | T7 | `c04_*` (ignored): T1 72.5, T2 32.5, `TLO` +40.000 with `touch_off_z -15`, `$342=60` (the example's -40 is `ALARM:4` for T1) |
| 5 | T2, T4 | `c05_*` (ignored), `tool_change_zr2q::criterion_5_*` (recorded run), `criterion_5_a_u_event_*` |
| 6 | T5 | `tool_change_zr2q::criterion_6_*`, `plan::tests::zr2q_criterion_6_*`, `c06_*` (stand-in and real) |
| 7 | T6 | `sender::tests::a_touch_off_gets_0xa3_before_the_tilde`, `c06_c07_*`, `c07_a_program_*` |
| 8 | T5 | `tool_change_zr2q::criterion_8_*`, `plan::tests::zr2q_criterion_6_and_8_*` |
| 9 | T8 | the guards of `adrs.md` (gate and ignored suite) |
| 10 | T7 | `c10_*` (ignored, characterisation) |
| 11 | T7 | `c11_*` (ignored, characterisation) |

## Criterion 1: the measurement (first task)

Test sender: `$H`, `G10 L2 P9 X250 Y150 Z-40`, `G90 G0 X100 Y60 Z-20`, `T2 M6`, `?` until `Tool`, 0xA3, `~`, `?` until
`Idle`; `--speed 0 --rebased`; the second run beside 12 busy loops (`sh -c 'while :; do :; done'`). Compared: the rebased `P`,
`R`, `U` and `T` lines, the number of steps, the position after the last step. Setter pad with its top at Z -60 for the
first rounds (the tool of the probe model was still tool 0), at Z -90 with the `U` line.

1. **The tap as it was** (`busy()` counts `Tool` as standing): quiet `P 1` 1 402 606 521, `P 0` 1 413 630 652, `P 1`
   1 518 635 391, `P 0` 1 536 573 535, `T 2` 2 030 908 063; loaded `P 0` 1 413 637 731, `P 1` 1 518 642 470, `P 0`
   1 520 895 854, `T 2` 2 015 230 382. Steps 233 312 and the end position (-12 500, -10 000, 7 500 steps from the start) equal,
   the ticks differ: **the runs differ.**
2. **Fallback of the spec** (`Tool` in modes 1 to 3 treated like homing: busy while stepping or a delay is pending, the idle
   mark at the steppers' stop): equal in 14 of 15 pairs (12 busy loops); the fifteenth differed by one idle gap (15 660 553 ticks) in `T 2`
   (2 046 572 637 against 2 031 013 002). The state machine passes idle and run between two batches of the handler's moves
   (`state_await_toolchanged` ends with `state_set(IDLE)` on every cycle start, `R tool`, `R idle` pairs in the file), and a
   `SysTick` that fell into such a moment wrote a host-dependent `I 1`.
3. **Fallback with the handler's span** (a flag from the hook's first call at the touch-off until its end call; inside it
   busy only while stepping or a delay is pending; the idle mark at every stop of the steppers): the `P 0` ticks fell on
   three values, differing by one idle gap (15.66 M ticks): a probe's stop leaves its block planned, which an idle mark
   conditioned on an empty planner skipped. Without that condition (a mark at every stop of the steppers inside the span):
   see below.
4. **Final tap**: the same two runs, one beside eight busy loops (the committed test): 24 of 24 runs in a row equal (and the
   quiet run is the same tick for tick as the recording in `tests/fixtures`, recorded twice).

The fallback of the spec holds in the form of item 4; it is not a stop for the lead. The tap's other properties are
untouched (whole-line flushes, the 20 ms step flush in a paced run, the CPU bounds, the stepper pace, the held-line rule, the
forgery rule, the rest rule for inputs: `sim_tap_rest` writes its mark by the same `busy()`).

## Validation

Gate of CLAUDE.md §6 into a file, once more with `firmware/` renamed away inside the repository (the CI runner has none); the
`#[ignore]` suite once with `--no-fail-fast` under `xvfb-run`; the demo in `tool-change-mode3` as a text file and a picture of
the app (scratchpad `screens55a1/`).

## Result

- Gate of CLAUDE.md §6: fmt, clippy, doc, `check_docs.py` clean; nextest 2536 passed, also with `firmware/` renamed away.
- Ignored suite (`xvfb-run -a cargo nextest run --workspace --profile screenshots --run-ignored only --no-fail-fast`): 380 of 381
  passed. The one failure, `c24_a_door_that_never_fires_costs_no_more_than_5_percent_cpu` (a 60 s read of the sender timed out), is
  not from this branch: the c24 tests of anjs part B hang in about 1 run of 10 on `main`'s tap too (2 of 20 runs of
  `c24_a_door_input_that_never_fires_costs...` with `main`'s patch rebuilt, 2 of 12 with this branch's); alone they pass. A
  separate issue.
- Screenshots and the demo as text: scratchpad of the session, `screens55a1/` (the terminal output of the demo with the event
  lines of a quiet run and of a run beside eight busy loops, identical; the app at the first contact of the probe).
- Deviations (Proposals): no `ux-notes.md` exists for zr2q, so the picture was checked against the design system and the n030
  pictures; the server's refusal for `touch_off_z` and the magazine names file, line and column at load (review fix); the demo program is `tests/fixtures/tool-change-mode3.nc`, not in
  `config/programs/` (the folder is listed by tests).


---

# Plan: part A-ii, the setter fails (branch `issue-55a2-setter-failures`, from `main` after PR #124)

Part A-ii only: the pin `probe` of the fault kind `input` (criteria 12 to 15). A-iii (`W`, `messages`, modes 1 and 2) and part B
(macro) are not in this branch. Criterion numbers are those of `specification.md`; `adrs.md` D3 and D4 are the source of every
choice below. No `ux-notes.md` exists and none is needed: A-ii adds no screen; the app plays the events (`P`, `A`, `R alarm`) like
any other run (see "Validation").

## Affected crates

- `firmware-patches/grblhal-sim-event-tap.patch`: the forced level of the probe input (`probe_force`), the pin `probe` in the pipe
  command `input probe <on|off|auto> [<n>]`; the change goes through `probe_update` (a `P` line, the probe barrier), the press
  at a line through the existing press thread (the rest rule, no input overtakes the sender's earlier bytes).
- `machsim-core`: `pin` (`Pin::Probe`, not a control input), `fault` (`Level` replaces `on: bool` in `FaultKind::Input`),
  `config/scenario_fault` (levels, refusals with file, line and column).
- `machsim-firmware-io`: `broker` (`press`, `points`, `line_fault`: the level word travels as `on`, `off` or `auto`).
- `tests/stand-in/grblhal_stand_in.py`: the pin `probe` and a `G38` that starts closed (`ALARM:4`), for the default suite.
- Fixtures `tests/fixtures/scenarios/tool-change-probe-*.toml`, `bad-fault-probe-*.toml`, `tool-change-fail.nc` and the recorded
  runs `tests/fixtures/tool-change-probe-{closed,open,box}.*`; `README.md`, `docs/guides/testing-a-sender.md`,
  `docs/config-formats.md`.

No new crate, no new dependency, no new fault kind, no second channel; the inputs file is unchanged (an `input` fault already
makes header 4); stream `format_version` stays 18; dump `format_version` stays 1 (the `detail` of an `input` fault takes the
level `auto`).

## Tasks

- [x] T1 (criterion 12) Tap: `probe_force`, `input probe <on|off|auto>` at a fault point and `input probe <level> <n>` at a line;
  rebuild with `scripts/build_grblhal.sh`.
- [x] T2 (criteria 12, 14, 15) Core: `Pin::Probe`, `Level`, scenario parsing (`auto` for the probe only, no `duration`), the printed
  scenario, the detail of the fault in the dump; broker: the command word.
- [x] T3 (criterion 12) Stand-in: the pin, `P` lines, `Pn:P`, `G38` with a closed probe.
- [x] T4 (criteria 12, 13, 15) Recorded runs of the real firmware (closed, open, box) and their default-suite tests on the core.
- [x] T5 (criteria 12, 13, 14, 15) Real-simulator tests `machsim-ctl/tests/acceptance_zr2q_a2.rs` (`#[ignore]`d): the two failures
  twice (one under load), the order of `U`, `A`, `U`; the recovery by soft reset and the characterisation of `$X` alone; the box.
- [x] T6 (criterion 15) Default-suite tests of the refusals (`bad-fault-probe-*`, controller) and of the stand-in run.
- [x] T7 (criterion 26, A-ii part) README, testing guide ("when the setter fails"), `docs/config-formats.md`, fixtures README.
- [x] T8 Gate, gate without `firmware/`, ignored suite, screenshots.

## Criteria

| Criterion | Task | Where it is tested |
|---|---|---|
| 12 | T1, T2, T4, T5 | `tool_change_zr2q_a2::criterion_12_*` (recorded), `acceptance_zr2q_a2::c12_*` (ignored, two runs) |
| 13 | T4, T5 | `tool_change_zr2q_a2::criterion_13_*` (recorded), `acceptance_zr2q_a2::c13_*` (ignored) |
| 14 | T5 | `acceptance_zr2q_a2::c14_*` (ignored; the characterisation is marked) |
| 15 | T2, T4, T6 | `scenario_zr2q_a2::criterion_15_*`, `tool_change_zr2q_a2::criterion_15_*`, `acceptance_zr2q_a2::c15_*` |

## Validation

Gate of CLAUDE.md §6 into a file, once more with `firmware/` renamed away inside the repository; the `#[ignore]` suite once with
`--no-fail-fast` under `xvfb-run`; the demo as text files and a picture of the app in the alarm state (scratchpad `screens55a2/`).

## Result (part A-ii)

- Criteria 12, 13, 14, 15 done: tests `acceptance_zr2q_a2` (7 ignored on the built simulator, 5 default on the stand-in), the recorded runs
  `tool-change-probe-{closed,open,box}` on the core. The four real determinism claims (closed, open, box; two runs, one beside eight
  busy loops) passed 5 of 5 runs in a row.
- Gate of CLAUDE.md §6: fmt, clippy, doc, `check_docs.py` clean; nextest 2568 passed, also with `firmware/` renamed away.
  Ignored suite (`--no-fail-fast`): 407 of 408 passed; the one failure, `repeated_error::the_unpatched_firmware_repeats_the_error_too`,
  runs the separate *unpatched* simulator build and fails on its first reply (`error:7` before the expected list); it does not
  touch the tap and is not from this branch.
- Deviations (Proposals):
  1. `Level` replaces the `on: bool` of `FaultKind::Input` (needed for `auto`); the struct literals in four existing test files and
     the pin message assertion in two (it lists `probe` now) were adapted, nothing else in those tests changed.
  2. The tap's rest rule now treats the core's tool change as running from the sender's cycle start until the hook's end call
     (found by criterion 12: under load a `line` fault behind `T1 M6` fell into the pending touch-off).
  3. Two-run comparisons compare the `R` lines and `states` before the first `tool` by name only: the `run` line of a move that
     the next program line (`T2 M6`, with its `M 0`/`C 0` events) follows is stamped by the grbl thread and differs by about
     9 ms of machine time between runs; it does so on `main` too (a never-firing `door` fault, 5 of 6 runs). The change itself is
     compared tick for tick. Not fixed here: it is how the tap stamps the grbl thread's own events during idle.
  4. Criterion 14's last clause (`G0 Z-10` moves X, Y back to those of the `M6`) is not what the firmware does here: after `$X`
     alone the next change ends with `T 2` at the retract height and a `G0 Z-10` moves Z only. The test pins that.
  5. Line triggers count from a soft reset again but fire once, so the "auto" fault of the recovery example is at line 5.


---

# Plan: part A-iii, the firmware's messages and the manual modes (branch `issue-55a3-messages-modes`, from `main` after PR #125)

Part A-iii only: criteria 16 and 17 and the A-iii part of 26 (issue #55). Part B (macro, `-d`, `changer`) and part C are not in this
branch. Criterion numbers are those of
`specification.md`; `adrs.md` D2, D5 and D6 and every dated note (the new one of 2026-12-27 included) are the source of every choice.
No `ux-notes.md` exists and none is needed: A-iii adds no screen; the app plays the events like any other run and ignores `W`.

## Affected crates

- `firmware-patches/grblhal-sim-event-tap.patch`: the wire reader `sim_tap_wire_byte` (called first in `sim_socket_out`), the `W`
  line (200 bytes of text, everything that is not text written as U+FFFD, whole line, flushed, the tick of the line before it).
- `machsim-core`: `FirmwareEvent::Message { at, text }` (no `Copy` any more), `parse` (the `W` line, `MESSAGE_MAX_BYTES`,
  `MessageTooLong`, `MessageControl`, `decode_event_bytes`), `dump` (`messages`).
- `machsim-firmware-io`: `rebase` (a `W` line moves like an alarm and keeps its text exactly).
- `machsim-ctl`, `machsim-server`: the event file is read as bytes and decoded lossy (`machsim-ctl run --dump/--rebased`, `--events`
  playback, the live follower), so a text with bytes that are not UTF-8 cannot stop a reader.
- `tests/stand-in/grblhal_stand_in.py` (the `W` line in modes 1 to 3, as the tap), scenarios `tool-change-mode{1,2}.toml`, the
  recordings `tool-change-mode{1,2}.*` and the re-recorded `tool-change-mode3.*`, `tests/support/record_manual_tool_change.py`
  and `tap_wire_check.py`, `README.md`, `docs/guides/testing-a-sender.md`, `docs/config-formats.md`, fixtures README.

No new crate, no new dependency, stream `format_version` stays 18 (the stream carries no message, see the dated note in `adrs.md`),
dump `format_version` stays 1 (`messages` is a new key left out when empty), no file format of the machine, scenario or inputs changes.

## Tasks

- [x] T1 (criteria 16, 17, first) Read the texts from the firmware source (`tool_change.c`, `messages.c`) and from real runs of
  modes 1, 2 and 3 on this build (the criteria record them); no text comes from our code.
- [x] T2 (criterion 16) Tap: `sim_tap_wire_byte`, the `W` line only while `settings.tool_change.mode` is 1 to 3 or the firmware
  reports an ATC; rebuild with `scripts/build_grblhal.sh`.
- [x] T3 (criterion 16) Core, tests first: the `W` parser (golden and error tests), `FirmwareEvent::Message`, dump `messages`,
  `decode_event_bytes`; the readers of the event file decode lossy.
- [x] T4 (criterion 16) Rebase tool keeps `W` text exactly; stand-in writes `W` in modes 1 to 3.
- [x] T5 (criterion 16) Untrusted text: bounded (200 bytes), no newline or control byte, bytes that are not UTF-8; the cases of a
  message in several writes, two in one write, across a soft reset and in a fast stream (real simulator, `acceptance_zr2q_a3`, and the
  tap's own code in `tap_wire_check.py`).
- [x] T6 (criterion 17) Test sender for `$341=1` and `2` over TCP (`acceptance_zr2q_a3_modes`): early `~`, `$TPW`, the prompt, the final
  `~`, `T 2`; `$TPW` that touches nothing (characterisation); two runs, one under load.
- [x] T7 (criteria 16, 17) Recordings: `tool-change-mode3.*` re-recorded, `tool-change-mode{1,2}.*` recorded (events, dump, transcript);
  default-suite tests on them (`messages_zr2q_a3`).
- [x] T8 (criterion 26, A-iii part) README, testing guide ("The firmware's messages", "Modes 1 and 2 step by step"),
  `docs/config-formats.md` (dump key `messages`, event tag `W`), fixtures README, spec status, dated note in `adrs.md`.
- [x] T9 Gate, gate without `firmware/`, ignored suite, the demo as text files (scratchpad `screens55a3/`).

## Criteria

| Criterion | Task | Where it is tested |
|---|---|---|
| 16 | T2 to T5, T7 | `messages_zr2q_a3::criterion_16_*` (recorded, default), `acceptance_zr2q_a3::c16_*` (nine: seven ignored on the built simulator, two default on the stand-in) |
| 16, text rules | T3, T5 | `messages_zr2q_a3` (parser, dump, bytes), `rebase::tests::a_message_*`, `acceptance_zr2q_a3::c16_a_message_*`, `c16_bytes_*`, `c16_a_fast_stream_*`, `c16_a_soft_reset_*`, `c16_the_taps_reader_*` |
| 17 | T6, T7 | `messages_zr2q_a3::criterion_17_*` (recorded, default), `acceptance_zr2q_a3_modes::c17_*` (ignored; two runs) |
| 17, fact 5 | T6 | `acceptance_zr2q_a3_modes::c17_characterisation_a_probe_that_touches_nothing_*` (ignored), `criterion_17_a_probe_that_touches_nothing_*` (recorded) |
| 26 (A-iii part) | T8 | `python3 -I scripts/check_docs.py` |

## What the firmware printed (read 2026-12-27, this build)

Source: `tool_change.c:216-219, 362-370` (the early `~`), `:591-659` (`$TPW`), `messages.c:45, 47`, `report.c:250-253`. Runs: the
built simulator, a test sender over TCP (`tests/support/record_manual_tool_change.py`, transcripts in `tests/fixtures`).

| Step | Mode 1 | Mode 2 |
|---|---|---|
| end of `$H` | `[MSG:]` | `[MSG:]` |
| `T2 M6`, `?` | `Tool`, X 100 Y 60, Z 0 | `Tool`, X 250 Y 150 Z -40 (G59.3) |
| 0xA3, `~` before a probe | `[MSG:Warning: Perform a probe with $TPW first!]`, `Tool` | the same |
| `$TPW` over nothing | `[PRB:100.000,60.000,-30.000:0]`, `[MSG:Probe failed, try again.]`, `error:47`, `Tool` | (with `$342=5`) `[PRB:250.000,150.000,-45.000:0]`, the same message and error |
| `$TPW` at the setter | two `[PRB:250.000,150.000,-57.500:1]`, `[MSG:Remove any touch plate and press cycle start to continue.]`, `ok` | two `[PRB:...:1]`, `[MSG:Press cycle start to continue.]`, `ok` |
| final `~` | returns; `[MSG:]`; `Idle`, `T 2` | the same |

Mode 3 (`tool-change-mode3`): `""` after `$H`, `Reference tool length offset established` during the second probe, nothing else.
The spec's sentences of criteria 16 and 17 were right except that criterion 16 asked for "the whole list" (now written) and the final empty
`[MSG:]` of criterion 17 (now written); the firmware agrees with fact 5 and the criteria otherwise.

## Evidence of what did not change

- Runs in mode 0 and 4: no `W`, no `messages` (`c16_a_run_in_mode_0_or_4_*` on the real simulator, `c16_a_stand_in_run_in_mode_0_*`);
  every guard of `adrs.md` ran in the gate and the ignored suite unchanged.
- `tool-change-mode3.*` re-recorded with the command of part A-i (README). Against the old recording: the event file, with its two `W`
  lines taken out (`grep -v ' W '`), is byte for byte the old file (237 099 lines), and the dump equals the old one except `messages` and
  the run's TCP port. The command: `git show HEAD:tests/fixtures/tool-change-mode3.events.txt.gz | zcat | cmp - <(zcat
  tests/fixtures/tool-change-mode3.events.txt.gz | grep -v ' W ')`. `tool-change-probe-{closed,open,box}.*` were not re-recorded then (runs of mode 3 without `W`
  lines, the proof that an old recording parses); issue 136 recorded them again (they have the `W` lines now), and
  `criterion_16_a_recorded_run_without_a_touch_off_mode_*` reads the mode-0 recordings `tool-length`, `tool-length-fixed` and `3axis-fast-a`.
- The tap's properties (whole-line flushes, the 20 ms step flush, the CPU bounds, the stepper pace, the held-line rule, the forgery
  rule, idle marks, the rest rule with `CYCLE_START_PASSES`) and the two race fixes of PR #123 are untouched: the patch adds one
  function and one call; the `~` handling and the transmit interrupt code are not reordered. All 128 zr2q tests (parts A-i and A-ii,
  the determinism ones among them) passed with the new tap before any A-iii test was written.

## Result (part A-iii)

- Criteria 16 and 17 done, and the A-iii part of 26: tests `messages_zr2q_a3` (24, default, on the recorded runs of the real firmware),
  `acceptance_zr2q_a3` (7 ignored on the built simulator, 2 default on the stand-in), `acceptance_zr2q_a3_modes` (5 ignored), two
  default server tests; every real-simulator claim of two runs passed 3 of 3 times in a row. Part A-iii is Done (PR #128).
- Gate of CLAUDE.md §6: fmt, clippy, doc, `check_docs.py` clean; nextest 2602 passed, also with `firmware/` renamed away inside the
  repository and moved back.
- Ignored suite (`xvfb-run -a cargo nextest run --workspace --profile screenshots --run-ignored only --no-fail-fast`): 439 of 442
  passed. Three failures, none from this branch (each passes alone, and the first two failed the same way before):
  1. `acceptance_zr2q_a1::c01_two_runs_of_a_mode_3_touch_off_one_under_load_have_the_same_ticks` (part A-i, criterion 1): the loaded
     run's first release `P 0` came 1 687 616 ticks later and 98 steps further (232 160 steps against 232 062). **A defect of the tap
     on `main` too, about 1 run in 30, not introduced here**: `main`'s patch rebuilt and the same test run 30 times alone failed once
     (run 7, the very same numbers, `P 0` at 1 418 984 488), this branch's patch failed 1 in 12 and 0 in 30 (the earlier 24 of 24 of
     part A-i was a lucky streak). It is the first probe's stop in the touch-off: one of two discrete outcomes, the second a late stop
     of the probe cycle under load. Not fixed here (the probe barrier and the `~` handling are not to be touched in this part); a
     separate issue.
  2. `machsim-app::acceptance_s9ke::c01_serve_starts_one_child_whose_hello_matches_a_hand_started_server` (`another client is
     connected` at the first test of the run: a server of another test still held its port); passes alone.
  3. `machsim-firmware-io::repeated_error::the_patched_firmware_alone_repeats_the_error_too` (`error:7` as the first reply; the
     sibling that runs the unpatched build failed so in part A-ii); passes alone.
- Deviations (Proposals):
  1. `FirmwareEvent` is no longer `Copy` (the text is a `String`): `playback/run.rs` clones, three existing tests changed `.copied()` to
     `.filter(..).cloned()` or `.clone()` and one `match` got its `W` arm; nothing else of them changed.
  2. D5 caught `W` "where `sim_socket_out` already counts reply lines"; the tap reads the wire byte by byte there instead, because the
     simulator cut a line at 127 bytes then (now 1023; the test hook `MACHSIM_TAP_WIRE_CUT` restored the cut for `c16` until issue 140, which moved the
     reading to the grbl thread's send buffer and removed the hook; dated notes in `adrs.md`).
  3. The text limit (200 bytes) and the replacement of every byte that is not text by U+FFFD are ours; the spec asked only for "bounded"
     and "must not break the parser". A cut text has no marker. The reader refuses a longer text rather than cutting it.
  4. The stand-in writes the `W` line in modes 1 to 3 as the tap does (its `$H` ends with `[MSG:]` like the firmware); it does not run
     the manual modes, so the criterion 17 tests are on the recorded runs and on the real simulator.
  5. The recordings of modes 1 and 2 come with a transcript and a recorder script (`tests/support/record_manual_tool_change.py`)
     instead of a built-in sender run (the built-in senders refuse these modes); `tap_wire_check.py` checks the tap's own reader for
     the cases the firmware does not produce on demand (a message cut by a reset: 60 of 60 tries on the real firmware cut none).
  6. `machsim-server`'s follower of the event file keeps the bytes of a half line (it cut a UTF-8 text in the middle before and refused
     the file); `machsim-ctl` and `--events` decode lossy.
  7. `machsim-core/src/parse.rs` is 504 lines (443 before): one parser of one file format, the `W` part is about 60 lines; not split.
  8. The first `(msg,)` of a program prints nothing (the firmware), so the tests take the empty text from `$H` and from the manual
     change; the spec's "an empty `[MSG:]` an empty text" holds there.


---

# Plan: part B, a macro changer against the magazine (branch `issue-55b-macro-changer`, from `main`)

Part B only: criteria 18 to 25 and the part-B share of 26 (issue #55), with Frage wap6 at its default D (a hand-written `tc.macro`
that reads its positions from NGC parameters the harness sends as setup lines from `[changer]`) and Frage kbxs at its default A
(Part C is not built). Criterion numbers are those of `specification.md`; `adrs.md` D1, D7, D8, D9 and the dated note of part B are
the source of every choice below. No `ux-notes.md` exists and none is needed: part B adds no screen; the only change the app shows is
criterion 21 (a slot stands empty while its tool is in the spindle).

## Affected crates

- `machsim-core`: `config/machine` (`[changer] macro`, file, line and column kept), `tool_change` (the `#<_tc_...>` and `#<1000+tool>`
  lines, the refusal of a `$341` on a macro machine), `dump` (key `changer`, `Dump::with_changer`), the stream's `Hello.changer`
  is unchanged (stream `format_version` stays 18).
- `machsim-firmware-io`: `process::Config.macros` (the folder to copy), `launch` (copy into the fresh directory, `-d`), a small module
  `macros` (the folder check: `<config>/macros/<name>/tc.macro` must exist).
- `machsim-ctl`, `machsim-server`: the setup lines after the settings, no `$341` line (the server's and the job's `$341=0` left out),
  the refusals with file, line and column, the folder handed to the firmware, the dump key.
- `machsim-app`: `rack` (`RackSlot.present`, the slot of the tool in the spindle is drawn empty), `visuals`.
- `config/machines/atc-router.toml` (setter, `macro`, `change_time_s = 0`), `config/macros/atc-router/tc.macro`, scenario
  `tests/fixtures/scenarios/tool-change-macro.toml`, program `tests/fixtures/tool-change-macro.nc`, recordings
  `tests/fixtures/tool-change-macro*`, the stand-in (accepts the parameter lines), `README.md`, `docs/guides/testing-a-sender.md`,
  `docs/config-formats.md`, fixtures README, `machsim-ctl/tests/fixtures_136.rs` (a row per new recording).

No new crate, no new dependency. Stream `format_version` stays 18; dump `format_version` stays 1 (`changer` is a new key, left out for
a manual changer); machine file `format_version` stays 1 (`macro` is an optional key); no other file format changes.

## Tasks

- [x] T1 (criteria 8, 11 of part B, first task) Run the macro idea once by hand on the built simulator and check facts 8, 9 and 11
  of the spec; record what differs in a dated note of `adrs.md`.
- [x] T2 (criteria 18, 25) Core and loaders: the key `macro`, the refusals (manual machine, folder without `tc.macro`, a `$341` on a
  macro machine) with file, line and column; no `$341` line in `machsim-ctl`, the server and the job's start lines.
- [x] T3 (criterion 19) The parameter lines (`#<_tc_rack_x>=`, `_y`, `_z`, `#<_tc_pitch>=`, `#<1000+slot tool>=slot`) after the
  settings in `machsim-ctl` and the server; the stand-in answers them `ok`.
- [x] T4 (criteria 18, 20, 24) `Config.macros`, copy into the fresh directory, `-d`; the shipped macro; `atc-router` with a setter.
- [x] T5 (criterion 22) Dump key `changer`.
- [x] T6 (criterion 21) The scene: the slot of the tool in the spindle is drawn empty.
- [x] T7 (criteria 20, 23, 24) Recordings of the real firmware (`tool-change-macro`, `-closed`, `-open`) and their default-suite tests;
  real-simulator tests `acceptance_zr2q_b.rs` (`#[ignore]`d, two runs, one beside eight busy loops).
- [x] T8 (criterion 26, part B) README, testing guide, `docs/config-formats.md`, fixtures README, spec status.
- [x] T9 Gate, gate without `firmware/`, ignored suite, screenshots.

## Criteria

| Criterion | Task | Where it is tested |
|---|---|---|
| 18 | T2, T4 | `macro_zr2q_b::criterion_18_*` (core), `acceptance_zr2q_b::c18_*` (refusal at load, default; `$I` `ATC=1` on the firmware, ignored), server `part_b_*` |
| 19 | T3 | `macro_zr2q_b::criterion_19_*`, `acceptance_zr2q_b::c18_c19_*` (stand-in), `c18_the_firmware_*` and `c19_a_rack_moved_*` (ignored) |
| 20 | T4, T7 | `macro_zr2q_b::criterion_20_*` (recorded run, default), `acceptance_zr2q_b::c20_*` (ignored; the second one beside eight busy loops) |
| 21 | T6 | `rack_zr2q_b::criterion_21_*` (app, default) |
| 22 | T5 | `macro_zr2q_b::criterion_22_*` and `criterion_22_and_24_*` (recorded dump), `acceptance_zr2q_b::c20_c22_c24_*` (ignored) |
| 23 | T7 | `macro_zr2q_b::criterion_23_*` (recorded closed and open runs), `acceptance_zr2q_b::c23_*` (ignored, two runs each) |
| 24 | T4, T7 | `macro_zr2q_b::criterion_22_and_24_*`, `acceptance_zr2q_b::c20_c22_c24_*` |
| 25 | T2 | `macro_zr2q_b::criterion_25_*`, `acceptance_zr2q_b::c25_*` (default) |
| 26 (part B) | T8 | `python3 -I scripts/check_docs.py` |

## Result (part B)

- Criteria 18 to 25 done and the part-B share of 26 (tests in the table above). The macro, `config/macros/atc-router/tc.macro`, is run by the
  real grblHAL's macro plugin; nothing of the sequence is ours. Frage wap6 at D, Frage kbxs at A (Part C not built).
- The first task (the macro by hand on the built simulator) and what the firmware answered differently from the spec are in the dated note of
  `adrs.md` (`T0 M6`, numbered parameters that read 0, the `(msg)` time, the macro's own `L` line numbers, the probe model's tool).
- Gate of CLAUDE.md §6 (`fmt`, `clippy`, `nextest` 2641 passed, `doc`, `check_docs.py`), also with `firmware/` renamed away inside the repository
  and moved back: 2641 passed.
- Ignored suite (`xvfb-run -a cargo nextest run --workspace --profile nightly --run-ignored only --no-fail-fast`, 525 tests, 81 min): 522 passed and
  three failed. `ed3f_c29_the_atc_example_during_a_tool_change_*` was mine (the run of `3axis-fast-a` is 16 s shorter with `change_time_s = 0`, the
  picture at 60 s never came): it reads the ed3f copy of the config now and passes. `laser_qrdr::c06_the_patch_changes_no_motion` (170 ms against 120 ms
  of a timing bound) passes alone; `repeated_error::the_unpatched_firmware_repeats_the_error_too` fails alone on its first reply as in part A-ii
  (not from this branch).
- Screenshots (scratchpad `shots55b/`): `machsim-app --serve ... --screenshot-at 150` and `160` of `tool-change-macro.events.txt.gz`: the readout says
  `T1` before and `T2` after the `T 2` event; the `Line` field shows the macro's own numbers (32, then 7) during the change.
- Deviations (Proposals):
  1. `atc-router` Z travel is -120..20 (was -120..0) and `change_time_s` is 0 (was 8), as the spec says for the latter; no switches were added
     (the spec's "switches and a setter"): a Z home switch above a travel that reaches 20 mm past the homed origin would be pressed during every
     change, and `$27` is one pull-off for all axes. The setter is at X 420, Y 330, top -90 (a 30 mm pad; the demo takes about a minute of wall time).
  2. The tests that pin the old `atc-router` (ed3f criteria 2, 10, 15, 18, a9j7 c34, the core's modes on a magazine without macro, the ed3f
     screenshot) read `tests/fixtures/config-ed3f/`, a copy of the old file; the n030 check "atc-router has no pads" names `hobby-router` only and
     `switch_s9ke_c` c38 accepts `hobby-router` on FluidNC. The tests' meaning is kept, their subject file is the old one.
  3. `MachineConfig.changer_macro`, `Plan.changer`/`macros`, `Config.macros` and `dump::Dump::with_changer` are new fields and one new builder; ten
     test literals of `Config` got `macros: None`.
  4. The dump's `changer` is written for every magazine machine (not only those with a macro); a manual changer has none.
  5. `machsim-core/src/dump/mod.rs` is 676 lines (635 before): one module of one file format, the new key is about 40 lines; not split.
  6. The harness refuses a `macro` machine on another controller than grblHAL at load (one line).

## Review of part B (macro, server, dump)

Fixed after the review, each with a test first (`review_*` tests in `machsim-ctl/tests/edges_zr2q_b_tester.rs`, `machsim-core/tests/all/review_zr2q_b.rs`,
`machsim-server/tests/all/tool_change_zr2q.rs`); what the real firmware answered is the reason of the macro's shape:
- The macro runs in the modal state of the calling program and the plugin saves none of it (`macros.c`, `macro_start`). `tc.macro` notes distance mode,
  units, feed and motion mode, works in `G21 G90`, and puts back `G20`, `G91`, the feed (also an undefined one: `F0`) and `G1`. `#<_motion_mode>` is the
  enum (G0 0, G1 10, G2 20, G3 30), not the G number; G2 and G3 are not put back (a bare arc has no centre). It stops spindle and coolant (`M5 M9`): with
  a macro the core's `$341` handler, which does it for modes 1 to 3, is not there (fact 3).
- The probe is `G38.2 Z[#<_z> - 135]` in G90, so an alarm in the probe never leaves G91 behind (`$X` only unlocks). `#<_z>` is the position of the machine,
  not of the parser: the line before it is `G4 P0` (without it `_z` was the position before the lift and the probe went 35 mm too deep).
  After an alarm at the setter G21 and G90 stay in force (the macro is aborted where it stands); the guide says to send the modal state again.
- A tool with no slot (`#[1000 + tool]` reads 0) is refused before anything moves: the macro reads a parameter that is never set, the firmware answers
  `error:2` to the `M6` line and keeps the tool (Proposal; it was a pick at slot 0, X 100, where no slot stands). A tool in the spindle with no slot (`M61 Q9`) is refused the same way (review, round two: it was picked over, two tools in the spindle). After `T0 M6` (firmware tool 0, the old tool still in the spindle) the macro drops the tool it last left in `#1000`; the `L` numbers of the three macro recordings were recorded again because the macro grew (no other line of them changed).
- The server sends the parameter lines of the magazine in force (`setup.changer`), not of the machine file; a tool in two slots is sent once with its
  first slot (`Changer::slot_of`), and the dump and the scene empty only that slot. `T0` changes nothing: the dump's `changer.in_spindle` stays the tool before it.
- The server refuses a `macro` machine on another controller at load, as `machsim-ctl` does.
- README and the program's header name the whole command (`--events` is required). `tool-change-mode3.nc` has the same short header; it belongs to part A
  (merged) and its recordings were left as they are.
