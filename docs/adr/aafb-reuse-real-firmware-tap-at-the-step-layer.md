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
| Interfaces | stdin/stdout (pty-able) and `-p <port>` raw TCP; Ctrl-F (0x06) on the stream stops it cleanly once idle; SIGTERM loses buffered output. |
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

### LinuxCNC sim (B, HAL tap) - not verified

| Question | Answer |
|---|---|
| Build and run | Not installed (`linuxcnc`, `halrun` missing). A user-space build lacks on this host: tcl, tk, bwidget, boost headers, libmodbus, glu, yapps2, intltool, psutil (Arch packages `tcl tk bwidget boost libmodbus glu python-yapps2 intltool python-psutil`, or the AUR `linuxcnc` package). Not tried, per the brief. |
| Where the steps come out | From source: sim configs with step generators load `stepgen` in `base-thread` (`configs/sim/qtplasmac/sim_stepgen.tcl`, `configs/sim/axis/corexy/*`); most `configs/sim/axis/*.ini` loop `motor-pos-cmd` back without stepgen. Tap: the standard `sampler` component on `stepgen.N.step/dir` (or `stepgen.N.counts`) in the base thread, read by `halsampler`; time = sample index x base period. No patch to LinuxCNC. |
| Time, speed, M-codes, probing | Not verified. Expected: time resolution one base period; real time only (threads are periodic); spindle, coolant, M6 and probe are HAL pins (`spindle.0.on`, `iocontrol.0.tool-change`, `motion.probe-input`). |
| Licence | GPL-2.0 (repository licence). |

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
3. The spindle rpm reaching the driver stayed 1000 after `$30=24000`; the tap may need
   `grbl.on_spindle_programmed` instead.
4. LinuxCNC and QEMU are unverified on this host; both need packages the customer installs.

**Frage yw06 (TAP)** (asked on issue #2, 2026-12-11): A: accept with changes (grblHAL with the `-E` patch, grbl-sim dropped, LinuxCNC via HAL sampler, QEMU later); B: keep grbl-sim as a second GRBL target. Default A; the factory builds on A.
