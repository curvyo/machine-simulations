# Core: step events to machine position

Status: In progress (branch issue-3-core-step-events)
Priority: Must
Origin: Customer (epic mw9q, slice 2)

Issue: https://github.com/curvyo/machine-simulations/issues/3. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Input: the spike's event file format and recorded runs (branch `spike/firmware-tap`, `spike/README.md`, ADR aafb "Spike result").

## Goal

`machsim-core` (the first crate; no I/O, deterministic, `#![forbid(unsafe_code)]`) turns the stream
of firmware events of a grblHAL simulator run into the machine's position over simulated time.
Nothing is shown yet (slice 3); the result is a tested library that every later slice builds on.

## Users

- Slices 3 (3D view), 4 (stock), 6 (front ends) as callers; a developer who replays a recorded run.

## Parts (build A first)

- **Part A**: units, `FirmwareEvent`, the event-file parser, the machine model and position over
  time, the recorded fixtures. Needs no firmware and no network; this is the part the gate runs.
- **Part B**: `scripts/build_grblhal.sh` (pinned build plus the `-E` tap patch) and one opt-in test
  that runs the freshly built simulator and feeds its event file to Part A. Not in the gate.

## Scope

In:
- Newtypes `Ns` (u64), `Ticks` (u64), `Steps` (i64), `Mm` (f64), `StepsPerMm`, `AxisMask`, `Rpm`,
  `ToolNumber`; tick-to-ns conversion for a clock rate (16 MHz for grblHAL Simulator).
- `FirmwareEvent` as proposed in ADR aafb: `Step`, `Spindle`, `Coolant`, `ToolChanged`.
- Parser of the `-E` event file (one line per event: `<tick> S <step_bits> <dir_bits>`,
  `<tick> M <on> <ccw> <rpm>`, `<tick> C <flood> <mist>`, `<tick> T <tool>`; dir bit set = negative).
- `Machine` definition (inline Rust values; TOML files are slice 5): per axis steps per mm,
  travel min and max in mm; default `generic-3axis` with 250 steps/mm and 0..300 / 0..200 / -100..0 mm
  (Proposal; grblHAL's default `$100..$102` are 250 steps/mm, as the spike's 1250 steps = 5 mm shows).
- `MachineState`: step counters per axis, position in `Mm`, spindle, coolant and tool state; applying
  events one by one and `position_at(Ns)` over a recorded run.
- Out-of-travel detection (reported, not clamped; the real firmware's soft limits decide what runs).
- Recorded fixtures with expected totals in `tests/fixtures/`.

Out:
- Starting any process, sockets, files in `machsim-core` (callers pass text or bytes in; ADR 0nvx).
- Idle-gap rebasing and any idle event (spec yq50 part B decides; unknown tags stay a parse error here).
- Feed rate, acceleration, stock, tools geometry, tool table, kinematics other than Cartesian.
- Wire format for the state stream and `format_version` (slice 3 needs the first one).
- Reading `?` status from the firmware (only the fixtures' recorded final `MPos` is compared, as a test).
- grbl-sim, LinuxCNC, QEMU events (other taps, later slices).

## Acceptance criteria

Part A:
1. Given a clock rate of 16 MHz, when ticks 0, 1, 16 and 16 869 819 941 are converted, then the results are
   0 ns, 62 ns, 1000 ns and 1 054 363 746 312 ns (integer division of the absolute tick, no overflow
   for ticks above 2^34).
2. Given the line `291898128 S 1 0`, then the parser yields a `Step` at 18 243 633 000 ns with axes {X} and
   no negative axis; `S 5 4` yields axes {X, Z} with Z negative; `M 1 0 12000`, `C 1 0`, `T 2` yield
   `Spindle`, `Coolant` and `ToolChanged` with the given values.
3. Given a line with an unknown tag, a missing field, a non-number, a step mask of 0, or a tick smaller
   than the previous line's, then the parser returns an error that names the line number and does
   not panic; blank lines are ignored.
4. Given an event file, then equal ticks keep the order of the file.
5. Given the machine `generic-3axis` and 2500 positive X steps, then `position` is X = 10.000 mm
   (tolerance 0.001 mm) and Y, Z stay 0; given 2500 negative X steps after that, then X is 0.
6. Given a step on an axis the machine does not have (mask bit 3 on a 3-axis machine), then
   applying it returns an error and changes nothing.
7. Given steps that take an axis beyond its travel limit, then applying reports `OutOfTravel` with
   the axis and the position, and the position still counts the step (nothing is clamped);
   a step back inside the travel is not reported.
8. Given a recorded run and a time `t`, then `position_at(t)` is the position after the last step with
   `at <= t`; before the first step it is the start position.
9. Given the fixture `stdin-min` (G1 X10 F600, G1 X0), then the final position is X = 0 after
   5000 step events (2500 positive, 2500 negative, all mask X); the 6 other lines of the file
   (coolant and spindle) are parsed in order.
10. Given the fixture `3axis-fast-a` (grblHAL 3-axis program, 71 983 step events), then the totals
    per axis are X 33 000, Y 20 498, Z 19 250 steps, the final position is X 0, Y 0, Z 5.000 mm
    (the recorded `?` status `MPos:0.000,0.000,5.000`, within one step, 0.004 mm), and the tool
    changes are T1 then T2 in that order.
11. Given the fixtures `3axis-fast-a`, `3axis-fast-b` and `3axis-realtime`, then all three have the
    same step event count, per-axis totals, directions per step and final position (only idle gaps may
    differ in time; this is epic criterion 2 for the part that is reproducible).
12. Given the fixture `probe-and-hold`, then it parses completely and the final position equals the
    recorded `?` status within one step.
13. Given the same event text parsed and applied twice, then states and `position_at` results are equal
    (bit-identical `Mm`); the crate has no dependency on I/O, clock, thread or random-number crates
    (checked by a `cargo tree` test or a `deny.toml` ban list).
14. Given `cargo build --target wasm32-unknown-unknown -p machsim-core` (not `-p` in the gate; CI job)
    then it builds (ADR 0nvx: the core stays portable).

Part B:
15. Given `scripts/build_grblhal.sh` on a clean checkout with git, gcc, make and python3, then
    it clones grblHAL Simulator at the pinned commit (`63fd410`, core `ed377fe`) and applies
    `firmware-patches/grblhal-sim-event-tap.patch` (taken from the spike) into the gitignored
    `firmware/` and builds `firmware/grblhal-sim/build/grblHAL_sim`; run twice, the second run changes nothing.
16. Given the built simulator and the program of fixture `stdin-min` on stdin with `-n -t 0 -E <file>`,
    when the test (`#[ignore]`, run only with `--run-ignored only` or the nightly profile) parses the
    event file, then it ends at X = 0 with 2500 positive and 2500 negative X steps.
17. Given the default gate (`cargo nextest run --workspace`), then the live test is not run and needs
    neither a compiler nor network.

## How the event file is produced in tests

Part A never builds firmware: the files in `tests/fixtures/` were recorded once by the spike
(`stdin-min`, `3axis-fast-a`, `3axis-fast-b`, `3axis-realtime`, `probe-and-hold`; the large ones
gzip-compressed, read in the test through a `flate2` dev-dependency) with a `README.md` in the folder
that names the simulator and patch commits, the G-code input, the command line and the expected
totals. The expected values in the tests are those totals and the recorded `?` replies, written by
hand from the spike's `summary.txt` and transcripts, not produced by the code under test. Part B is
the only place that builds and runs firmware, and re-records nothing (a fixture is replaced by hand,
with its README updated, never by a test).

## Fragen

**Frage 5nke (FIXTURES)**: Commit the recorded fixtures (about 1 MB gzip in total) or fetch them
from the spike branch at test time? A: commit (recommended: offline, fast, reviewable);
B: fetch. Default: A.

Everything else is decided as **(Proposal)**, vetoable: 250 steps/mm and the default travel,
reporting not clamping out-of-travel, `flate2` as a test-only dependency, Part B in the same PR as
part A (as its own commit).
