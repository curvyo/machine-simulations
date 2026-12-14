# Front ends for grblHAL and `machsim-ctl run`

Status: Done (PR #14)
Priority: Must
Origin: Customer (epic mw9q, slice 6)

Issue: https://github.com/curvyo/machine-simulations/issues/7. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on: slice 1 (done, ADR aafb "Spike result") and the event parser of spec [w51j](../w51j-core-step-events-position/specification.md) part A (for criterion 8).
Target (Frage yw06 default A): grblHAL Simulator with the `-E` tap patch.

## Goal

A G-code sender (ioSender, UGS, Curvyo's connector, `nc`) connects to the simulated machine over TCP
or a serial device and sees the firmware's own replies, as with a real machine; `machsim-ctl run`
starts the patched grblHAL simulator alone, without a UI, and writes the event stream to a file.

## Users

- A Curvyo developer who needs a "machine" in CI; a maker who tries a sender without hardware.

## Parts (build A first)

- **Part A**: `machsim-firmware-io` (start and stop the firmware, TCP, event file) and `machsim-ctl run`.
  A job runs end to end over TCP; this is already what CI needs.
- **Part B**: the pty serial front end and the idle-gap handling (open problem 1 of ADR aafb), so
  that the event stream of a run is deterministic including its timing.

## Scope

In:
- New crates `machsim-firmware-io` (library, `thiserror`) and `machsim-ctl` (binary, `anyhow`), per ADR 0nvx.
  `machsim-ctl run` drives `machsim-firmware-io` in-process; it moves behind `machsim-server` when slice 3 adds it.
- Finding the simulator: `firmware/grblhal-sim/build/grblHAL_sim` (built by `scripts/build_grblhal.sh` of spec w51j part B) or `--firmware <path>`.
- Start with a free or given TCP port (`-p`), a fresh working directory (grblHAL writes `EEPROM.DAT` into it), the event file (`-E`), `-n`, and a `-t` time factor (`--speed`, default 0 = as fast as possible, 1 = real time).
- Clean stop: Ctrl-F (0x06) once the machine is idle, so that buffered output is flushed (SIGTERM loses it); kill after a timeout.
- Setup lines before the job (`--setup '$341=0'` repeatable), in particular `$341=0` as the spike did, so M6 waits for cycle start; the sender is expected to send `~`.
- Part B: a pty (serial) front end that bridges a pty master to the simulator's TCP port and prints the slave path (Linux and macOS).
- Part B: idle gaps in the event stream become deterministic.

Out:
- Probe, limit and door pin inputs from the machine model (open problem 2 of ADR aafb): untimed `p` keys on the simulator's stdin are not exposed; a job with G38.x is not supported by this slice, and
  `machsim-ctl run` does not forward stdin. A timed "set pin at tick T" patch is its own spec.
- Spindle rpm accuracy (open problem 3: the tap saw 1000 after `$30=24000`).
- The state stream, `machsim-server`, the 3D view, stock; reading `?` for cross-checks other than in tests.
- grbl-sim (dropped by yw06 A), FluidNC, LinuxCNC, Windows (no pty), authentication or remote access
  (TCP binds to 127.0.0.1 only).

## Acceptance criteria

Part A:
1. Given a built simulator, when `machsim-ctl run --tcp 0 --events out.txt` is started, then it
   prints the chosen TCP port on stdout (one line `tcp 127.0.0.1:<port>`) and a client that connects and sends `$I` gets the firmware's `[VER:` reply
   and `ok`.
2. Given a connection, when a client sends `?`, then it gets a status line of the form `<Idle|MPos:0.000,0.000,0.000|...>` unchanged from the firmware (no rewriting, no added lines).
3. Given a client that sends the program of the spike's `grblhal-3axis.nc` line by line with an `ok`
   handshake (sending `~` when the state is `Tool`), then every line is answered by `ok`, the run ends
   with the `?` status `MPos:0.000,0.000,5.000` (the spike's recorded final position) and
   `Idle`.
4. Given the same run, when `machsim-ctl run` is told to stop (a client sends Ctrl-F or `machsim-ctl` receives SIGINT/SIGTERM while idle), then the event file is complete (it ends with a full line), parses with `machsim-core`'s parser (spec w51j) and its summed steps give the final position of criterion 3 within one step.
5. Given `--speed 0`, then a job of 500 s simulated motion completes in under 30 s wall time (spike: 3.5 s); given `--speed 1`, then the same
   time is simulated in real time, within 10 percent (the spike: 58 s in 59 s). The tests measure the CPU time of the simulator process (getrusage of the waited child) for the former,
   not wall time; the latter is `#[ignore]`d (nightly) and keeps a wall-clock bound, because the speed factor is a wall-clock claim.
6. Given the event file while a job runs, then lines appear within 1 s of the step (the tap flushes per line; one more line in the patch file, `fflush`), so a viewer can follow a run.
7. Given the simulator binary is missing, a port is taken, or the process exits early, then `machsim-ctl run` exits with a non-zero code and a one-line message naming the cause (and, for the missing binary, the script to build it); no orphan simulator process remains.
8. Given an open client connection that is closed without a Ctrl-F, then the simulator keeps running and a new client can connect (`machsim-ctl` stays up until told to stop or its `--exit-when-idle` is set).
9. Given `--exit-when-idle` and a client that has finished a job, then `machsim-ctl` stops the simulator cleanly and exits 0 after the event file is complete.
10. Given two runs of the same program with the `--speed 0`, then the step events are equal in count, axes and directions and the intervals within motion are equal except for at most 0.1 percent of them that differ by at most 2 ticks (spike result: 15-17 of 71 971). *Lead note 2026-12-11: this holds for the rebased stream (`--rebased`, criteria 14-15); the raw `--speed 0` file carries host-dependent idle gaps by design (Frage k8mr A). Measured on the rebased stream: 15 to 61 of 71 982 differ, each by 1 or 2 ticks.* *Issue 27: the 1-2 tick jitter and, under host load, differences of hundreds of ticks came from steps the simulator held back until the grbl thread had run (its stepper pacing); the tap now leaves those held ticks out of its ticks, so the rebased streams of two runs are equal. *Issue 63: what still varied, in 2 of 40 runs under load, was the end of a deceleration ramp (three intervals of 170 to 330 ticks): the planner recalculates the executing block when the next line is added, and at `--speed 0` the simulated clock ran on while the sender fetched that line, so the recalculation came at a different step. The simulator now holds its clock after every `ok` or `error` until the connection has a byte again (at most 100 ms of real time, `--speed 0` only): 0 of 71 982 intervals differ in 40 runs under 8 busy loops, and also when the sender pauses 12 ms before every line (before: 12 000 differed).*
11. Given the gate (`cargo nextest run --workspace`), then tests that need the built firmware are `#[ignore]` (nightly) and the rest use a stand-in process that answers like the simulator (a small script or test binary that listens on the TCP port and replays a recorded transcript).

Part B:
12. Given `machsim-ctl run --pty`, then it prints `pty <path>` (a slave device such as `/dev/pts/7`) and a program that opens that path as a serial port at any baud rate and sends `$I` gets the same reply as over TCP.
13. Given both a pty and a TCP client at the same time, then the second one that sends is refused with a one-line message on its stream (`[MSG:busy]`-like text, not a firmware reply), and the first is not disturbed (one sender at a time, as on a real machine).
14. Given a run with `--speed 0` where the sender waits 5 s wall time between two lines, then the idle gap between the last step before and the first step after the wait is the same fixed length in the processed event stream as in a run without the wait (default 1.000 s simulated, `--idle-gap`), and all in-motion intervals are unchanged.
15. Given two `--speed 0` runs with different sender pauses and different host load, then the processed event streams are equal in `at` of every event except for the 2-tick differences of criterion 10.
16. Given a dwell `G4 P2` (2 s with no step), then the processed stream keeps its 2 s gap (a dwell is time the firmware spends, an idle gap is time the host spends). *Lead note 2026-12-11: within ±1 ms of the firmware clock (16 000 ticks), the granularity of the idle marks, which are made on the 1 ms SysTick.*
17. Given the tool-change wait (state `Tool`) of the spike's program, then it counts as an idle gap and the stream is identical for a sender that acknowledges at once and one that waits 3 s.

## Open problems of the spike and how this spec treats them

| Problem (ADR aafb) | Here |
|---|---|
| 1 idle gaps with `-t 0` depend on the host | Part B, criteria 14-17. Mechanism is the architect's call (see adrs.md): default is one more event `<tick> I <0|1>` from the tap marking "core waiting for input or tool-change acknowledgement", rebased by `machsim-firmware-io`; the parser in `machsim-core` learns the tag with the same change. |
| 2 probe and limit pins untimed | Out of scope, own spec (a patch "set pin at tick T"); G38.x jobs are not claimed to work. |
| 3 spindle rpm 1000 after `$30=24000` | Out of scope; the rpm field of `M` events stays as the tap gives it, with a known-issue note in the fixtures README. |
| Output buffering of the event file | Criterion 6 (flush per line) and 4 (Ctrl-F). |
| Simulator stops at end of stdin / stuck at M6 on stdin | Not used: front ends use `-p` TCP only. |

## Fragen

**Frage k8mr (IDLE)**: How is the idle gap made deterministic? A: patch the tap with an idle marker event (`I`) and rebase in `machsim-firmware-io` (recommended: exact, no guessing). B: no patch; treat any gap with no step and no planned block over a threshold as idle (heuristic; breaks for long dwells). Default: A. The factory builds Part A first; this only changes Part B.

Decided as **(Proposal)**: TCP binds to 127.0.0.1 only; the pty is a bridge to the simulator's TCP port rather than a second transport (one transport, stdin stays free for later pin control); fixed idle gap 1 s; `--exit-when-idle` for CI.
