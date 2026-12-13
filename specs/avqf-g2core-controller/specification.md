# g2core as a controller

Status: Done (PR #52); interactive front end open (Frage bmbm)
Priority: Should
Origin: Customer (epic mw9q, slice 9: more controllers)

Issue: https://github.com/curvyo/machine-simulations/issues/30. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on: [yq50](../yq50-front-ends-run-alone/specification.md) (Done: `machsim-firmware-io`, `machsim-ctl run`, idle rebasing),
[td2h](../td2h-linuxcnc-target/specification.md) and [08pf](../08pf-fluidnc-controller/specification.md) (Done: `--controller`, the pattern for a
further controller and its stand-in for the gate), [b9zd](../b9zd-server-and-3d-view/specification.md),
[m585](../m585-stock-removal-3axis/specification.md), [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) and
[8s5x](../8s5x-gcode-panel/specification.md) (Done: server, view, stock, tool changer, program lines).
Input: ADR aafb "Spike 2: more controllers" (g2core row) and `spike/README.md` on branch `spike/more-controllers` (never merged; its
`configs/g2core/setup.gcode` and `g2_steps_to_events.py` are the starting point, not code to copy blindly).

## Goal

The customer runs a G-code file through the real g2core motion code (its upstream host simulator `sim/`, no board) and watches the same 3D
machine, tool and stock as with grblHAL, LinuxCNC and FluidNC, because g2core's own `--steps` output (one line per stepper pulse, no firmware
patch) comes out as the same `FirmwareEvent` stream. `--controller g2core` works in `machsim-ctl run` and `machsim-server --live` in **batch
mode**: a G-code file goes in, the events come out.

## Users

- A maker who wants to see what g2core (Arduino Due / TinyG v9 machines) does with a job before it runs on the machine.
- A developer or maker who compares g2core with grblHAL, LinuxCNC and FluidNC on one program.

## Scope

In:
- `scripts/build_g2core.sh` (modelled on `scripts/build_fluidnc.sh`): fetches g2core at a pinned commit (spike: `2007f9b`, full hash in
  the script) into the gitignored `firmware/g2core/` and builds the upstream host simulator with `make -C sim` to
  `firmware/g2core/sim/build/g2core-sim`. **No patch**: the program is upstream code (`firmware-patches/` gets no g2core file). Safe to
  run twice (a second run changes nothing). No root. A missing tool is named in one line.
- The 32-bit part: `g2core-sim` builds with `-m32`. The script first tries a test compile with the system's 32-bit libraries
  (Ubuntu CI: `g++-multilib`); when that fails it unpacks the 32-bit C library and `libgcc` of the distribution in user space into the
  gitignored `firmware/lib32-root/` and links statically (spike: Arch `lib32-glibc` and `lib32-gcc-libs`, unpacked with `tar`, no `sudo`). Lead note 2026-12-13: as built, only `lib32-glibc` is a pinned download; `libstdc++.a` and `libgcc.a` come from the host gcc (see adrs.md).
  The packages are fetched by pinned name from the distribution's package archive and checked against a sha256 written in the script; on
  a host that is neither it prints the exact package names to install.
- `firmware-configs/g2core/setup.gcode` (shipped, not generated; **(Proposal)**): the spike's JSON settings (motors 1-3 on X, Y, Z, 250
  steps/mm, axes enabled, motors powered in cycle, velocity and feed limits wide enough for the 3-axis program), plus the spindle and
  coolant settings so the output pins carry the program's `S` value (criterion 8).
- Adapter `g2core_steps_to_events` (pure function in `machsim-firmware-io`, no new crate): the `--steps` file (`tick motor dir`, 400 kHz DDA
  tick) plus the `out` records of the `--out` recording (spindle enable, direction, PWM duty; coolant pins) into the event file of w51j on the
  16 MHz clock every reader uses (400 kHz to 16 MHz is exactly x40, as FluidNC's 1 MHz is x16), pulses of one tick grouped into one
  `S` line, idle gaps made as yq50 does, program lines as in 8s5x if the recording carries them (criterion 11). `machsim-core` stays
  untouched.
- Launcher in `machsim-firmware-io`: runs `g2core-sim <program> --setup <setup> --out <recording> --steps <steps>` in a fresh run directory
  to its end (it exits on its own; no TCP, no pty, no sender), then runs the adapter; stops cleanly on SIGINT/SIGTERM, no orphans.
- `--controller grblhal|linuxcnc|fluidnc|g2core` in `machsim-ctl run` and `machsim-server --live`, `--gcode <file>` required; same state
  stream, view, stock, tool table, program-line panel.
- Fixtures: a g2core run of the 3-axis program without G81 (the same `tests/fixtures/fluidnc-3axis.nc` if g2core accepts it line by line,
  else `tests/fixtures/g2core-3axis.nc` derived from it, with the table of changed lines in the fixtures README), its `--steps` file,
  recording and events, README rows (as 08pf).
- A stand-in process for the gate (a tiny script or Rust test binary that writes a recorded steps file and recording for a given program),
  so no gate test needs the real g2core; real-g2core tests are `#[ignore]` (nightly).
- `docs/guides/g2core.md` (one page: build, run, what does not work); README and ADR aafb mention `--controller g2core`.
- The two oddities of the spike are findings the implementer resolves (criteria 5 and 6); the result goes into the aafb g2core row.

Out:
- An interactive front end (TCP, pty, a sender that talks g2core's text/JSON protocol): needs a host `xio` that reads a stream instead of a
  file (spike estimate 100-150 lines, upstream code) and a g2core mode in the sender. Frage bmbm; default A: later slice, not this one.
  `--tcp` and `--pty` with `--controller g2core` exit non-zero with one line saying so.
- `G81` and the other canned cycles (g2core does not know them; the line gets g2core's own error in the recording, unchanged); the three holes
  of `grblhal-3axis.nc` are therefore not in the g2core stream.
- Real hardware, Arduino Due/ARM emulation, USB, the g2core JSON status-report subscription, EEPROM settings beyond `setup.gcode`, homing,
  probing, limit and door inputs, 4th to 6th axis (their steps are not read).
- Tool changer behaviour inside g2core (`M6` handling is a finding, criterion 12; the changer is the machine config's, ed3f).
- Real-time pacing (`--speed 1`): g2core's clock is simulated (a job runs faster than real time), as for FluidNC.
- Marlin, Smoothieware, RepRapFirmware (own issue or not feasible, ADR aafb "Spike 2"); upstreaming anything; CI jobs that build g2core
  (nightly only).

## Comparison with grblHAL (what the customer should expect)

Same 3-axis program without the three G81 holes on both: the final position and the per-axis extremes agree within one step (0.004 mm);
the step totals are near each other, not equal (spike, g2core: X 33 001, Y 20 503, Z 7 255; grblHAL on the same file: X 33 000, Y 20 498,
Z 7 250; FluidNC: X 33 000, Y 20 500, Z 7 250). Differences that are not bugs: the clock (400 kHz DDA tick against 16 MHz), g2core's own
planner and jerk-limited acceleration, and the duration of the job (spike: 19.6 s simulated for the program, 23.4 s including start-up and
dwell, in 0.69 s wall). The spike's two oddities are described in criteria 5 and 6.

## Acceptance criteria

Build:
1. Given `scripts/build_g2core.sh` on a clean `firmware/`, when it runs, then it exits 0, prints the pinned commit and the program path
   `firmware/g2core/sim/build/g2core-sim`, and the program exists; a second run changes nothing and takes under 10 s; with a missing tool it
   exits non-zero with one line naming it; no `sudo` is used and nothing outside the project directory is written.
2. Given a host with no system 32-bit libraries, when the script runs, then the 32-bit libraries come from the pinned, sha256-checked
   packages unpacked into `firmware/lib32-root/` and the program is linked statically (`ldd` reports "not a dynamic executable"); given a
   changed checksum, then it stops with the package name. `firmware-patches/` contains no g2core file and `git -C firmware/g2core status`
   shows no change after the build.

Run and adapter:
3. Given the built program, `tests/fixtures/g2core-3axis.nc` (or the shared program file, see Scope) and `firmware-configs/g2core/setup.gcode`,
   when `g2core-sim` runs, then it exits 0, every program line produces a reply record without an error (a line that g2core
   rejects is listed in the fixtures README as "line, grblHAL meaning, g2core meaning"; `G81` is not among the lines of the fixture), the
   recording's final `pos` is within one step of X 0, Y 0, Z 1 250 steps (5.000 mm) and the steps file parses with the adapter.
4. Given a `--steps` file and its recording, when the adapter converts them, then the event file parses with the parser of w51j, the sum with sign
   of the step counts per axis equals the recording's final `pos` for those axes (checked against the recording, not against the program), steps
   of motors 4 to 6 are not in the file, and ticks never go backwards (a property test on the adapter, with the same input shuffled in
   group order).

The two spike oddities (findings; the cause goes into the ADR aafb g2core row and the fixtures README):
5. Given the spike's result "each axis ends one step over" (final 1, 1, 1 251 steps), then the implementer finds the cause and records it as one of:
   a defect of our setup or adapter (fixed, final within 0 steps), or g2core's own behaviour visible in its recording (`end.pos` and the
   `posx` of its status reports differ by one step: then the adapter keeps g2core's pulses unchanged and the fixtures README names the
   one-step offset). In both cases the final position and the per-axis extremes of the run agree with grblHAL's within one step (0.004 mm),
   criterion 7.
6. Given the spike's result "Y and Z have steps one DDA tick (2.5 us) apart, minimum interval 2.5 us", then a test over the recorded events
   reports, per axis, the minimum interval between two steps and the number of steps closer than 40 us (the feed limit of the program is 5 000
   mm/min = 20 833 steps/s = 48 us); the cause is found and written down (an extra correction pulse at a segment boundary as in criterion 5, or a
   defect of our setup/adapter). If it is g2core's own behaviour the adapter does not remove the pulses (no firmware-behaviour edits in the
   adapter), the number of such pulses is written into the README and may be at most the number of segment boundaries of the run.

Comparison:
7. Given the same program without G81 on grblHAL (`tests/fixtures/grblhal-3axis-nog81.events.txt.gz`, from 08pf) and on g2core, then the final
   positions are equal within one step per axis and the per-axis minimum and maximum positions are equal within 0.02 mm; the step totals per
   axis are written side by side with grblHAL and FluidNC in the fixtures README. Dialect differences are listed as "line, grblHAL meaning,
   g2core meaning".

Spindle, coolant, tool, lines:
8. Given the program's `S12000`/`S8000` lines, then the spindle `M` lines of the event file carry on/off, direction and an rpm equal to `S`
   within 1 % (the PWM duty of g2core's `out` record times the maximum speed of `setup.gcode`; the pin numbers and the duty-to-rpm table
   are named in the adapter's doc comment); `M8`/`M9` give a flood on and off `C` line; the final spindle state is off.
9. Given the first spindle start, then g2core's own ramp (the `out` records of the PWM duty between 0.10 and the target, spike: pin 6 from
   `0.1` in 0.13 steps) is not collapsed: the `M` lines carry the ramp as g2core wrote it, or the README says which values the adapter keeps
   and why.
10. Given `T1 M6` and `T2 M6` in the program, then either the recording or the steps file shows a tool event that the adapter turns into a `T`
    line (the tool change of ed3f then works as for the other controllers), or the finding is "g2core's simulator reports no tool change" and
    the launcher writes a `T <n>` line at the moment of the `M6` block from the program text (no change of the step stream); the README says
    which of the two is the case and the guide lists it.
11. Given the program text, then the event file starts with the program block as `G <n> <text>` lines (written by the launcher as for the other
    controllers) and has `L <line>` lines at the blocks' first step when the recording's `seg` records carry the program line; if they do not,
    the finding is written in the guide ("no line highlighting with g2core") and the panel of 8s5x shows the program without a current line
    and does not fail.
12. Given a program line that g2core rejects (for example `G81`), then the rejection in the recording reaches the console of the run (stderr
    of `machsim-ctl run`, one line per rejected program line with its number and g2core's text) and the exit code is 0 unless the whole
    program was rejected; nothing is invented in the event file for it.

Determinism and idle:
13. Given two runs of the same program with `--speed 0`, then the recordings, the steps files and the processed event files are byte-identical
    (spike: byte-identical recordings and step files, 57 697 step events).
14. Given the time stamps, then tick 0 is the first record of the run (the first `I`), the idle at the start (the 160 000 ticks of g2core's
    start-up and any dwell, `G4`) and between moves is carried as idle gaps by the yq50 rebasing (`--idle-gap`, default 1 s) and as plain time
    without it; given `G4 P2` in a program, then the stream keeps a 2 s gap, with and without rebasing set to 0.

Front ends and CLI:
15. Given `machsim-ctl run --controller g2core --gcode tests/fixtures/g2core-3axis.nc --events out.txt` with a built g2core, when it runs, then it
    needs no other option, exits 0 within 10 s, writes `out.txt` that parses and sums to the final position of criterion 3, and prints on stdout a
    line `batch g2core <events path>` first (no `tcp` line: there is no listener).
16. Given `--controller g2core` with `--tcp`, `--pty`, without `--gcode`, or with `--speed 1`, then it exits non-zero with one line that names
    the reason (batch only, see Frage bmbm / g2core runs on a simulated clock); `--speed 0` (default) is accepted. Given a missing build, a
    program file that does not exist, `g2core-sim` exiting non-zero, or SIGINT/SIGTERM, then it exits non-zero (zero for the signal after a clean
    stop) with a one-line cause (for the missing build naming `scripts/build_g2core.sh`), the events file ends with a full line or is not
    written, and no process of the run is left over (`pgrep g2core-sim` empty).
17. Given `machsim-server --live --controller g2core --gcode tests/fixtures/g2core-3axis.nc` and `machsim-app`, then the view shows the same
    3-axis machine, the tool on its path, the stock cut as in m585, the tool change of ed3f and the program panel of 8s5x (criterion 11); the
    position readout at the end equals the final position of criterion 3 within one step. `--controller foo` exits non-zero listing
    `grblhal, linuxcnc, fluidnc, g2core`.

Gate and docs:
18. Given the gate (`cargo nextest run --workspace`), then no test needs g2core or the 32-bit libraries: the adapter and launcher run against
    the stand-in and recorded files (`tests/fixtures/g2core-3axis.steps.txt.gz` and `g2core-3axis.recording.jsonl.gz` to
    `g2core-3axis.events.txt.gz` byte for byte; README with commit, setup revision, tick rate and the numbers of criteria 5 to 7); tests with
    the real g2core are `#[ignore]` (nightly), name the criterion they cover, and include criteria 1 to 3, 5, 6, 8 and 13.
19. Given `docs/guides/g2core.md`, then one page tells what to install (Python, `make` and a C++ toolchain; `g++-multilib` or nothing on the
    Arch host, see criterion 2), how to build and run, that it is batch only, and what does not work (`G81`, interactive senders, `M6` and
    line findings of criteria 10 and 11, the one-step offset and the close pulses of criteria 5 and 6).
20. Given ADR aafb, then its "Spike 2" g2core row is updated with the measured numbers of criteria 3, 5, 6, 7, 8 and 13 (build time, steps,
    cause of the two oddities, determinism, speed) and says "built (spec avqf)"; `README.md` and `docs/guides/` mention `--controller g2core`.

## Fragen

**Frage bmbm (FRONT)**: Does this slice include an interactive front end for g2core (a TCP or pty port that a sender such as the Curvyo
connector or a g2core console can talk to, in g2core's own text/JSON protocol)? A: no, batch only (a G-code file in, events out); the
interactive front end is a later slice with its own issue. B: yes, as part of this slice: a host `xio` for g2core's `sim/` that reads a
stream instead of a file (about 100-150 lines, a patch to upstream code, offered upstream), a g2core mode in the sender (`ok` is not part of
the protocol; flow control by the `f` footer), `--tcp`/`--pty` with `--controller g2core`. **Recommendation A**: the spike found no
trivial route (the program needs a patch and a new sender mode), batch already gives the 3D view, stock, comparison with the other
controllers and deterministic fixtures, and B adds a firmware patch to the pinned build. **Default if unanswered: A.**

**Proposal (decided, vetoable at the demo)**: the 3-axis setup is shipped in `firmware-configs/g2core/` and not generated from the machine
config of ed3f (as 08pf Frage agb4); `--controller g2core` joins the list and the default stays `grblhal` (as td2h Frage k9t5);
`--firmware <path>` points at `g2core-sim`. The licence (g2core GPL-2.0 with the BeRTOS exception for component files; `sim/` GPL-2.0-only)
needs no decision: it is only a child process, never linked (ADR ad4v).
