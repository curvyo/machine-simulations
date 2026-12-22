# FluidNC as the third controller

Spec [08pf](../../specs/08pf-fluidnc-controller/specification.md), ADR [aafb](../adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md)
("FluidNC measured"). FluidNC's POSIX build (the ESP32 firmware on a PC, no board) runs as a separate process; its stepper
interrupt is tapped on a simulated 1 MHz clock and comes out as the same event file as grblHAL's, so the view, stock and tool
table are unchanged. FluidNC speaks Grbl 1.1, so the same senders connect to it.

## Install

Nothing beyond Python 3, git and a C++ toolchain (gcc, g++). No `sudo`.

```text
scripts/build_fluidnc.sh
```

It fetches FluidNC at a pinned commit into the gitignored `firmware/fluidnc/`, installs PlatformIO into `firmware/venv`
(packages in `firmware/pio-core`), applies the five patches of `firmware-patches/fluidnc-*.patch` and builds
`firmware/fluidnc/.pio/build/linux_x86_64/program`. The first run takes about 35 s (more when PlatformIO has to download its
toolchain), a second run changes nothing; a changed patch rebuilds. A missing tool or a patch that does not apply is one line.

## Run a job

```text
cargo run -p machsim-ctl -- run --controller fluidnc --gcode tests/fixtures/fluidnc-3axis.nc --events out.txt
cargo run -p machsim-server -- --live --controller fluidnc --gcode tests/fixtures/fluidnc-3axis.nc   # then machsim-app
```

`machsim-ctl` prints `tcp 127.0.0.1:<port>` first: that is FluidNC's telnet port, and a Grbl 1.1 sender (ioSender, UGS, Curvyo's
connector) can connect to it while the job runs; `--pty` offers the same as a serial port. Without `--gcode` it waits for a
sender until SIGINT or SIGTERM. `--firmware <path>` points at another build of the program, `--tap <file>` keeps FluidNC's raw
tap file (for recording fixtures). The machine is `firmware-configs/fluidnc/machsim-3axis/config.yaml` (250 steps/mm, as the
other controllers); it is copied into a run directory, nothing is written into the repository.

The job runs on a simulated clock, so it takes a fraction of a second (the 3-axis program: 15.3 s simulated in 0.4 s). Two runs
give the same file. A sender that waits between two lines changes nothing; a dwell (`G4 P2`) keeps its two seconds.

## What does not work

- `G81` and the other canned cycles: FluidNC answers `error:20` and the job stops (`fluidnc-3axis.nc` is the 3-axis program
  without its three drill holes).
- `--speed` other than 0: FluidNC has no real-time pacing here (refused in one line).
- A machine with a tool setter or touch plate (`--machine` with probes): needs `--controller grblhal`.
- Probe, limit and door inputs, homing, WiFi, WebUI, SD card, HTTP (`$HTTP/Enable` is off); a tool change (`T1 M6`) is accepted
  at once, FluidNC has no changer configured (the changer is the machine config's).
- The spindle speed is FluidNC's PWM duty times 24 000 rpm: S12000 reads 11 880 rpm (one duty step of 200 under).
- Program line markers (`L`, spec 8s5x) are not written: the G-code panel shows the program but does not follow the line.
- The telnet port is on 127.0.0.1 only (a patch: upstream's emulator binds every interface), and `scripts/build_fluidnc.sh`
  needs the network the first time.

## Tests

The gate runs against `tests/stand-in/fluidnc_stand_in.py` and recorded files (`tests/fixtures/README.md`). The tests with the
real FluidNC are `#[ignore]`:

```text
scripts/build_fluidnc.sh && cargo nextest run --workspace -E 'test(/fluidnc|08pf/)' --run-ignored only --no-fail-fast -j 1
```
