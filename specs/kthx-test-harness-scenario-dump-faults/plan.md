# Plan: test harness, part A (kthx, issue #53)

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
