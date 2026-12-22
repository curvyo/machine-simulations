# g2core as the fourth controller

Spec [avqf](../../specs/avqf-g2core-controller/specification.md), ADR [aafb](../adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md)
("g2core measured"). g2core (the firmware of Arduino Due and TinyG v9 machines) has an upstream host simulator, `sim/`, that runs
its own motion code on a PC with simulated time and no board. It writes every stepper pulse (`--steps`) and a recording of
the output pins and replies (`--out`); we convert both to the same event file as grblHAL's, so the view, stock and tool table are
unchanged. g2core speaks its own text/JSON protocol, not GRBL, and its simulator takes files, not a connection: this
controller is **batch only** (a G-code file in, events out).

## Install

Python 3, `make`, git and a C++ toolchain (`g++`). The simulator is a 32-bit program: on Debian/Ubuntu install `g++-multilib`;
on Arch nothing, the script unpacks `lib32-glibc` (pinned version and sha256 in the script, from the Arch
package archive) into the gitignored `firmware/lib32-root/` and links statically; the 32-bit `libstdc++.a` and `libgcc.a` come
from the host gcc and are not pinned. No `sudo`.

```text
scripts/build_g2core.sh
```

It fetches g2core at a pinned commit into the gitignored `firmware/g2core/` and builds
`firmware/g2core/sim/build/g2core-sim` (no patch; the first run takes about 4 s with a warm package cache, a second run
changes nothing). A missing tool, a failed download or a checksum that does not match is one line naming it.

## Run a job

```text
cargo run -p machsim-ctl -- run --controller g2core --gcode tests/fixtures/fluidnc-3axis.nc --events out.txt
cargo run -p machsim-server -- --live --controller g2core --gcode tests/fixtures/fluidnc-3axis.nc   # then machsim-app
```

`machsim-ctl` prints `batch g2core <events path>` first (there is no port), runs `g2core-sim` to its end in a fresh directory
and writes the event file whole afterwards, so the live view plays a finished stream (as for a recorded file), not one produced
during the run. `--gcode` is required; `--tcp`, `--pty` and `--speed` other than 0 are refused in one line. `--firmware <path>`
points at another build, `--raw <dir>` keeps g2core's `steps.txt` and `recording.jsonl` (for recording fixtures). The settings are
`firmware-configs/g2core/setup.gcode` (3 axes, 250 steps/mm, as the other controllers; spindle duty = `S` / 24 000).

The job runs on a simulated clock, so it takes a fraction of a second (the 3-axis program: 22.9 s simulated in 0.5 s). Two runs give
byte-identical files. `--rebased` and `--idle-gap` work as for the other controllers: g2core's start-up and the spindle ramp
before the first move are replaced by the gap, a dwell keeps its length.

A line g2core rejects is one line on stderr (`g2core rejected line 22 `G98 G81 ...`: Gcode command unsupported (status 131)`);
the run goes on and the exit code stays 0, unless g2core rejected every line.

## What does not work

- `G81` and the other canned cycles: g2core answers status 131 (`fluidnc-3axis.nc` is the 3-axis program without its three
  drill holes; `grblhal-3axis.nc` runs, without the holes).
- Interactive senders (TCP, pty, the Curvyo connector): a host `xio` that reads a stream instead of a file would be a patch of
  upstream code (Frage bmbm, later slice).
- `T1 M6`: g2core's simulator writes no tool event; the `T` line is made from the program text at the moment of the command, and
  the changer is the machine config's. Coolant (`M7`, `M8`, `M9`) has no output pin in the host build and is made the same way.
- Program lines: the recording carries no program line for a block, so there are no `L` lines: the G-code panel shows the program
  but does not follow the line.
- One step over: g2core's own step generation ends a positive single-axis move one step (0.004 mm) over; the run ends at
  X 0.004, Y 0.004, Z 5.004 mm where the other controllers end at X 0, Y 0, Z 5. Three pulses of the 3-axis run are one DDA tick
  (2.5 us) from the pulse before them, at block changes. Neither is removed.
- Spindle: g2core ramps the speed 5 rpm per millisecond (S12000 takes 2.4 s) and holds the next block until it is reached; the
  stream keeps the ramp, one `M` line per change.
- A machine with a tool setter or touch plate (`--machine` with probes): needs `--controller grblhal`. Probe, limit and door inputs,
  homing, a fourth to sixth axis (their pulses are not read), `--speed 1`.
- `scripts/build_g2core.sh` needs the network the first time.

## Tests

The gate runs against `tests/stand-in/g2core_stand_in.py` and recorded files (`tests/fixtures/README.md`). The tests with the real
g2core are `#[ignore]`:

```text
scripts/build_g2core.sh && cargo nextest run --workspace -E 'test(/g2core|avqf/)' --run-ignored only --no-fail-fast -j 1
```

## What is not sent

A line that is only `%` and a `$` line (settings, `$$`) are not sent to g2core: `%` makes `g2core-sim` run nothing of the
program, and `$$` is answered with dozens of replies that would shift the status of every line after it. They stay in the
program block of the event file.
