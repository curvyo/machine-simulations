# ADR aafb: Reuse the real firmware and tap it at the step layer

**Status:** Proposed (needs-customer: which firmware is reused and how). The spike of 2026-12-11
(issue #2, branch `spike/firmware-tap`) recommends **Accepted with changes**: B confirmed for grblHAL,
D postponed (see "Spike result"); left Proposed because the customer decides firmware reuse.

## Context

The customer wants to simulate several CNC controllers (GRBL, grblHAL, LinuxCNC, later FluidNC,
Smoothieware and others) with as much existing code as possible, running on their own and
observing "the stepper outputs, or as far behind as possible". Re-implementing every controller's
planner, acceleration and G-code dialect would repeat years of work and never match the real one.
Several controllers already build for a PC (`docs/research/existing-solutions.md`).

## Options considered

- **A. Re-implement each controller's behaviour in Rust.** Full control, pure core, WASM-able. Loses:
  the behaviour drifts from the real firmware, one dialect per controller to maintain, and it
  proves nothing about the real firmware.
- **B. Run the real firmware build as a child process and tap the step layer** (step/dir pulses
  with a timestamp, spindle, coolant, tool-change requests). Our code starts at "a step happened".
  The firmware stays upstream code. Costs: a build step per firmware, a tap per firmware, and
  approximate real time in some simulators.
- **D. Run the finished firmware binary in QEMU** (customer idea, 2026-12-11): the unmodified image
  for the real MCU (AVR for GRBL, STM32/RP2040/ESP32 for grblHAL and FluidNC) runs in an emulated
  board and we read the step/dir/spindle GPIO pins, through QEMU's GPIO/trace interface, QMP or a
  GDB watch. The furthest "behind" tap: nothing of the firmware is rebuilt for the PC. Costs
  (**to verify in the spike**): which boards QEMU models well enough (an AVR Arduino board exists;
  STM32 partly; ESP32 only in Espressif's fork; RP2040 support to verify), missing timers/peripherals
  that the firmware needs for step generation, and speed.
- **C. Hardware in the loop** (a real board's step outputs into the sim). Most real, needs
  hardware; kept as a later input type for the same step stream.

## Decision (Proposal)

B first and D as the second tap kind. One interface for everything behind the tap: a **step-event stream** (`axis`, signed steps,
simulated time in ns; plus spindle, coolant, tool-change events). Everything after it (machine,
tools, stock, 3D) is ours and identical for every firmware. Per firmware a small adapter in
`machsim-firmware-io` turns what the process gives (stdout/log, patched driver hook, HAL pins)
into step events. QEMU (D) is what runs a firmware that has no PC build, and lets one binary be tested exactly as shipped. A pure-Rust protocol emulator (option A) is a fallback only for a controller
that cannot be tapped, and needs its own ADR.

Front ends: the simulator offers a pty (serial) and a TCP port that talk the firmware's own
protocol, so existing senders (and Curvyo's connector) work unchanged; for the GRBL family these are
the firmware's own interfaces.

## Consequences

- Whether the tap works for each firmware, and whether QEMU runs a board's image far enough to step, is the first spike (spec mw9q, slice 1); the decision
  stands or changes on its result.
- Firmware sources are fetched and built in a pinned, gitignored `firmware/` directory, never
  vendored into the repo (ADR ad4v).
- Timing: simulators that run in approximate real time make the step stream timed by the
  firmware's own clock; the core uses the timestamps it is given and never reads a clock.

## Spike result (2026-12-11, issue #2)

Code, patches, G-code and raw transcripts: branch `spike/firmware-tap` (`spike/README.md`, never
merged). Host: Arch Linux x86_64, GCC 16.2.1, no root, no system packages installed.

### grblHAL Simulator (B) - works, the recommended GRBL-family target

| Question | Answer |
|---|---|
| Build and run on this PC | Yes. [grblHAL/Simulator](https://github.com/grblHAL/Simulator) `63fd410`, core submodule `ed377fe`; cmake from a venv; needs `-DCMAKE_C_FLAGS="-include math.h"` (GCC 14+ rejects an implicit `powf` in `stepper2.c`). |
| Where the step pulses come out | `hal.stepper.pulse_start` in the simulator's `src/driver.c` (`stepperPulseStart`), called from the stepper timer ISR on the simulation thread. The GPIO level is useless as a tap: step pins are set but never cleared, so consecutive steps of one axis show no edge. Built-in `-s` only samples positions per block or every `-r` seconds. |
| Per-step time stamp | Yes: `sim.masterclock`, the simulated 16 MHz tick (62.5 ns). Within motion the stream is deterministic: two fast runs and one real-time run of the 3-axis program gave the same 71 983 step events, and all but 15-17 of the 71 971 in-motion intervals were identical (the rest differ by 1-2 ticks). Idle time is not: with `-t 0` the clock runs ahead while the core waits for input or a tool-change acknowledgement, so the start time and gaps (here 13 s to 900 s) depend on the host. |
| Speed | `-t 1` real time (58 s simulated in 59 s wall); `-t 0` as fast as possible: about 500 s of motion in 3.5 s wall (about 140x), `-t N` any factor. |
| Tap patch cost | 33 added lines in 3 files (`-E <file>`: one line per pulse group, spindle, coolant, tool change, stamped with the tick). Upstream-friendly: one option beside the existing `-s`/`-b`; the README itself invites "output simulated step pulses over time". |
| M3/M5, M7/M8/M9 | Yes, through `spindleSetState` and `coolantSetState`. The rpm passed to the driver was 1000 even after `$30=24000` (open problem 3). |
| M6 | Yes, `grbl.on_tool_changed` chained in `driver_init`. With `$341=0` the core waits in state `Tool` until the sender sends cycle start `~`, so a plain stdin stream stops at the first M6; over TCP the spike's sender acknowledges and the run completes. |
| Probing | Yes over `-p`: toggling the probe pin by writing `p` to the simulator's stdin ends G38.2 with `[PRB:0.000,0.000,-2.228:1]`. The pin is a toggle: our machine model must set and clear it. |
| Feed hold | Yes: `!` gives `Hold:0`, `~` resumes (TCP). |
| Interfaces | stdin/stdout (pty-able) and `-p <port>` raw TCP (issue 118: the launcher picks the port by binding it with `SO_REUSEADDR` and keeps that socket, which never listens, until its first connection has been accepted, so no other process can take the port between the pick and the program's own bind; a program given with `--firmware` must set `SO_REUSEADDR` before it binds, as the patched simulator, FluidNC, the LinuxCNC shell and the stand-ins do); Ctrl-F (0x06) on the stream stops it cleanly once idle; SIGTERM loses buffered output. |
| Licence of the exact code | GPL-3.0-or-later (Simulator files and the core), except `regex.c` (MIT) and `ngc_expr.c` ("GPL Version 2", from LinuxCNC). Run as a separate process only (ADR ad4v). |

### grbl/grbl-sim with GRBL 1.1h (B) - runs, but too weak to build on

| Question | Answer |
|---|---|
| Build and run | Yes, [grbl/grbl-sim](https://github.com/grbl/grbl-sim) `9bdd165` (2018) inside [gnea/grbl](https://github.com/gnea/grbl) `v1.1h.20190825`; needs `-fcommon` (GCC 10+). |
| Where the step pulses come out | GRBL's own stepper ISR writes the simulated AVR register `PORTD`; Timer0 clears the pulse, so real rising edges exist. A per-tick watch of the port registers (the same "pin" view a QEMU tap would have) sees steps, spindle PWM and coolant. |
| Per-step time stamp | Yes (simulated 16 MHz tick), but not deterministic: two runs at `-t 1` and `-t 5` had the same 59 496 steps and directions, yet 51 737 of 59 495 intervals differed (up to 600 us). The AVR thread and the GRBL thread run on wall time; nothing holds the clock when step segments are late. |
| Speed | Real time at best: `-t 5` took 45 s for 48.5 s of simulated time; `-t 0` steps one tick per loop and ran at about 0.25x. |
| Tap patch cost | 35 added lines in 3 files, all in the simulator's own files; upstream is inactive since 2018. |
| M3/M5, M7/M8 | Yes (PWM register and coolant port seen). M6 and G81 do not exist in GRBL 1.1. |
| Probing, feed hold | Not verified: no TCP option, probe pin not simulated (a TODO in `grbl_interface.c`). |
| Interfaces | stdin/stdout only. It stops at end of input as soon as it looks idle, dropping the last queued lines (M5, M3, last G1 in the spike); a line-by-line sender over pipes or a pty stalled after about 15 s (not resolved within the time box). |
| Licence | GPL-3.0 (grbl-sim `LICENSE.md`; GRBL GPL-3.0-or-later). |

### LinuxCNC sim (B, HAL tap) - works (spec td2h part A, 2026-12-12)

Built and run on this host as the user, with no `sudo` and no patch to LinuxCNC. Frage x3vg default B applied.

| Question | Answer |
|---|---|
| Build and run on this PC | Yes. `scripts/build_linuxcnc.sh`: LinuxCNC `v2.9.9` (`633d470`), `--with-realtime=uspace`, run in place. The missing parts come from conda-forge through a pinned micromamba into `firmware/lcnc-env` (Python 3.11, Tcl/Tk 8.6, Boost 1.92 with Python, libtirpc, libusb, readline, libGLU, autotools, `yapps2` from PyPI); a C/C++ toolchain, git, curl and tar from the host. Clean build 34 s wall (195 s CPU, 8 cores), second run 0.004 s. Man pages are skipped (`GENERATED_MANPAGES=`, they need asciidoc). Started as the normal user with no `DISPLAY`: "POSIX non-realtime", stays up, `linuxcncrsh` listens after about 10 s. |
| Config | `firmware-configs/linuxcnc/machsim-3axis/`: `trivkins` XYZ, mm, 250 steps/mm, `stepgen` (position mode, step type 0, one base period for pulse, space and direction set-up/hold) in the one 25 000 ns servo thread (no base thread, see Time stamps; revision 2, issue #45), tool change and prepare looped back, `NO_FORCE_HOMING`, `DISPLAY = linuxcncrsh -p 5007 -n machsim`. Note: no `--` after `linuxcncrsh` in `DISPLAY` (getopt stops at it and the port stays 5007). |
| Sending G-code | `linuxcncrsh` over TCP works: `hello EMC machsim 1.0` (`HELLO ACK EMCNETSVR 1.1`), `set enable EMCTOO`, `set estop off`, `set machine on` (both needed: the loopback config starts in e-stop), `set mode auto`, `set open <abs path>`, `set run`, then `get program_status` (`RUNNING` then `IDLE`) and `get abs_act_pos`. The Python `linuxcnc` module was not needed. `linuxcncrsh` binds 0.0.0.0 upstream; a one-line patch (`firmware-patches/linuxcnc-rsh-loopback.patch`, applied by the build script, lead decision 2026-12-12) makes it bind 127.0.0.1 only. The tap itself needs no patch. |
| Where the steps come out | `sampler` (depth 65536, `cfg=bbbbbbbbbbfsb`) in the same 25 000 ns thread on `stepgen.N.step/dir`, `spindle.0.on/reverse/speed-out`, `iocontrol.0.coolant-flood/mist/tool-number` and `motion.in-position`, read by `halsampler -c 0 -t` (stdout, one row per 25 000 ns period, the first column is the sample index). The sampler starts disabled and the launcher enables it after `halsampler` has attached, so no sample is lost: **0 overruns** in every run. Converter: `machsim_firmware_io::halsampler_to_events`; tick = sample index x 400 (25 000 ns at 16 MHz). |
| Result of the 3-axis program | 72 208 and 72 194 step events in two runs (the same 33 000 / 20 488 / 19 250 steps per axis, final 0, 0, 1250 steps = `abs_act_pos 0 0 5.000`, identical to grblHAL's `MPos:0.000,0.000,5.000`). Per-axis minimum and maximum: grblHAL X 0..7500, Y 0..6249, Z -750..1250; LinuxCNC X 0..7500, Y 0..6250, Z -750..1250 (1 step apart). grblHAL took 20 498 steps on Y, LinuxCNC 20 488 (10 steps, 0.04 mm, it ends at the same place). |
| Time stamps and determinism | Time is the sample index times the base period, exact (the same number, criterion 7). LinuxCNC runs non-real-time here, so the servo thread jitters (spike, config revision 1 with a 25 000 ns base thread and a 1 ms servo thread; superseded by the paragraph below): per axis the direction sequence and the number of steps are equal in two runs, 7, 6 and 5 of about 32 990, 20 481 and 19 243 in-motion intervals (0.02 percent) differ by more than 2 base periods (at most 5 periods), and the number of simultaneous-axis step groups differs by 14. Idle gaps depend on the host (the first step at sample 71 559 and 72 310, the wait before it about 1.8 s). **Superseded 2026-12-13 (issue #45):** in uspace without real time (`SCHED_OTHER`) every HAL thread is its own pthread that sleeps to its own absolute wake-up time, behind one global lock, so the host decides how many base cycles lie between two servo updates; under 7 busy loops the two runs of the same program differed by up to 6 steps per axis and in 0.9 to 2.7 percent of the intervals, alone once in five runs (Z step 19 252 against 19 250, 164 far intervals), always at a direction reversal. Revision 2 of the config has no base thread: `stepgen.make-pulses`, `sampler.0`, the motion controller and `stepgen.update-freq` run in this order in one 25 000 ns thread, so a late wake-up delays all of them together. The step counts and directions are equal and no interval differs by more than 2 periods (0 of 72 714 in the test run), alone and under load; only the start of a move can move by one sample (the host decides when a command arrives). |
| Idle source | `motion.in-position` works: 1 at start, 0 when motion begins (273 samples before the first step), 1 again 121 samples after the last step before the tool-change group (`M9`, `M5`, `T2 M6`, `M3`), 0 when the next motion begins. It becomes the `I 0`/`I 1` markers of yq50 and the existing idle rebasing applies unchanged. The fixture has no `G4`; a dwell was not measured. The `M6` wait is inside the idle group (0.73 s between the last step and the first of the next move in this run). |
| Speed and CPU | Real time only: 27.3 s wall for 27.7 s of simulated time (both runs), no way to go faster. CPU of the process group: 1.7 to 1.9 s (`rtapi_app` 1.1, `halsampler` 0.6, `milltask` 0.1); not a limit. |
| M3/M5, M7/M8/M9, M6 | Seen as HAL pins: spindle on with `12000.0` at once (speed-out follows the `S` word, unlike grblHAL's 1000), flood coolant on and off, `iocontrol.0.tool-number` 1 then 2. Probing was not tried. |
| Cleaning up | LinuxCNC leaves a SysV shared-memory segment (key `0x48534130`, the sampler's) and a daemonised `rtapi_app` when it is killed or its script is only terminated; the launcher stops the script, runs `rtapi_app exit` and `ipcrm -M 0x48534130`. Two LinuxCNC instances cannot run at once (`/tmp/linuxcnc.lock`, fixed shared-memory keys). |
| Licence | GPL-2.0 (repository licence). Only run as a child process (ADR ad4v). |

### QEMU (D) - not runnable here, and upstream boards lack what GRBL needs

| Target | Answer |
|---|---|
| This PC | `qemu-system-avr`, `-arm`, `-xtensa` not installed, no `avr-gcc`. Missing Arch packages: `qemu-system-avr avr-gcc avr-libc avr-binutils` (plus `avr-gdb` for a GDB tap). Stopped there. |
| AVR `arduino-uno` (ATmega328P) | The machine exists ([hw/avr/arduino.c](https://github.com/qemu/qemu/blob/master/hw/avr/arduino.c)), but [hw/avr/atmega.c](https://github.com/qemu/qemu/blob/master/hw/avr/atmega.c) models only USART, the 16-bit timers and power reduction; GPIO ports and the 8-bit Timer0/Timer2 are "unimplemented" placeholders ([docs](https://www.qemu.org/docs/master/system/target-avr.html): "limited to USART & 16-bit timer devices"). GRBL steps on Timer1 (modelled), clears pulses on Timer0 and makes spindle PWM on Timer2 (not modelled). Port writes would only show as `-d unimp` log lines without a time stamp; a usable tap needs a QEMU TCG plugin or a GPIO model. Not verified. |
| STM32 | [stm32vldiscovery, netduino2/plus2, olimex-h405](https://www.qemu.org/docs/master/system/arm/stm32.html): timers and USART, **no GPIO**. [b-l475e-iot01a](https://www.qemu.org/docs/master/system/arm/b-l475e-iot01a.html) (STM32L475): GPIO with trace events, **no timers**. Neither runs a grblHAL STM32 image's step generation as shipped. |
| RP2040 | Not upstream; an RFC series ([patchew, 2026-07](https://patchew.org/QEMU/20260705220320.90395-1-gilles.grimaud@univ-lille.fr/)) is under review. |
| ESP32 | Only Espressif's fork ([docs](https://github.com/espressif/esp-toolchain-docs/blob/main/qemu/esp32/README.md)): UART, timer-group watchdogs, crypto, SD; the RMT/I2S/LEDC peripherals FluidNC and grblHAL use for steps and PWM are not mentioned. |

### Changes to the decision (Proposal)

1. **grblHAL Simulator is the GRBL-family target**, tapped by the `-E` patch (to be offered
   upstream; until merged it is applied at build time from a patch file, never vendored).
   grbl-sim is dropped as a target; GRBL 1.1 behaviour comes later through grblHAL's
   compatibility or QEMU.
2. **D moves behind slice 10** with its own spike once the AVR toolchain and `qemu-system-avr` are
   installed; it needs a TCG plugin (or GPIO/Timer0 models) before it can tap anything.
3. **Time**: the firmware's own simulated clock is the time base. Only intervals inside motion are
   reproducible; the adapter rebases idle gaps (no planned block, waiting for input or a tool
   change) to a fixed length so that the stream is deterministic (epic criterion 2).
4. **Inputs flow back**: probe, limit and door pins are driven by our machine model (grblHAL:
   stdin keys in `-p` mode today; a timed input path is open problem 2).

### Proposed `StepEvent` (for slice 2, `machsim-core`)

```rust
/// Simulated time since the firmware process started, from the firmware's own clock.
pub struct Ns(pub u64);
/// Bit i = axis i (X=0, Y=1, Z=2, A=3 ...), at most 8 axes as in grblHAL.
pub struct AxisMask(pub u8);

pub enum FirmwareEvent {
    /// One step pulse on every axis in `axes`, all at the same instant (one stepper ISR).
    /// `negative` holds the direction of those axes; it is the logical direction, after
    /// the firmware's invert masks are undone.
    Step { at: Ns, axes: AxisMask, negative: AxisMask },
    Spindle { at: Ns, on: bool, ccw: bool, rpm: Rpm },
    Coolant { at: Ns, flood: bool, mist: bool },
    /// The firmware has made `tool` current (M6 completed or M61).
    ToolChanged { at: Ns, tool: ToolNumber },
}
```

`at` comes from the firmware's clock tick: `Ns(tick * 1_000_000_000 / clock_hz)` with integer
division of the absolute tick, so rounding never accumulates (16 MHz: 62.5 ns per tick). Events
are ordered by `at`; equal `at` keeps the order of the source. Position, machine limits and feed
are derived by the core from steps and the machine's steps per mm, never taken from the firmware's
status report (that report is the cross-check of epic criterion 1). Wire form and
`format_version` belong to slice 2.

### Open problems

1. Idle-time rebasing (decision change 3) needs a reliable "firmware idle" signal in the stream
   (an extra event from the tap, or the planner state); or an upstream change that stops the
   `-t 0` clock while the core waits for input.
2. Probe and limit inputs are toggled by keys on stdin, untimed relative to the step clock;
   accurate probing needs the tap to accept "set pin at tick T" (a second small patch).
   *(2026-12-12: the probe input is decided in [ADR neer](neer-feedback-from-simulation-into-firmware.md):
   precomputed contact rules evaluated in the tap, not a timed pin from our side.)*
3. The spindle rpm reaching the driver stayed 1000 after `$30=24000`; the tap may need
   `grbl.on_spindle_programmed` instead.
   *(2026-12-14: cause found and fix decided in [ADR dnm7](dnm7-laser-model-and-power-from-the-firmware.md): the driver's
   `spindle_update_caps` call is commented out, so the active spindle keeps its boot range; the tap gains the `Q` event.)*
   *(2026-12-16: closed, built by spec qrdr parts A and B: `firmware-patches/grblhal-sim-event-tap.patch` enables
   `spindle_update_caps`, so `$30`, `$31` and `$32` take effect without a restart, and writes `M <on> <ccw> <S>` with three
   decimals and `Q <S> <duty> <period>` from the PWM path; `M3 S12000` after `$30=24000` gives `M 1 0 12000.000`.)*
4. QEMU is unverified on this host and needs packages the customer installs. LinuxCNC works (table above).

## Spike 2: more controllers (2026-12-12, issue #9)

Branch `spike/more-controllers` (`spike/README.md`, never merged): build and run scripts, patches,
event files of two runs each. Same host, no root; PlatformIO in `firmware/venv`. Program: the
3-axis fixture; none of the three runnable controllers knows G81, so their Z has 7 250 steps instead
of grblHAL's 19 250 (X 33 000, Y 20 500, final 0, 0, 1250 steps as grblHAL apart from the holes).

| | Host build | Tap | Clock and determinism | Speed | Front end, protocol | Licence | Verdict |
|---|---|---|---|---|---|---|---|
| FluidNC `166deb8` | Yes, upstream POSIX target `pio run -e linux_x86_64`, 29 s; a 4-line fix for glibc 2.44 (`B10000000` macro clash). | Patch: stepping engine `Tap` (105-line new file; engines are a plug-in table) plus 3-line hooks on GPIO writes and PWM duty. | Simulated 1 MHz, the sum of the step-timer periods; advances only while stepping (idle, `G4` and spindle delays are 0, idle markers at timer start/stop). Two runs identical in every interval. | 15.6 s simulated in 0.16 s. | stdin console and telnet (`$Telnet/Port`, default 23 needs root and the emulator's `bind()` retries forever; binds all interfaces; replies did not come back over telnet in the spike). Grbl 1.1 compatible. | GPL-3.0-or-later | **Feasible, first; built (spec 08pf, measured numbers below).** Size M. |
| g2core `2007f9b` | Yes, upstream `sim/` (2026, unmodified motion sources); needs `-m32`: the Arch `lib32-glibc`/`lib32-gcc-libs` packages unpacked into `firmware/` and linked statically (or `g++-multilib`). | **No patch**: `--steps` writes every pulse (`tick motor dir`); `--out` records output pins, segments and replies. | Simulated 400 kHz DDA tick (2.5 us), including dwell and idle. Byte-identical recordings. Ends one step over on positive single-axis moves (g2core's own, spec avqf criterion 5) and has three pulses one tick apart at block changes (criterion 6). | 22.9 s simulated in 0.5 s. | Files only (program and setup in, replies recorded); a pty or TCP front end needs a host `xio`. g2core text/JSON protocol, not GRBL. | GPL-2.0 (BeRTOS exception for components) | **Feasible, second; built (spec avqf, measured numbers below), batch only.** Size M. |
| Marlin `e7f30d6` | Yes, upstream LINUX HAL `pio run -e linux_native`, 8 s, with a CNC configuration (no extruder, spindle on/off only: the HAL has no `PWM_PIN`). | **No code patch**: the HAL's own `GPIO_LOGGING` define logs every pin edge. | Host wall clock and POSIX timer signals: real time only (3 busy threads), steps and directions equal, 60 644 of 60 748 intervals differ (up to 182 us), as grbl-sim. | Real time. | stdin/stdout only (unflushed). Marlin dialect. | GPL-3.0-or-later | **Feasible only via `NATIVE_SIM`** (MarlinSimUI, its own virtual clock; needs SDL2, OpenGL, GLM and a window: to verify). Size L. |
| Smoothieware `91fe428`, V2 `2543c4c` | No: LPC1769 (mbed) and STM32H745 (FreeRTOS) only; tests run on the board. | `StepTicker`/`Pin` write MCU registers directly. | - | - | - | GPL-3.0 | **Not feasible**: needs a new host HAL; QEMU has no LPC17xx or STM32H7 machine. |
| RepRapFirmware `6f8cc39` | No: Duet SAME70/SAME54 boards only, hardware layer in CoreN2G. | M37 "simulation mode" only estimates print time on the board. | - | - | - | GPL-3.0 | **Not feasible**: needs a host port of CoreN2G; QEMU has no SAME70/SAME5x machine. |

Consequences (Proposal): the step-event model holds unchanged for all three; ticks differ per
firmware (1 MHz, 400 kHz, 16 MHz) and the adapter converts them as before. A firmware whose clock
stops while idle (FluidNC) needs its idle markers to carry the gap, like the yq50 rebasing. Issues:
one per feasible controller (FluidNC, g2core, Marlin).

### FluidNC measured (spec 08pf, issue #29, 2026-12-13)

FluidNC `166deb8` (the spike's commit), five patches in `firmware-patches/fluidnc-*.patch`, config `firmware-configs/fluidnc/machsim-3axis/config.yaml`
revision 1, program `tests/fixtures/fluidnc-3axis.nc` (the 3-axis program without the three G81 holes). Recorded fixtures: `tests/fixtures/README.md`.

| | Result |
|---|---|
| Build (criterion 1) | `scripts/build_fluidnc.sh`: clean 33.4 s wall (196 s CPU, 8 cores, PlatformIO packages cached), second run 0.008 s; a changed patch (content hash) rebuilds. User space only (PlatformIO in `firmware/venv`), no `sudo`. |
| Run of the program (criterion 5) | Every line answered `ok`, final `<Idle\|MPos:0.000,0.000,5.000>`; X 33 000, Y 20 500, Z 7 250 steps (sum with sign 0, 0, 1 250), 55 422 step groups, 15.287 s simulated in 0.37 s wall including start-up. Spindle: S12000 arrives as PWM duty 99 of 200 = 11 880 rpm and S8000 as 7 920 rpm (FluidNC maps the percentage down by one duty step: 1 % under the program's value, the tap carries what FluidNC wrote); flood on and off; tool lines T1 and T2 from the `M6` hook. |
| Against grblHAL (criterion 6) | grblHAL on the same file: X 33 000, Y 20 498, Z 7 250 steps, final 0, 0, 1 250. Extremes (steps): X 0..7 500 on both, Y 0..6 250 (FluidNC) and 0..6 249 (grblHAL), Z -250..1 250 on both: at most one step (0.004 mm) apart. Differences: clock (1 MHz against 16 MHz), FluidNC's own acceleration and junction handling (Y has 2 steps more, nothing else differs), `G81` and the `G98` of the old program (FluidNC answers `error:20`). |
| Determinism (criterion 7) | Two runs: tap files and event files byte-identical (55 730 tap lines; the clock is the sum of the step-timer periods). |
| Idle and dwell (criterion 8) | A sender that waits 5 s between two lines: the rebased stream is the same text as without the wait (FluidNC's clock does not move while its timer is stopped, so no host time is in the tap). `G4 P2`: FluidNC's clock stands still in a dwell, so the `I 0`/`I 1` markers around it are at the same tick; the patch writes `D <ms>` at the start of every `dwell_ms` and the converter moves all later events by that time: the widest gap between two steps is 2.000 s plus one step (32 000 800 ticks of 16 MHz). The marker pairs themselves (141 pairs in this run) bracket one drained segment buffer, because FluidNC starts a cycle after every line, so they are not idle periods and the converter makes no idle groups of them (only the first `I 0` is tick 0, and the file starts with `0 I 1` as grblHAL's does). A tool change does not hold (no changer configured): `T1 M6` is `ok` at once and the stream is the same for any sender. |
| Telnet (criteria 3, 4) | The replies that did not come back in the spike: Arduino-Emulator's `SocketImpl::connected()` peeks the socket with `MSG_DONTWAIT`, takes `EAGAIN` of a quiet connection for a failure and then calls `getsockopt(SO_ERROR)` with an uninitialised `socklen_t`, which fails; `EthernetClient::connected()` retries for 5 s and reports the connection closed, so FluidNC's `TelnetClient` closed every client that was silent for 5 s and lost its replies; its `read()`/`available()` also block 200 ms each time nothing has arrived. `fluidnc-telnet-replies.patch` makes the hosted build peek, read, count and send on the socket directly (as the ESP32 branch already does for sending). The server of the emulator binds `INADDR_ANY` and retries a taken port forever; `fluidnc-telnet-loopback.patch` opens the listening socket on 127.0.0.1 itself (`ss -ltnp`: only `127.0.0.1:<port>`). |
| Tick rate | The tap is 1 MHz; the converter writes the event file on the 16 MHz clock every reader of event files uses (`ClockRate::GRBLHAL_SIM`, exact: x16), so `machsim-core` stays untouched and a recorded file needs no clock hint. |

### g2core measured (spec avqf, issue #30, 2026-12-13)

g2core `2007f9b` (the spike's commit), upstream `sim/` unpatched, setup `firmware-configs/g2core/setup.gcode` revision 1, program
`tests/fixtures/fluidnc-3axis.nc` (the 3-axis program without the three G81 holes). Batch only: `g2core-sim` runs to its end and
the launcher converts afterwards (Frage bmbm, default A). Recorded fixtures and the findings in full: `tests/fixtures/README.md`.

| | Result |
|---|---|
| Build (criteria 1, 2) | `scripts/build_g2core.sh`: clean checkout and build 4.0 s wall (19.7 s CPU, 8 cores, the two lib32 packages already downloaded; unpacking them takes part of it), second run 0.03 s. User space only, no `sudo`; `firmware-patches/` has no g2core file and `git status` of the checkout is clean after the build. In `lib32` mode `ldd` says "not a dynamic executable"; a changed checksum stops with the package name before anything is unpacked. |
| Run of the program (criterion 3) | Every line answered with status 0 (17 526 segments, 22.87 s simulated in 0.52 s wall including start-up); steps X 33 001, Y 20 503, Z 7 255; `end.pos` 1, 1, 1 251 (final within one step of 0, 0, 1 250). |
| One step over (criterion 5) | **g2core's own behaviour**, not our setup or the adapter: a positive single-axis move lands one step over (`G1 X1` 251 steps, `G1 X-1` -250, `G1 X1 Y1` 250/250, `G1 X1` then `G1 X0` 0), and g2core's last status report says X 0, Y 0, Z 5 mm while `end.pos` says 1, 1, 1 251. The planner's own sum of the `seg` steps is 0.001, 0.001, 1 250.000003: the float remainder above a whole step becomes a pulse and the following-error correction has no later segment to take it back. The adapter keeps the pulses; a run ends 0.004 mm over. |
| Close pulses (criterion 6) | **g2core's own behaviour**: minimum interval X 62.5 us, Y 2.5 us, Z 2.5 us; pulses closer than 40 us: X 0, Y 2, Z 1 (three of 17 526 segments). All three straddle the first tick of a new block (blocks 6 to 7, 26 to 27, 1 to 2 in the `--meta` lifecycle records): an extra correction pulse when the DDA loads a block. Not removed. |
| Against grblHAL (criterion 7) | Final 1, 1, 1 251 against 0, 0, 1 250 (one step); extremes X 0..7 501 / 0..7 500, Y 0..6 251 / 0..6 249, Z -250..1 251 / -250..1 250 (at most two steps = 0.008 mm); steps X 33 001 / 33 000 / 33 000, Y 20 503 / 20 498 / 20 500, Z 7 255 / 7 250 / 7 250 for g2core / grblHAL / FluidNC. Differences: the clock (400 kHz against 16 MHz), g2core's jerk-limited planner and the spindle ramp, which holds the program for 4 s of the 22.9. |
| Spindle (criteria 8, 9) | Pins 4 (enable, low = on), 5 (direction, high = `M3`), 6 (PWM duty); the setup maps the duty to `S` / 24 000, so `S12000` is exactly 12 000 rpm. g2core's own ramp, 5 rpm per millisecond, is kept: one `M` line per change, 4 004 lines (2 400 up to S12000, 1 600 up to S8000, four on/off lines); the final state is off. |
| Tool, coolant, lines (criteria 8, 10, 11) | The recording has no tool record, no coolant pin (the host build compiles both output numbers to 0) and no program line in `seg`; only `cmd` records with the `N` word of synchronous commands. The `T` and `C` lines are made from the `cmd` records and the program text (held behind a dwell and a spindle ramp); no `L` lines, the G-code panel shows the program without a current line. |
| Determinism (criterion 13) | Two runs: recordings, steps files and event files byte-identical (60 759 pulses, 53 433 step groups). |
| Idle (criterion 14) | `0 I 1` at tick 0, g2core's start-up (0.4 s) and the first spindle ramp (2.4 s) are plain time before the first step and become the gap in a rebased file; a dwell after the first step is plain time, one before it is a busy stretch inside the opening group. `G4 P2` keeps its 2 s with the gap 0 and 1 s. |
| Tick rate | The recording and steps are on the 400 kHz DDA tick; the adapter writes the 16 MHz clock every reader uses (`ClockRate::GRBLHAL_SIM`, exact: x40), so `machsim-core` stays untouched. |

**Frage yw06 (TAP)** (asked on issue #2, 2026-12-11): A: accept with changes (grblHAL with the `-E` patch, grbl-sim dropped, LinuxCNC via HAL sampler, QEMU later); B: keep grbl-sim as a second GRBL target. Default A; the factory builds on A.

## Update (2026-12-12, spec 8s5x): the tap's `L` event

The tap gained a program-line event, `<tick> L <line>`, written in `stepperPulseStart` just before the first step of a
block whose line number differs from the last one written. The number is a field the tap adds to the core's `st_block_t`
(copied from `plan_block_t.line_number` when a block is prepped); the patch file therefore also changes `stepper.h` and
`stepper.c` of the grbl core submodule, and the build script applies it to both trees. The core is still not vendored.
`-E` is opened for appending so that a sender can write the program block first.

**Note 2026-12-13 (customer):** option D (QEMU) is dropped. The PC builds of the controllers cover the need; issue #11 is closed as not planned.

**Note 2026-12-13 (later, Frage phj5):** for Smoothieware and RepRapFirmware only, MCU emulation is back as a proposal, with
Renode instead of QEMU: SmoothieV2's release image boots in Renode, reads its SD config, answers G-code and steps
deterministically; RRF did not get that far. See [ADR vy7t](vy7t-mcu-emulation-for-firmware-without-a-pc-build.md). The
"QEMU dropped" note above stands; the Spike 2 verdicts "Not feasible" for these two are superseded by vy7t if it is accepted.

**Note 2026-12-26 (architect, spec [zr2q](../../specs/zr2q-grblhal-tool-change-sequences/adrs.md), issue #55; Proposal):** a file the
real firmware executes as part of a machine's configuration, as grblHAL runs `tc.macro` from its SD card on `M6`, is configuration
like its `$` settings, not an emulation: the harness may ship one per machine and mount it with the simulator's `-d`. What such a
file does is written by hand in G-code; our code does not generate the sequence. Positions the macro reads from
parameters the harness sets with setup lines from the machine file are configuration too (Frage wap6, default D).
