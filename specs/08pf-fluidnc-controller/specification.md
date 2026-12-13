# FluidNC as a controller

Status: Done (PR #49); Frage at0g open with default A
Priority: Should
Origin: Customer (epic mw9q, slice 8: more controllers)

Issue: https://github.com/curvyo/machine-simulations/issues/29. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on: [yq50](../yq50-front-ends-run-alone/specification.md) (Done: `machsim-firmware-io`, `machsim-ctl run`, idle rebasing),
[td2h](../td2h-linuxcnc-target/specification.md) (Done: `--controller`, the pattern for a second controller),
[b9zd](../b9zd-server-and-3d-view/specification.md), [m585](../m585-stock-removal-3axis/specification.md) and
[ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (Done: server, view, stock, tool changer).
Input: ADR aafb "Spike 2: more controllers" (FluidNC row) and `spike/README.md` on branch `spike/more-controllers` (never merged; the
patch and the machine YAML there are the starting point, not code to copy blindly).

## Goal

The customer runs a G-code job through the real FluidNC firmware (its POSIX build, no board) and watches the same 3D machine, tool
and stock as with grblHAL and LinuxCNC, because FluidNC's stepper ISR is tapped and comes out as the same `FirmwareEvent` stream.
`--controller fluidnc` works in `machsim-ctl run` and `machsim-server --live`; the same sender connects to it (FluidNC speaks
Grbl 1.1).

## Users

- A maker who wants to see what FluidNC (ESP32 controllers) does with a job before it runs on the machine.
- A developer or maker who compares FluidNC with grblHAL and LinuxCNC on one program.

## Scope

In:
- `scripts/build_fluidnc.sh` (modelled on `scripts/build_grblhal.sh`): fetches FluidNC at a pinned commit (spike: `166deb8`; the
  script holds the final one) into the gitignored `firmware/fluidnc/`, puts PlatformIO into `firmware/venv`, applies the patches
  from `firmware-patches/` at build time (never vendored: the build output and the checkout stay out of git), runs
  `pio run -e linux_x86_64`. Safe to run twice (a second run changes nothing and rebuilds only when a patch file changed, as
  `fix(scripts)` f898598 did for grblHAL). No root; prints a missing program by name.
- Patches, one file each in `firmware-patches/` (the spike's `patches/fluidnc-posix-tap.patch` split, so each can be offered upstream):
  1. `fluidnc-glibc-b10000000.patch`: 4 lines in `FluidNC/posix/Console.cpp` (`#undef B10000000`; the macro of glibc 2.44's `termios.h`
     clashes with Arduino's `Binary.h`; upstream already undefines the other baud macros).
  2. `fluidnc-tap-engine.patch`: a new stepping engine `Tap` (`FluidNC/posix/tap_engine.cpp`, about 105 lines, registered in the
     engine table next to the upstream `Simulator` engine). It runs the stepper ISR and writes `<tick> S <step_bits> <dir_bits>` per
     step group on a **simulated 1 MHz clock** (the running sum of the step-timer periods FluidNC asks for), `I 0`/`I 1` at step-timer
     start and stop, and flushes per line.
  3. `fluidnc-tap-pins.patch`: the 3-line hooks on `gpio_write` and `PwmPin::setDuty` that write spindle (`M`, on/direction/rpm) and
     coolant (`C`) lines in the tap file.
  4. `fluidnc-telnet-loopback.patch`: the telnet server binds `127.0.0.1` (it binds `INADDR_ANY` upstream, with no authentication).
  5. `fluidnc-telnet-replies.patch`: the replies that did not come back over telnet in the spike (stdin/stdout worked) do come back;
     the cause is found by the implementer and written into the patch header and ADR aafb.
- Presetting the non-root port: the default `$Telnet/Port` 23 needs root and the emulator's `bind()` retries forever. The launcher
  writes `$Telnet/Port=<free port>` and `$HTTP/Enable=off` into the emulated NVS file of a fresh run directory before start.
- `firmware-configs/fluidnc/machsim-3axis/config.yaml` (shipped, not generated; **(Proposal)**, because the machine of w51j has fixed
  values): X, Y, Z at 250 steps/mm, step pins `gpio.0`-`gpio.2`, direction pins `gpio.3`-`gpio.5`, PWM spindle `gpio.6`/`gpio.7`, flood and
  mist coolant `gpio.8`/`gpio.9`, engine `Tap`, travel and speed limits wide enough for `tests/fixtures/grblhal-3axis.nc` (soft limits
  as the other controllers, travel as the `generic-3axis` machine of ed3f). The launcher copies it into the run directory; nothing is
  written into `firmware-configs/`.
- Launcher in `machsim-firmware-io` (no new crate): start the build output `firmware/fluidnc/.pio/build/linux_x86_64/program` (or
  `--firmware <path>`), wait for the telnet port, bridge front ends to it (as for grblHAL), stop cleanly, no orphans.
- Adapter `fluidnc_tap_to_events` (pure function in `machsim-firmware-io`): tap file to the event file of w51j, tick rate 1 MHz.
  FluidNC's clock does not advance while idle, in `G4` or in spindle delays; the adapter turns the `I 0`/`I 1` markers into the
  yq50 idle gaps (rebasing, `--idle-gap`) and keeps a dwell's duration (see criterion 8).
- `--controller grblhal|linuxcnc|fluidnc` in `machsim-ctl run` and `machsim-server --live`; same state stream, view, stock and tool table.
- Fixtures: a FluidNC run of the 3-axis program without G81 (`tests/fixtures/fluidnc-3axis.nc`, derived from `grblhal-3axis.nc`: the
  three drill cycles replaced by their moves or removed, the table of changes in the fixtures README), its tap file, events and
  transcript, README rows (as td2h).
- A stand-in process for the gate (replays a recorded FluidNC tap file and telnet transcript on a loopback port); real-FluidNC tests
  are `#[ignore]` (nightly).
- `docs/guides/fluidnc.md` (one page: build, run, what does not work).

Out:
- G81 and the other canned cycles (FluidNC does not support them; a line that uses one gets FluidNC's own `error:20`, unchanged).
- Real hardware, ESP32 emulation (QEMU), WiFi, WebUI, SD card, Bluetooth, the HTTP server (`$HTTP/Enable` off), the FluidNC `ftp`/`websocket` front ends.
- Probe, limit and door pin inputs (same as yq50); spindle rpm accuracy beyond what the PWM duty tap gives (the rpm is duty times the
  configured max, as FluidNC computes it; a known-issue note in the fixtures README if it differs from `S`).
- Tool changer behaviour inside FluidNC (`T1 M6` is accepted with no ATC configured; the tool change is the machine config's, ed3f).
- g2core, Marlin, Smoothieware, RepRapFirmware (own issues or not feasible, ADR aafb "Spike 2").
- Speeding up beyond what FluidNC does by itself (its clock is simulated, so a job runs faster than real time; `--speed 1` real-time pacing is not offered, see criterion 12).
- Upstreaming the patches (offered in the PR text only), CI jobs that build FluidNC (nightly only).
- The known quirks of the spike: SIGABRT at the end of `-c` input and a segfault for `?` inside `-c` before start-up; the launcher uses
  telnet, not `-c`, so neither is reachable (a test pins that).

## Comparison with grblHAL (what the customer should expect)

Same 3-axis program without the three G81 holes on both controllers: X, Y and the final position (0, 0, 1250 steps, 5.000 mm) agree;
Z has 7 250 steps instead of 19 250 on both because the holes are gone. Spike numbers for FluidNC: X 33 000, Y 20 500, Z 7 250, 15.6 s
simulated in 0.16 s wall, two runs identical in every interval. Differences that are not bugs: the clock (1 MHz here, 16 MHz for
grblHAL), FluidNC's own acceleration and junction handling (its numbers are close to but not equal to grblHAL's per segment), and
the time of the whole job.

## Acceptance criteria

Build and tap:
1. Given `scripts/build_fluidnc.sh` on a clean `firmware/`, when it runs, then it exits 0, prints the pinned commit and the program
   path, and the program exists; a second run changes nothing and takes under 10 s; touching a patch file triggers a rebuild; with a
   missing tool it exits non-zero with one line naming it.
2. Given the patch files, then `firmware-patches/` holds the five files of the scope, each applies cleanly to the pinned commit
   (`git apply --check`), and the script fails with the patch name if one does not apply. Nothing of FluidNC is committed.
3. Given the built program, a fresh run directory and `config.yaml`, when it starts, then it prints FluidNC's `Grbl` welcome and the
   telnet port accepts a connection on `127.0.0.1` within 10 s; `ss -ltn` shows no FluidNC listener on another address.
4. Given a telnet client that sends `$I`, `?` and `G0 X1`, then every command gets FluidNC's own reply over telnet (`ok`, a status line
   `<Idle|MPos:...>`), unchanged, and `?` reports `MPos:1.000,0.000,0.000` after the move.
5. Given the 3-axis program without G81 (`tests/fixtures/fluidnc-3axis.nc`) sent line by line with an `ok` handshake, then every line is
   answered `ok`, the run ends `Idle` with `MPos:0.000,0.000,5.000` and the tap file parses with the parser of w51j: step counts per
   axis (sum with sign) equal the final position times 250 within one step; spindle on with the program's `S` value (within the PWM
   rounding, recorded), flood on and off, and a tool event for `T1 M6`.

Comparison:
6. Given the same program without G81 on grblHAL (a second fixture run recorded for this spec: `grblhal-3axis-nog81.events.txt.gz`) and
   on FluidNC, then the final positions are equal within one step per axis and the per-axis minimum and maximum positions are equal
   within 0.02 mm; the step totals per axis are written side by side in the fixtures README (spike: X 33 000, Y 20 500, Z 7 250, FluidNC).
   Differences in dialect are listed as "line, grblHAL meaning, FluidNC meaning".

Determinism and idle:
7. Given two runs of the same program with `--speed 0`, then the raw tap files are identical (the clock is the sum of timer periods:
   spike, 58 769 events, every interval equal), so the processed streams are byte-identical.
8. Given a run with a sender that waits 5 s wall time between two lines, then the processed stream (after idle rebasing, the fixed gap (Lead note 2026-12-13, Frage at0g default A: this holds for waits while no move is pending, or shorter than the engine's 40 ms settle window; a longer stall with a move pending changes the stream, as on a real machine. See adrs.md.)
   of yq50) equals the stream without the wait; given a dwell `G4 P2`, then the processed stream keeps a 2 s gap (a dwell is firmware
   time even though FluidNC's clock does not advance in it: the adapter reads the dwell from the `I` markers around it, or the
   implementer names the marker that works in the ADR note); the tool-change line `T1 M6` stream is the same for a sender that
   acknowledges at once and one that waits 3 s.
9. Given the time stamps, then tick 0 is the first `I 0` and ticks never go backwards across idle markers (a property test on the adapter).

Front ends and CLI:
10. Given `machsim-ctl run --controller fluidnc --gcode tests/fixtures/fluidnc-3axis.nc --events out.txt`, when it runs with a built
    FluidNC, then it needs no other option, exits 0, writes `out.txt` that parses and sums to the final position of criterion 5, and its
    stdout prints `tcp 127.0.0.1:<port>` first; the port is the telnet port of FluidNC (a Grbl 1.1 sender such as ioSender, UGS or
    Curvyo's connector connects to it).
11. Given `--pty --controller fluidnc`, then a program that opens the printed pty path and sends `$I` gets FluidNC's reply (the bridge
    of yq50 part B works unchanged); a second concurrent sender is refused as in yq50 criterion 13.
12. Given `--controller fluidnc --speed 1`, then it exits non-zero with one line that FluidNC runs on a simulated clock and has no
    real-time pacing; `--speed 0` (default) is accepted. **(Proposal)**, because pacing would need one more patch for no use.
13. Given a missing build, a taken port, FluidNC exiting early, or SIGINT/SIGTERM, then it exits non-zero (zero for the signal after a
    clean stop) with a one-line cause (for the missing build naming `scripts/build_fluidnc.sh`), the tap file ends with a full line,
    and no FluidNC process of the run is left over.
14. Given `machsim-server --live --controller fluidnc --gcode tests/fixtures/fluidnc-3axis.nc` and `machsim-app`, then the view shows the
    same 3-axis machine, the tool on its path, the stock cut as in m585 and the tool change of ed3f; the position readout at the end
    equals the final position of criterion 5 within one step. An unknown value (`--controller foo`) exits non-zero listing
    `grblhal, linuxcnc, fluidnc`.

Gate and docs:
15. Given the gate (`cargo nextest run --workspace`), then no test needs FluidNC: the adapter and launcher run against the stand-in
    process and recorded files (`tests/fixtures/fluidnc-3axis.tap.txt.gz` to `fluidnc-3axis.events.txt.gz` byte for byte, README with
    commit, config revision, tick rate); tests with the real FluidNC are `#[ignore]` (nightly), name the criterion they cover, and
    include criteria 3, 4, 5, 7 and 8.
16. Given `docs/guides/fluidnc.md`, then one page tells what to install (nothing beyond Python and a C++ toolchain), how to build and run,
    and what does not work (G81, criteria 12). Given a G81 line, then FluidNC's own `error:20` reaches the sender unchanged.
17. Given ADR aafb, then its "Spike 2" FluidNC row is updated with the measured numbers of criteria 5, 6, 7 and 8 and the cause of the
    reply bug; `docs/guides/` and the README mention `--controller fluidnc`.

## Fragen

**Frage agb4 (CONFIG)** **(Proposal, decided, vetoable at the demo)**: the 3-axis machine YAML is shipped in
`firmware-configs/fluidnc/machsim-3axis/` and not generated from the machine config of ed3f, because FluidNC's YAML has hardware
details (pins, engine) the machine config does not know, and the first slice needs one machine only. Generation (steps/mm and travel
from the machine file) is a later slice. Default as written.

**Frage jk9d (FLAG)** **(Proposal, decided, vetoable at the demo)**: `--controller fluidnc` joins `grblhal|linuxcnc` as td2h decided
(Frage k9t5), default stays `grblhal`; `--firmware <path>` points at the FluidNC program. Default as written.

The licence (FluidNC GPL-3.0-or-later) needs no decision: it is only a child process, never linked (ADR ad4v).
