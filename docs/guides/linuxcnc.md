# LinuxCNC as the second controller

Spec [td2h](../../specs/td2h-linuxcnc-target/specification.md), ADR [aafb](../adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md).
LinuxCNC runs as a separate process in sim mode (no real-time kernel, no GUI); its `stepgen` step pulses are read with HAL's
`sampler`/`halsampler` and become the same event file as grblHAL's, so the view, stock and tool table are unchanged.

## Install (Frage x3vg, way B: nothing for you to install)

```text
scripts/build_linuxcnc.sh
```

Needs git, curl, tar, bzip2, gcc, g++ and make. It downloads a pinned micromamba (conda-forge: Python 3.11, Tcl/Tk 8.6, Boost,
autotools, libraries), clones LinuxCNC `v2.9.9` and builds it in place, all below the gitignored `firmware/` (about 2 GB,
about 5 minutes the first time; the second run prints the version and does nothing). No `sudo`. If the script stops, it prints
one line and the log file (`firmware/lcnc-configure.log`, `firmware/lcnc-make.log`).

## Run a job

```text
cargo run -p machsim-ctl -- run --controller linuxcnc --gcode tests/fixtures/grblhal-3axis.nc --events out.txt
cargo run -p machsim-server -- --live --controller linuxcnc --gcode tests/fixtures/grblhal-3axis.nc   # then machsim-app
```

`machsim-ctl` prints `tcp 127.0.0.1:<port>` first (the `linuxcncrsh` port; a client may connect and speak `linuxcncrsh`
while the job runs), then `position X Y Z` when the program ends, and leaves `out.txt` (`--rebased` as for grblHAL).
Without `--gcode` it waits for a sender until SIGINT or SIGTERM. `--firmware <path>` is the `firmware/linuxcnc-env.sh` that
the build script writes (or the directory that holds it). Startup takes about 10 s; the 3-axis program runs 28 s.

## What does not work

- `--speed` other than 1: LinuxCNC runs in real time only (refused).
- `--pty`: LinuxCNC has no serial protocol (`linuxcncrsh` is TCP); a GRBL sender does not connect to it.
- Probing, limits, feed hold, jog, homing; only the 3-axis `trivkins` config `firmware-configs/linuxcnc/machsim-3axis/`.
- Two LinuxCNC runs at once (fixed lock file and shared-memory keys). A killed run leaves a shared-memory segment;
  `ipcrm -M 0x48534130` removes it, and every start does that.
- **`linuxcncrsh` listens on every interface**, not only on 127.0.0.1 (upstream has no option; `machsim-ctl` picks a free
  port, but it is reachable from your network while a job runs). Mitigation until decided: a firewall rule, or a one-line
  patch of `emcrsh.cc` at build time (not applied; it needs a decision, see the ADR).
