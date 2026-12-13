# LinuxCNC as the second firmware target

Status: Done (PR #24)
Priority: Must
Origin: Customer (epic mw9q, slice 7)

Issue: https://github.com/curvyo/machine-simulations/issues/8. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on: [w51j](../w51j-core-step-events-position/specification.md) (Done: `FirmwareEvent`, parser, `Machine`), [yq50](../yq50-front-ends-run-alone/specification.md) (Done: `machsim-firmware-io`, `machsim-ctl run`, idle rebasing), [b9zd](../b9zd-server-and-3d-view/specification.md) (Done: server and view), [m585](../m585-stock-removal-3axis/specification.md) (Done: stock) and [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (tool table and changer; for the M6 criterion).
Input: ADR aafb "Spike result", row "LinuxCNC sim (B, HAL tap) - not verified" (nothing of LinuxCNC has been run yet on any host of this project).

## Goal

The customer runs a G-code file through the real LinuxCNC (sim mode, no real-time kernel, no GUI)
and watches the same 3D machine, tool and stock as with grblHAL, because the step pulses of LinuxCNC's
`stepgen` HAL component come out as the same `FirmwareEvent` stream. A job gives the same final
position on both controllers.

## Users

- A maker who wants to see what LinuxCNC does with a job before it runs on a machine.
- A developer or maker who compares LinuxCNC and grblHAL on one program (epic, "later").

## Parts (build A first)

- **Part A (spike with criteria)**: the first LinuxCNC run of this project. Reproducible build or
  install of LinuxCNC in sim mode, a 3-axis sim config with `stepgen`, headless run, G-code in over
  `linuxcncrsh`, the HAL tap, and a comparison of final positions with the grblHAL fixtures. Result
  into ADR aafb ("Spike result", LinuxCNC row) and `tests/fixtures/`. Needs the installation that
  Frage x3vg decides; **blocked until it exists** (see "What needs the customer").
- **Part B**: the same in the product: `machsim-ctl run` and `machsim-server --live` with
  `--controller linuxcnc`, the adapter in `machsim-firmware-io`, the same view. Only after A is
  green and its numbers are in the ADR.

## Scope

In (Part A):
- `scripts/build_linuxcnc.sh`: puts a pinned LinuxCNC release (2.9 series; the exact tag and its
  commit or image digest are chosen in the spike and written into the script) under the gitignored
  `firmware/` the way Frage x3vg says, builds it in `uspace` (no RT kernel, no `sudo`, no
  `setuid`). Safe to run twice. Prints the missing system packages by name when a check fails.
- `firmware-configs/linuxcnc/machsim-3axis/`: `.ini`, `.hal`, `tool.tbl` (T1), a G-code subset
  check: X/Y/Z as linear axes with 250 steps/mm (the `generic-3axis` machine of w51j), `stepgen`
  in one 25 000 ns thread (position mode; revision 2, see the lead note of 2026-12-13), `[DISPLAY] DISPLAY = linuxcncrsh`, tool change looped back
  (`iocontrol.0.tool-change` to `tool-changed`, as the stock sim configs do), soft limits wide enough for
  the fixtures' program.
- Starting it headless: `linuxcnc <ini>` with `linuxcncrsh` as display (TCP, default port 5007, set in the ini), or
  `halrun` plus `milltask` and `linuxcncrsh` if the first does not work without a GUI; the spike picks one and says why.
- Sending G-code: over `linuxcncrsh` (`hello`, `set enable`, `set mode auto`, `set open <file>`,
  `set run`) or the Python `linuxcnc` module, whichever works; the spike picks one and says why.
- The tap: the standard HAL `sampler` component in the same 25 000 ns thread on `stepgen.N.step` and
  `stepgen.N.dir` (N = 0, 1, 2) plus the spindle, coolant and tool pins (`spindle.0.on`, `spindle.0.reverse`,
  `spindle.0.speed-out`, `iocontrol.0.coolant-flood`, `iocontrol.0.coolant-mist`, `iocontrol.0.tool-number`),
  read with `halsampler` (stdout). Time of an event = sample index times the base period
  (`BASE_PERIOD`, default 25 000 ns, written into the config). No patch to LinuxCNC (ADR aafb).
- A converter (a pure function in `machsim-firmware-io`, `halsampler` text to the event file of w51j,
  so the whole downstream is unchanged): a step is a rising edge of `stepgen.N.step` in a sample; a
  direction is `stepgen.N.dir` at that sample (negative = logical negative after undoing the
  config's `DIRSETUP`/invert setting; the config does not invert); samples without a change
  produce no line.
- The comparison with the grblHAL fixtures (`tests/fixtures/grblhal-3axis.nc` and its recorded
  final `MPos:0.000,0.000,5.000`, spec yq50 criterion 3).
- Recording the LinuxCNC run as fixtures (events, transcript, README rows).

In (Part B): the controller switch in the CLI of `machsim-ctl run` and `machsim-server --live`, the
launcher in `machsim-firmware-io` (start LinuxCNC, wait for the `linuxcncrsh` port, start
`halsampler`, convert, stop cleanly), idle rebasing for LinuxCNC, the same
state stream, view, stock and tool table. **(Proposal)** The flag is `--controller grblhal|linuxcnc`
(default `grblhal`): `--firmware <path>` already means "the simulator binary" in both tools (yq50,
b9zd) and keeps it, for LinuxCNC pointing at the launcher script or the install directory. The issue
text says `--firmware linuxcnc`; this keeps old command lines working.

Out:
- Real-time or hardware: PREEMPT_RT, `rtai`, real parallel ports or Mesa cards, `latency-test`.
- A GUI (AXIS, gmoccapy, qtvcp), Vismach, HAL scope; LinuxCNC's own simulated 3D preview is not used.
- The GRBL protocol on LinuxCNC (no `$I`, no `?`): LinuxCNC speaks `linuxcncrsh` over TCP (no serial,
  no pty) and a G-code sender for GRBL does not connect to it; Part B documents this.
- Probing (G38.x), limits, feed hold, jog, homing sequences beyond what a `linuxcncrsh` program needs
  (the machine starts homed through `HOME`/`HAL` settings of the config, or `set home`).
- Speeding up the simulation: LinuxCNC threads are periodic and wall-clock driven; `--speed` other than 1 is refused (not an error of the tap).
- Kinematics other than `trivkins` (cartesian), a tool length offset from LinuxCNC's tool table (the machine config of ed3f owns tools), spindle rpm accuracy as for grblHAL.
- Containers for anything but LinuxCNC; CI jobs that build LinuxCNC (Part B decides what runs nightly); FluidNC, Marlin and others (slice 8).

## What needs the customer (system packages)

This host (Arch Linux x86_64, 2026-12-12) has no `linuxcnc`, `halrun`, `podman` or `docker`, and the spike could
not install anything without root. Whichever way of Frage x3vg is taken, one of these happens once:

| Way | Customer action (Arch) | Then |
|---|---|---|
| A | `sudo pacman -S --needed tcl tk bwidget boost libmodbus glu python-yapps2 intltool python-psutil` (list from the spike of issue #2, from reading the build, not tried; the script prints more if the build finds more) | LinuxCNC is built from the pinned tag into `firmware/linuxcnc/` as the user |
| B | nothing (the script tries to build the missing parts into `firmware/` as the user; a time box of one factory session) | if it fails the issue becomes `factory:blocked` and asks for A or C |
| C | `sudo pacman -S podman` (rootless use needs `/etc/subuid` and `/etc/subgid` entries for the user; the script checks and prints the two lines to add, to verify on this host); `docker` also works | the pinned Debian-based image is pulled or built by `scripts/build_linuxcnc.sh` |

AUR: a `linuxcnc` package may exist; it installs system-wide and its version moves with the AUR, so the factory
does not use it (it would not be reproducible); the customer may still use it with `--firmware`.
Nothing else is needed: no RT kernel, no `sudo` at run time, no changes to `/etc` for uspace.

## Acceptance criteria

Part A (every criterion is answered with a number or a transcript in the ADR and the fixtures):
1. Given `scripts/build_linuxcnc.sh` on a clean `firmware/` and the customer action of the chosen way, when it runs, then it ends with exit code 0 and prints the LinuxCNC version and the pinned tag or digest; a second run changes nothing and takes under 10 s; without the action it exits non-zero with one line naming the missing package or program.
2. Given the built LinuxCNC, when `linuxcnc firmware-configs/linuxcnc/machsim-3axis/machsim-3axis.ini` is started with no `DISPLAY` environment variable and no X server, then it stays running (no GUI, no real-time kernel, started as the normal user), the `linuxcncrsh` TCP port accepts a connection within 30 s, and `halcmd show pin stepgen` lists `stepgen.0` to `stepgen.2`.
3. Given that run and a client that sends `hello EMC machsim 1.0`, `set enable EMCTOO`, `set mode auto`, `set open <abs path>/grblhal-3axis.nc`, `set run`, then the program of `tests/fixtures/grblhal-3axis.nc` runs to its end (state idle again) without an error message, and the client can read the machine position (`get abs_act_pos`) afterwards.
4. Given the sampler tap and the same run, when `halsampler` output is converted, then the converted event file parses with the parser of spec w51j, holds step events on the three axes, a spindle on event with the speed of `S12000`, flood coolant on and off, and a tool-changed event for T1; the number of lost samples (sampler overruns) is 0, and the run fails with a message if it is not.
5. Given the converted events of that run, then the step counts per axis (sum of steps with their sign) equal the final machine position times 250 within 1 step per axis, and the position of the last `linuxcncrsh` read agrees with that sum within one step (0.004 mm). (The tap is cross-checked against LinuxCNC's own position, as grblHAL's `?` status is for yq50.)
6. Given the fixture program on grblHAL (recorded final `MPos:0.000,0.000,5.000`) and on LinuxCNC, then the final tool position of both is equal within one step per axis (0.004 mm), and the per-axis minimum and maximum positions reached are equal within 0.02 mm. Differences in dialect that need a changed line in the program (for instance the drill cycle or an arc) are written as a table of "line, grblHAL meaning, LinuxCNC meaning" in the fixtures README, not hidden.
7. Given the time stamps, then the time of the first and last step differ from the sample index times the base period by 0 (they are the same number), the intervals inside motion of two runs of the same program are equal in count of steps, axes and directions, and at most 0.1 percent of them differ by more than 2 base periods; the spike records the numbers and says what the dwell `G4 P2` and the `M6` wait look like (idle marker source: a HAL pin such as `motion.motion-inpos`, or a threshold on a gap without steps; the spike names the one that works).
8. Given the run, then wall time of the 3-axis program is within 10 percent of its simulated time (LinuxCNC runs in real time; the number is measured and written down, as for grblHAL), and the CPU time of the process group is recorded (not a limit).
9. Given the fixtures `tests/fixtures/linuxcnc-3axis.events.txt.gz` (and `linuxcnc-3axis.transcript.txt`), then they are recorded from criterion 3 once, listed in the README with the LinuxCNC version, config revision and base period, and the gate tests (no LinuxCNC needed) run the converter on a recorded `halsampler` output file and expect the event file byte for byte.

Part B:
10. Given `machsim-ctl run --controller linuxcnc --gcode tests/fixtures/grblhal-3axis.nc --events out.txt`, when it runs with a built LinuxCNC, then it needs no other option, exits 0 after the job, writes `out.txt` that parses with `machsim-core`'s parser (summed per axis equal to the final position within one step) and its stdout prints `tcp 127.0.0.1:<port>` of `linuxcncrsh` first.
11. Given `--controller linuxcnc --speed 0` or any `--speed` other than 1, then it exits non-zero with one line saying that LinuxCNC runs in real time only.
12. Given a client that connects to the printed port while a job runs, then it speaks `linuxcncrsh` (its own replies, unchanged; `hello` is answered with `HELLO ACK`), and TCP binds to 127.0.0.1 only; `--pty` with `--controller linuxcnc` exits non-zero with one line saying that there is no serial protocol.
13. Given the missing LinuxCNC, a taken port, or LinuxCNC exiting early, then it exits non-zero with a one-line cause (for the missing install, naming `scripts/build_linuxcnc.sh`), and no `linuxcnc`, `halsampler`, `milltask`, `rtapi_app` or `linuxcncrsh` process of the run is left over (also after SIGINT or SIGTERM).
14. Given `machsim-server --live --controller linuxcnc --gcode <file>` and `machsim-app`, then the view shows the same 3-axis machine, the tool on its path, the stock cut as in m585 and the tool change of ed3f, with the spike's program, and the position readout of the view at the end equals the final position of criterion 6 within one step.
15. Given two runs of the same program with a sender that waits 5 s between two lines, then the processed event streams (after idle rebasing, the fixed gap of yq50) are equal in count of steps, axes, directions and in `at` of every event except for at most 2 base periods in at most 0.1 percent of the intervals.
16. Given the gate (`cargo nextest run --workspace`), then no test needs LinuxCNC (stand-in process that replays a recorded `linuxcncrsh` and `halsampler` transcript, as for grblHAL); tests with the real LinuxCNC are `#[ignore]` (nightly) and say which criterion they cover.
17. Given `docs/` and the README, then the way of Frage x3vg is described in one page (`docs/guides/linuxcnc.md`): what to install, how to build, how to run a job and see it, and what does not work (criteria 11 and 12).

## Fragen

**Frage x3vg (INSTALL)**: How does LinuxCNC get onto the machine the factory builds on? A: the customer installs the Arch packages listed above once; the script builds the pinned tag into `firmware/linuxcnc/` as the user. B: the script builds every missing dependency in user space (no root; tcl/tk, boost headers, libmodbus, yapps, psutil from source or PyPI). C: LinuxCNC runs in a container (podman or docker) from a pinned Debian-based image with LinuxCNC's own Debian packages; the host needs only `podman`. **Recommendation: C**: the build is the distribution's tested one, pinned by image digest, independent of Arch's rolling libraries and the same in CI and for every developer; the cost is one package, a container runtime and some disk (about 1 GB); the sim needs no privileges, no RT kernel and only loopback ports. Neither `podman` nor `docker` is installed here, so C needs the customer's one command too. **Default if unanswered: B**, time-boxed to one factory session; it asks nothing of the customer and nothing is blocked while the factory tries; if it does not work the issue is labelled `factory:blocked` with the exact commands of A and C. (A is the same effort for the customer as C but less reproducible; B is the least reproducible and the most fragile.)

**Frage k9t5 (FLAG)** **(Proposal, decided, vetoable at the demo)**: `--controller grblhal|linuxcnc` instead of `--firmware linuxcnc`, because `--firmware <path>` already exists (yq50, b9zd). Default as written.

## Lead notes

- (2026-12-13, lead decision, issue #45, criteria 7, 12, 15) The live timing tests flaked because the config had a 25 000 ns base thread
  and a 1 ms servo thread, which uspace without real time runs as two unsynchronised pthreads: under load the step counts of two
  runs differed by up to 6 steps and up to 2.7 percent of the intervals by more than 2 periods. The cause is ours, so it is fixed in
  the config (revision 2: one 25 000 ns thread for `stepgen`, `sampler` and the motion controller; `BASE_PERIOD = 0`), not by
  widening a tolerance; the criteria and the tests are unchanged. Evidence and numbers: ADR aafb, row "Time stamps and determinism".
- (2026-12-12, lead decision, criterion 13) A run whose `halsampler` delivers no rows at all is an error: `machsim-ctl` exits
  non-zero with one line ("halsampler delivered no samples, so the run has no events"), not 0 with an empty event file.
  SIGTERM and SIGINT stop LinuxCNC completely, including `linuxcncsvr` (it runs in a session of its own).
- (2026-12-12, lead decision) Live runs use a temporary run directory (a copy of the config); nothing is written into `firmware-configs/`.
