# Existing solutions (research of 2026-12-11)

What exists that we can run, tap or learn from. Facts come from the linked pages; anything marked
**to verify** is a spike question (specs/mw9q-machine-simulator/specification.md, slice 1).

## Controller firmware and software that runs without a machine

| Project | What it gives us | Licence / language | Notes |
|---|---|---|---|
| [grblHAL Simulator](https://github.com/grblHAL/Simulator) | The grblHAL core compiled for a PC (CMake). `-p <port>` starts a raw telnet server instead of stdin/stdout; on Linux a pty via `socat` gives a fake serial port. | GPL-3.0-or-later (Simulator and core files; `regex.c` MIT, `ngc_expr.c` GPL-2), C | Verified in the spike (ADR aafb): builds on Linux (GCC 16 needs `-include math.h`), `-t 1` real time or `-t 0` about 140x faster. Step pulses come out of `hal.stepper.pulse_start` (`stepperPulseStart` in `src/driver.c`) on the simulated 16 MHz clock; a 33-line `-E` patch logs steps, spindle, coolant and M6 with the tick. Probe and feed hold work over `-p` (probe pin toggled by `p` on stdin). |
| [grbl/grbl-sim](https://github.com/grbl/grbl-sim) | Original GRBL 0.9/1.1 on a PC, simulating the ATmega in a thread. | GPL-3.0, C | Last pushed 2018 (`9bdd165`); builds with GRBL v1.1h and `-fcommon`. Spike: steps visible as rising edges on the simulated `PORTD`, but real time at best, step timing not reproducible between runs, stdin/stdout only, drops the last lines at end of input. Not a target (ADR aafb). |
| [vgerber/grblHAL-sim](https://github.com/vgerber/grblHAL-sim) | A fork of the grblHAL simulator. | no licence file detected by GitHub | 0 commits ahead of and 473 behind grblHAL/Simulator, last push 2022: adds nothing. |
| [LinuxCNC](https://linuxcnc.org/) sim configs | The full controller with `configs/sim/axis/*.ini`, HAL `stepgen` components and simulated hardware; Vismach models draw machines in 3D. StepConf can create "simulated hardware". | GPL-2.0, C/C++/Python | Not installed on the spike host, so not run. Most `configs/sim/axis` configs loop `motor-pos-cmd` back without stepgen; stepgen sims exist (`configs/sim/qtplasmac/sim_stepgen.tcl`, `configs/sim/axis/corexy`). Tap without patching: HAL `sampler` on `stepgen.N.step/dir` in the base thread plus `halsampler`. Running without a real-time kernel: still **to verify**. |
| FluidNC (ESP32) | Grbl-compatible protocol with YAML machine config. | GPL-3.0, C++ | No PC build found; to verify. Same protocol as GRBL, so a GRBL-family front end covers the protocol side. |
| Marlin (native simulator board), Smoothieware, g2core, RepRapFirmware | Possible later targets. | various | **To verify** whether a PC build exists for each. |
| Mach3/Mach4 | Closed source (customer 2026-12-11). | closed | Out of scope. |
| Remora | Firmware that connects LinuxCNC to a microcontroller. | to verify | Covered by the LinuxCNC target. |
| [QEMU](https://www.qemu.org/) | Runs unmodified MCU images: `arduino-uno` (ATmega328P), several STM32 boards; ESP32 only in Espressif's fork; RP2040 only as an RFC (2026). | GPL-2.0, C | Spike (docs and source, not run: no `qemu-system-avr`/`avr-gcc` here): ATmega model lacks GPIO and the 8-bit timers GRBL uses for step-pulse reset and spindle PWM; STM32 F-series boards lack GPIO, the L475 board lacks timers. A tap needs a TCG plugin or new device models (ADR aafb). |

## Material removal and 3D views

| Project | What it gives us | Notes |
|---|---|---|
| [CAMotics](https://github.com/KimK/CAMotics) | Mature 3-axis G-code simulator with stock removal (C++). GPL-2.0-or-later. | A reference for results, not a dependency; it simulates G-code, not a controller. |
| GSim-RS ([write-up](https://dev.to/navrajkalsi/volumetric-simulation-of-g-code-3ik7)) | Rust voxel stock simulation driven by G-code and tool diameter. | Repository and licence to verify. |
| [PureCut CNC](https://purecutcnc.github.io/) | Browser app, voxel material removal replay. | Idea source only. |
| [cnccoder](https://github.com/tirithen/cnccoder) | Rust crate that writes G-code and CAMotics projects. | Useful to produce test programs. |
| [gcodekit5](https://github.com/thawkins/gcodekit5) | Rust CNC controller UI with a 2D toolpath view. | Idea source only. |

## What this means

Nobody found offers *controller firmware in the loop, tapped at the stepper pulses, with a 3D
machine, tool changer and stock*. The pieces exist: firmware that builds for a PC (grbl-sim,
grblHAL Simulator, LinuxCNC sim) and stock-removal algorithms (CAMotics, voxel/dexel papers). The
new work is the tap, the machine model and the 3D view. See ADR aafb.
