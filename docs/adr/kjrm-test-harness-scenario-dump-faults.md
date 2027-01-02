# ADR kjrm: Test harness: scenario file, state dump, fault injection and control socket

**Status:** Proposed (spec [kthx](../../specs/kthx-test-harness-scenario-dump-faults/specification.md), issue #53; extends ADR
[aafb](aafb-reuse-real-firmware-tap-at-the-step-layer.md) and [neer](neer-feedback-from-simulation-into-firmware.md) within
Frage yw06 default A, so not `needs-customer`)

## Context

Curvyo's connector tests (issue #53, Curvyo spec `3q0n`, SIM-G1 to SIM-G3) start the simulated grblHAL from one file, script
failures on the wire (dropped connection, late, garbled or wrong replies, a buffer that stops answering) and on the machine
(an alarm at a position), read the end state as JSON, and reset between tests, all without wall-clock sleeps. Five things
must be decided: the file, where a fault acts, which clock a fault uses and how it stays deterministic, the dump, and how a
second process reaches a running `machsim-ctl`.

Facts: `machsim-firmware-io`'s broker already sits between every sender and the one connection to the simulator; the tap
patch already evaluates precomputed rules after every step (ADR neer B) and writes events on the firmware's tick; the
simulator runs `-t 0` about 140 times faster than real time, so the broker learns of a step only after many more have been
made; idle time at `-t 0` depends on the host and is made deterministic only by rebasing (spec yq50, `rebase_idle`).

## Options considered

The file:
- **A. A scenario references a job** (`job = "<name>"`, spec hzak's `config/jobs/<name>.toml`) and adds only what a job lacks:
  firmware settings and faults. One place per value; the app's job editor (hzak) and the tests share setups.
- **B. A scenario is a job file with two more tables.** One file per test, but the app rewrites job files from its values
  (hzak `SaveJob`) and would drop or have to round-trip tables it does not edit, and test faults would sit in a maker's job.
- **C. A scenario repeats the job's keys.** Two formats for the same values; rejected by the brief and by whf1's one-file-per-kind rule.

Where a fault acts:
- **D. In the broker** (`machsim-firmware-io`), between sender and firmware: sees every sender byte and every reply, already
  owns the connection, already swallows replies; a wire fault never touches the firmware.
- **E. In the tap patch** (the firmware's serial layer): exact in simulated time, but every wire fault becomes C code in a
  patch we keep against upstream, and drop/reconnect of a TCP client is not the firmware's business.
- **F. A separate proxy process**: a third process and a second socket hop for what the broker already does.

Clock and determinism of time/position triggers and delays:
- **G. Broker only, acting when it reads the trigger in the event file.** Lost: at `-t 0` the firmware is up to seconds of
  simulated time past the trigger when the broker acts; not reproducible.
- **H. Ask on read per step** (neer option A). Lost for the reasons neer gives (a round trip per stepper interrupt).
- **I. Fault points with a freeze handshake.** The tap evaluates time and position triggers like probe rules, writes
  `<tick> F <n>`, and stops the simulated clock (the simulator thread waits on its command pipe) until the broker has
  applied the fault and answers. One round trip per fired fault, a handful per run; exact at any `--speed`.

Reaching a running `machsim-ctl`:
- **J. A Unix domain socket** at a path the caller gives (`--control <path>`), mode 0600, one text command per line.
  Only the user can connect; no port, no token. Linux and macOS, like the pty.
- **K. A loopback TCP port**: any local user can connect, so it needs a token; one more port to pass around.
- **L. Signals or the stdin of `machsim-ctl`**: no reply channel (signals), or only the parent can talk (stdin).

The dump:
- **M. JSON from the core's state plus the firmware's own replies**: position, time, tool, spindle, coolant from the tapped
  events through `machsim-core` (no second model); state, settings, offsets and parser state as the firmware prints them
  (`?`, `$$`, `$#`, `$G`), parsed and kept raw; alarms from a new tap event.
- **N. Only the firmware's replies**: misses the physical position (the firmware's `MPos` is what it believes) and time.

## Decision (Proposal)

**A, D, I, J, M.**

1. Scenario file `format_version = 1`, ed3f validation rules, keys `job`, `settings` (ordered `$<n>=<value>` lines) and
   `[[fault]]`. Precedence: flags, then the scenario's settings and job, then the files, then the built-ins.
2. Faults are a schedule compiled by `machsim-core` (pure): line-triggered faults become a state machine the broker feeds
   with sender and firmware bytes; time- and position-triggered faults become `at` lines of the tap's inputs file. Each fault
   is labelled by its effect: `injected` (the firmware never sees it: drop, delay, garble, error, stuck) or `firmware` (the
   harness only presses something and the firmware reacts as on a machine: reset in kthx, the inputs of spec anjs).
   There is no injected alarm text: an alarm in a dump is always one the firmware raised (Frage j8t0, default A).
3. Inputs file `machsim-inputs 1`, passed with `-P` (which keeps reading `machsim-probe 1`): the probe lines of neer
   unchanged, `gap <ticks>`, and `at <n> time <ticks>` / `at <n> box <x0> <y0> <z0> <x1> <y1> <z1>` (steps, inclusive).
   Time triggers count the run clock, the time base of the rebased stream: the tap mirrors `rebase_idle`'s arithmetic and a
   trigger fires at the first busy tick at or after its time (nothing happens inside an idle gap). Position triggers fire at
   the first step inside the box. The internal file has no compatibility promise: the patch and the writer ship together.
4. Command pipe: with `-P <inputs file>` the simulator's stdin carries one command per line instead of keys (continue after a
   fault point, arm an output fault point, arm a timer; anjs adds setting an input). Every command is acknowledged by an event
   in the event file and the broker waits for it before it goes on, so no command races the firmware.
5. A `delay` is two fault points: the broker arms one before it forwards the line, the tap stops after it has sent the
   reply, the broker takes the reply and arms a timer at that tick plus the delay on the firmware's own clock (raw ticks,
   which also run while idle), and releases the reply, and everything held behind it, at the timer.
6. Event file tags: `<tick> F <n>` (fault point `n` reached or acknowledged) and `<tick> A <code>` (the firmware raised alarm
   `code`, from `grbl.on_state_change`); the core parser learns both, rebasing treats them like `M` and `C`.
7. Dump `machsim-dump` `format_version = 1`, JSON, written by `--dump <file>` at the end of every run and on request. New
   fields keep the version; removing a field or changing its meaning bumps it. Mid-run requests read `$$`, `$#`, `$G` only
   when the firmware is Idle or Alarm and otherwise report the last read with its time and `stale: true`; the broker holds the
   sender's next line while its own queries run and never forwards their replies.
8. Control socket: `--control <path>`, commands `dump` and `reset [<scenario file>]`, one JSON line per answer; a reset
   restarts the firmware in a fresh run directory behind the same broker, so sender connections survive it.

## Consequences

- `machsim-firmware-io` gains a dependency on `machsim-core` (allowed by ADR 0nvx) and the event-file tail moves there from
  `machsim-server/src/live.rs`, so `machsim-ctl` and the server share it.
- The tap patch grows by the inputs file's `at` lines, the run clock, the fault-point freeze, the command pipe and the `F`
  and `A` events; the keyboard keys stay for runs without `-P`.
- Scenarios, faults, the dump and the control socket are grblHAL only; FluidNC, LinuxCNC and g2core refuse `--scenario`
  with a message until a spec adds them (their taps have no fault points).
- No new crate; no new dependency (`serde_json` and `toml` are in the workspace).

## Dated notes

- 2026-12-21 (architect, spec [anjs](../../specs/anjs-limit-home-door-estop-inputs/specification.md) "Amendment
  2026-12-21"): the inputs file of decision 3 is first built by anjs part A1, as `machsim-inputs 1` with the probe lines and
  anjs's `limit` lines, passed with `-P`; kthx part D adds `gap` and `at` lines and bumps the header to the next number when
  it merges. Everything else of decisions 3 and 4 (fault points, the freeze, the command pipe, `F`) stays kthx part D's.
- 2026-12-25 (lead proposal, part D built): the fault points, the freeze handshake and the command pipe of decisions 3 to 5 are built as the
  dated notes of 2026-12-25 in the spec's [adrs.md](../../specs/kthx-test-harness-scenario-dump-faults/adrs.md) say: the file's header is
  `machsim-inputs 3`; the tap tells the broker in the byte stream it writes (`<SOH>machsim-tap fault <n>` (a line that starts with the control byte 0x01), `ack`) instead of the broker reading
  the event file; a soft reset at a fault point is handed to the firmware by the tap; a delay counts replies. Decision 4's "acknowledged by an
  event in the event file" and decision 5's "skip" are replaced by these.

- 2026-12-25 (lead-proposal, spec anjs part B; Proposal): the fault kind `input` (door, e-stop, reset, feed hold, cycle start; effect `firmware`) is one more kind
  the broker applies at a fault point (the pipe command `input <pin> <on|off>`, then `timer <n> <ticks>` for a `duration`, answered at the timer's own fault point
  by the opposite level) and at a line (`input <pin> <on|off> <n> [<ticks>]`, answered `pressed`, with the sender's line held until then; a `duration` is the optional ticks, timed by the tap at the press). The inputs file for a run with such a
  fault has the header `machsim-inputs 4`. Details: ADR f8dh's note of the same day.

- 2026-12-26 (architect, spec [zr2q](../../specs/zr2q-grblhal-tool-change-sequences/adrs.md), issue #55; Proposal): the fault kind
  `input` gains the pin `probe` with levels `on`, `off`, `auto` (no new kind); event tags `<tick> U <tool>` and `<tick> W <text>` (a
  `[MSG:...]` line, only in tool-change modes 1 to 3 or with a macro); dump keys `messages` (texts in order, no time; left out when empty) and `changer` (magazine machines, `"source": "model"`) keep `format_version` 1.
- 2027-01-02 (architect, spec [ds2m](../../specs/ds2m-lost-steps-rate-and-acceleration-limits/adrs.md), issue #59; Proposal): dump keys
  `commanded` and `lost_steps` and the warning kinds `lost_steps` and `near_limit`, only on a machine with a limit key or
  `mirror`; `format_version` stays 1. `position` keeps its meaning, where the machine is; `steps` stays what the firmware sent.
