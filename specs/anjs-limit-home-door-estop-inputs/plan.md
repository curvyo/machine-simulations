# Plan: anjs part A1, switches, homing and hard limits with grblHAL, shown in the app (issue #54)

Branch `issue-54a1-switches-and-homing`. Criteria are those of `specification.md` ("Amendment 2026-12-21" assigns 1 to 10,
12 to 15 and 25 to 35 to part A1; criterion 11 and 36 to 41 are part A2). Test first for the core logic; the real-firmware
tests are `#[ignore]`d and conditional, everything else runs against the stand-in. Frage 7d31 belongs to part A2.

*(2026-12-21, lead, the customer's answer to Frage 8jfp, replacing default A:)* a machine without home switches gets
`$22=0` among its setup lines (`HOMING_OFF_LINE`; built-in machine, machine file without switch keys, catalog machine with
`homing` false or unstated), the real firmware refuses `$H` (`error:5`), and the app shows the answer plus "this machine has
no home switches" (the line under the chip in the sender source, the readout row `Homing: no home switches` in every
source). The endless seek with `ALARM:9` and the warning `homing_without_switch` stay only for a scenario that sets `$22=9`
on such a machine (Proposal: kept, since the firmware really does that then and nothing is emulated).

## Affected crates and files

- `machsim-core`: `switch` (new: `Switch`, `End`, `Limit`, `HOME_SWITCHES`, `SWITCH_ZONE`), `machine` (`start`, `switches`,
  `reach`), `config/machine` (keys `start`, `limit_min`, `limit_max`, `limit_contact`), `probe` (`machsim-inputs 1`, `start`
  subtracted), `event`/`parse`/`state` (`N`, `R`, `H`, physical position), `homing` (new: firmware state, phases, switch
  levels, warning), `alarms` (new: texts of codes 1 to 22), `catalog` (assumed switches, setup lines, fact row), `dump`
  (`inputs`, `states`, `homed`), `stream` (format 15), `playback` (the new messages, seek, late join).
- `firmware-patches/grblhal-sim-event-tap.patch`: step counters that count every step, limit thresholds, the barrier in
  `stepper_may_fire`, events `N`, `R`, `H`; `scripts/build_grblhal.sh` unchanged.
- `machsim-firmware-io`, `machsim-ctl`, `machsim-server`: the inputs file wherever the probe rules went; the controller check;
  `Hello` warning `switches_not_simulated`.
- `tests/stand-in/grblhal_stand_in.py`: homing and hard limits, the minimum the default-profile tests need.
- `machsim-app`: switch markers, chip words, the two lines under the chip, three readout rows, start screen fact row.
- `config/machines/limits-router.toml`, `config/jobs/limits-demo.toml`, `config/scenarios/vf1-sender.toml`,
  `tests/fixtures/inputs/`, `tests/fixtures/scenarios/limits-*.toml`; README, `docs/config-formats.md`,
  `docs/guides/testing-a-sender.md`; a dated note in ADR 95sn's mapping row.

## Tasks

- [x] A1.1 Machine keys, `start`, switch zone, the physical position (criteria 1, 3, 12).
- [x] A1.2 Inputs file `machsim-inputs 1`, `limits-router`, `vf1.txt` fixture (criteria 2, 12, 25).
- [x] A1.3 Events `N`, `R`, `H` and rebasing (criterion 13).
- [x] A1.4 Switch levels, state, phases, warning and alarm table; messages and format 15 (criteria 28, 29, 31, 32).
- [x] A1.5 Catalog mapping: assumed switches, setup lines, fact row (criteria 25, 26, 33).
- [x] A1.6 Dump keys (criteria 4, 8).
- [x] A1.7 Tap patch: counters, thresholds, barrier, events; rebuild (criteria 4 to 10, 14).
- [x] A1.8 Stand-in teaches homing and hard limits (default-profile tests of 26 to 30, 35).
- [x] A1.9 Plumbing in ctl, server and firmware-io; controller refusal and drop (criteria 14, 15, 33, 35).
- [x] A1.10 Server: first position, `MachineInfo.switches`, the scenario `vf1-sender.toml` (criteria 27, 30).
- [x] A1.11 App: switches in the 3D view, chip, lines, readout, start screen (criterion 34).
- [x] A1.13 Frage 8jfp: `$22=0` for a machine without switches in core (catalog), server and ctl; the refused-`$H` line
  and the readout row in the app; tests and the screenshot (criteria 7, 26, 28, 34).
- [x] A1.12 Docs and README (homing section); screenshots (criterion 34).

## Validation

Full gate of CLAUDE.md §6 into a file; the ignored suite once under `xvfb-run`; the default suite once with `firmware/`
renamed away; screenshots into `scratchpad/screens54a1/` (the five tester views of ux-notes for part A1, view 5 now the
refused `$H`, and the start screen's facts).

## Found while building (2026-12-21)

- **Sticky error.** grblHAL answers every G-code line with the last error until a `$` line or an empty one comes, so after
  the refused `$H` a sender sends `$X` before it moves (unpatched firmware does the same; nothing of ours).
- **A homing alarm has no `ok`.** `$H` that fails is answered `ALARM:9` and a reset banner. `machsim-firmware-io`'s
  program sender takes an `ALARM:` line as the end of the sending (Proposal): the run ends normally with the alarm in
  the event file and the dump, as a hard limit's `ok` then `ALARM:1` already did.
- **Homing between its phases is host time.** The core plans the next homing move on its own thread; the tap now marks a
  homing cycle idle while it neither steps nor counts a delay, so the rebased file is the same under load (criterion 6).
- **`N` lines of a cycle on `limits-router`: 9, not 12.** Y reaches its switch before X (`Y`, `XY`), and the pull-off
  and the locate move both together.
- **State before alarm.** The tap writes `R alarm` before `A <code>`, so the stream has `Firmware` `alarm`, then `Alarm`.
- **Program source.** A refused `$H` in a program ends the run with the firmware's answer (`the firmware rejected
  `$H`: error:5`, exit 1 from `machsim-ctl`, the `Error` message in the app): the existing rule for a rejected line.
- **Older tests.** Tests of 95sn, mr92, hzak, kthx, qrdr and yq50 that list setup lines now expect the homing lines
  (`$22=9`, `$23=3`, `$27=1.000` or `$22=0`); stream format tests expect 15.

## Found in the second review round (2026-12-21)

- **The broker took the sender's status report.** During a homing cycle grblHAL answers no status request (`$10` bit for
  reports when homing is off) and writes one report for all that came meanwhile; the broker's own full-report query took it
  and the sender's `?` was never answered (the nightly c27 under load, which waited its 300 s). The broker hands the line to the
  sender too when it asked (`machsim-firmware-io`, `broker.rs`).
- **After a hard limit** the recorded answers of the pinned core are in `adrs.md` (note of this date); c08 runs the whole chain
  on the built simulator.
- **New tests**: the power-on limit levels (`acceptance_anjs.rs`, stand-in and built simulator), criterion 12's second half
  (`acceptance_n030.rs`, nightly), criterion 14 (`homing_anjs.rs`, both), the alarm table (distinct text per code), the
  catalog cases of criterion 25.

# Plan: anjs part A2, shut-off switches, normally closed contacts, lasers (issue #54)

Branch `issue-54a2-shutoff-and-laser-homing`. Criteria: 11 and 36 to 41, each read with its dated notes. **Frage 7d31
was answered B with a limit alarm (2026-12-21, the customer)**: the rear shut-off switch takes the power from the motors
only; the controller stays connected and the firmware raises its hard limit alarm through its limit input; the motors stop
as the simulator's model says (real firmware or nothing, ADR aafb). Criteria 37, 38, 40 and 41 carry a dated note for it
(the exit status 3, the closing connection, `LiveState` `ended` and "Live · Off" are gone; `PowerCut` and the `O` event stay,
their meaning is "the motors lost power").

## Affected crates and files

- `machsim-core`: `switch` (`Kind`, `Contact`, `Switch.kind`/`contact`, `Limit` line forms), `config/machine` (keys `stop_min`,
  `stop_max`, `limit_contact = "nc"`), `probe` (header `machsim-inputs 2` with `stop` lines), `event`/`parse` (`O`), `homing`
  (`PowerCut` message, snapshot), `stream` (format 16, `PowerCut`), `dump` (`power_cut`), `catalog` (laser switches and the
  `$44=3`, `$45=0`, `$46=0` lines).
- `firmware-patches/grblhal-sim-event-tap.patch`: `nc` contacts, `stop` rules, motors off after the step that pressed a shut-off
  switch (no more `S` events, the limit input stays active), the `O` event, the limit interrupt's edge follows `$5`; rebuild.
- `tests/stand-in/grblhal_stand_in.py`: `nc`, `stop`, motors off, the cycle masks `$44..$46`.
- `machsim-ctl` (a power cut ends the run non-zero with its line), `machsim-server` (nothing ends: the stream goes on),
  `machsim-firmware-io` (only if the reader checks the header).
- `machsim-app`: shut-off markers (outlined squares), tooltip, chip word, the power-cut line, readout row.
- `config/machines/volksfraese-vf1.toml`, `config/scenarios/vf1-file-sender.toml`, `tests/fixtures/inputs/volksfraese-vf1.txt`;
  README homing section, `docs/config-formats.md`, `docs/guides/testing-a-sender.md`.

## Tasks

- [x] A2.1 Keys `stop_min`, `stop_max`, `limit_contact = "nc"`, `Kind`/`Contact`, inputs file `machsim-inputs 2`, the VF1 file and
  its fixture (criteria 11, 36).
- [x] A2.2 Event `O`, `PowerCut` message, snapshot, dump `power_cut`, format 16 (criteria 37, 38, 40).
- [x] A2.3 Catalog lasers: X and Y switches, `$44=3`, `$45=0`, `$46=0` (criterion 39).
- [x] A2.4 Tap patch: `nc`, `stop`, motors off, `O`; rebuild; real-firmware tests, ignored (criteria 11, 37, 39).
- [x] A2.5 Stand-in teaches `nc`, `stop`, the laser cycle (default-profile tests of 11, 37, 38, 39).
- [x] A2.6 ctl, server: the cut in the run's exit and the stream; scenario `vf1-file-sender.toml` (criteria 37, 38).
- [x] A2.7 App: markers, chip, line, readout, facts (criteria 41, 34 for A2).
- [x] A2.8 Docs, spec notes, screenshots, gate (criteria 41).

## Validation (part A2)

Full gate of CLAUDE.md §6 into a file: fmt, clippy, the default nextest suite (1964 tests), doc and the docs check; the default
suite once more with `firmware/` renamed away (1964 tests, the CI runner has none); the ignored suite once with
`xvfb-run -a cargo nextest run --workspace --profile screenshots --run-ignored only --no-fail-fast` (263 tests; the one failure
of the run was `tester_anjs_a1::c27_...twice_the_same` of part A1, a start-up race of the two runs' first messages that passed on
4 of 4 reruns alone). Pictures: `scratchpad/screens54a2/` (VF1 file at rest, a run into the rear switch with and without hard
limits, a laser after `$H`, a normally closed machine at rest and pressed, the Received log of a sender homing the VF1 file).

## Found while building (2026-12-22)

- **MPos is the firmware's, not the machine's.** After the cut the firmware's `MPos` runs on while the machine stands, so a
  test that wants "the machine reached the switch" reads the dump's `position` and the event file, never `MPos`.
- **`G0 X-5` moves 5 mm** when the firmware's zero is where it was switched on (not homed): a picture of a move into a switch
  uses the firmware's coordinate of the switch (`G0 X-152` for a machine at X 150 and a switch at X -1).
- **`wait:N` of a screenshot** counts from the app's start, the firmware needs 10 s or more to start under software rendering:
  the pictures wait 22 to 40 s.
- **The readout's travel note** (`Y 911.000 mm is 1.000 mm above its travel`) ignored the switch zone; it now stands back up to a
  switch beyond the travel's end.

# Plan: anjs part B, scripted control inputs (issue #54)

Branch `issue-54b-scripted-inputs`. Criteria 16 to 24 of `specification.md`, each read with the Amendment 2026-12-21, the dated
notes of part A and the dated notes of kthx part D (its fault points, its command pipe and the tap's lines in the byte stream are
what this part is built on). Test first for the core logic; the real-simulator tests are `#[ignore]`d and conditional, everything
else runs against the stand-in. No new Frage: Frage j8t0 (alarms only from the firmware) is built with its default A, so an
e-stop, a reset or a door raises exactly what the firmware raises.

Where the text no longer fits what is built, the dated notes of 2026-12-25 in `specification.md` and `adrs.md` say so (the
`time` trigger fires at a step, so a held machine needs a `line` trigger; the pipe command and the file header 4; `duration`
counts on the firmware's own clock; the letters of `Pn:`).

## Affected crates and files

- `machsim-core`: `fault` (`FaultKind::Input`, `Pin`, the `duration` in ticks, the dump record), `config/scenario_fault` (keys
  `pin`, `level`, `duration` and their errors), `points` (header `machsim-inputs 4`), `event`/`parse`/`dump` (`N` lists the control
  letters R H S D E after X Y Z), `homing` (door and hold states already exist).
- `firmware-patches/grblhal-sim-event-tap.patch`: the e-stop pin as `control_signals_t.e_stop`, the `input` pipe command (at a
  fault point, and at a line with the wait for rest), the `N` letters, `R` lines of every state in a scripted run, idle marks for a
  machine that stands in a hold, behind its door or in an alarm, the control interrupt as the barrier, the clock held until the grbl
  thread has taken the input at a fault point; rebuild with `scripts/build_grblhal.sh`.
- `machsim-firmware-io` (`broker`): the fault kind `input` at a fault point (command, `timer` for the duration, the switch back at
  the timer's fault point) and at a line (the line waits for the answers of the lines before it, the tap's rest and its `pressed`).
- `machsim-ctl`: `plan.rs` is split (`plan/mod.rs`, `plan/files.rs`), the inputs file with header 4 and the pipe for it.
- `tests/stand-in/grblhal_stand_in.py`: header 4, the `input` command, `N` letters, `Pn:` letters, door, hold and e-stop as
  far as the default-profile tests need.
- `tests/fixtures/scenarios/input-*.toml`, `tests/fixtures/inputs/inputs-door.txt`; README, `docs/config-formats.md`,
  `docs/guides/testing-a-sender.md`; ADR f8dh and kjrm dated notes.
- `machsim-app`: nothing to build (the chip already names `Door`, `Hold` and `Alarm`); one picture of the door state from a
  recorded run (ux-notes "Chip: state").

## Tasks

- [x] B.1 Core: `FaultKind::Input`, the scenario keys and errors, the inputs file header 4, `N` letters in events and dump
  (criteria 16, 22, 23).
- [x] B.2 Tap patch: e-stop mapping, `input` command, `N` letters, states, idle marks, barrier; rebuild (criteria 16 to 22).
- [x] B.3 Broker: `input` at a fault point and at a line (criteria 16, 18 to 21).
- [x] B.4 `machsim-ctl`: split `plan.rs`, header 4 and the pipe (criteria 16 to 24).
- [x] B.5 Stand-in teaches door, hold, start, reset, e-stop and the `input` command (default-profile tests of 16 to 23).
- [x] B.6 Tests: acceptance of 16 to 24 on the stand-in, the ignored ones on the built simulator, two runs under load for 17,
  18, 19, 20, 21, and the properties of the tap (c06, `tap_latency`, kthx 35) re-run.
- [x] B.7 Docs (README, config formats, testing a sender, ADR notes, spec notes), the demo transcripts, one picture.

## Validation

Full gate of CLAUDE.md §6 into a file; the default suite once with `firmware/` renamed away; the ignored suite once with
`xvfb-run -a cargo nextest run --workspace --profile screenshots --run-ignored only --no-fail-fast`; the part B demo as text in
`scratchpad/screens54b/`.

## Demo of part B (2026-12-25, the built grblHAL at `--speed 1`; the full transcripts are in the lead's report)

```text
machsim-ctl run --scenario tests/fixtures/scenarios/door.toml --speed 1 --tcp 0 --rebased r.txt ...
> G1 X100 F600                         ok
< <Run|MPos:0.060,0.000,0.000|>
< [MSG:Check Door]
< <Door:2|MPos:50.436,0.000,0.000|Pn:D>    the door opened at X 50.000, the machine slows down
< <Door:1|MPos:54.164,0.000,0.000|Pn:D>    it stands, the door is open
< <Door:0|MPos:54.164,0.000,0.000|>        2 s of the firmware's clock later the door is closed
> ~                                    <Idle|MPos:100.000,0.000,0.000|> at the end
rebased S, N and R lines of the run, quiet and with 7 busy loops: 25 009 lines, sha256 01b13bd7aa348248 both
```

```text
machsim-ctl run --scenario tests/fixtures/scenarios/estop-release.toml --speed 1 ...
> G1 X100 F600      ok, ALARM:10, [MSG:Emergency stop - clear, then reset to continue], <Alarm|MPos:30.000|Pn:E>
> $X                error:79 (also after 0x18, which shows nothing while the input is on)
> $$ (fourth line)  the input goes off before the line; 0x18, [MSG:'$H'|'$X' to unlock], $X, <Idle|MPos:30.000>
dump: alarms [{"code": 10}], faults[0].position x 30.0, inputs [["estop"], []]; the same lines under load
```

## Found while building (2026-12-25)

- **The command pipe is one thread.** A press at a line waits for the machine to be at rest, which a move that stops at a fault point
  only ends after a later command: the wait runs on its own thread (and the pin is set by the simulator thread, with the clock held, as
  at a fault point), or the pipe deadlocks.
- **The critical alarm's loop keeps its flags set** (`sys.rt_exec_alarm`, a pending reset while the e-stop is on), so "at rest" and
  "the grbl thread has taken it" look at the state in an alarm, not at the flags.
- **Behind an open door** the firmware answers no motion line and no `$` line before the cycle start, so the broker's wait for the
  replies of earlier lines is dropped while its own door is open.
- **A `?` that reaches the firmware just before it resets is thrown away**; a test asks again every few seconds.
- **After a cycle start** the first steps of the acceleration differ by a fraction of a millisecond between runs at `--speed 0`
  (not at `--speed 1`); the tests compare through the input and then the step count.
