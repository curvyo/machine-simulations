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
