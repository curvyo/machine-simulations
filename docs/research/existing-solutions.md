# Existing solutions (research of 2026-12-11)

What exists that we can run, tap or learn from. Facts come from the linked pages; anything marked
**to verify** is a spike question (specs/mw9q-machine-simulator/specification.md, slice 1).

Which controller families we cover, which wait and which are closed (MASSO, Onefinity Redline, Ruida and others):
[controller-coverage.md](controller-coverage.md).

## Controller firmware and software that runs without a machine

| Project | What it gives us | Licence / language | Notes |
|---|---|---|---|
| [grblHAL Simulator](https://github.com/grblHAL/Simulator) | The grblHAL core compiled for a PC (CMake). `-p <port>` starts a raw telnet server instead of stdin/stdout; on Linux a pty via `socat` gives a fake serial port. | GPL-3.0-or-later (Simulator and core files; `regex.c` MIT, `ngc_expr.c` GPL-2), C | Verified in the spike (ADR aafb): builds on Linux (GCC 16 needs `-include math.h`), `-t 1` real time or `-t 0` about 140x faster. Step pulses come out of `hal.stepper.pulse_start` (`stepperPulseStart` in `src/driver.c`) on the simulated 16 MHz clock; a 33-line `-E` patch logs steps, spindle, coolant and M6 with the tick. Probe and feed hold work over `-p` (probe pin toggled by `p` on stdin). |
| [grbl/grbl-sim](https://github.com/grbl/grbl-sim) | Original GRBL 0.9/1.1 on a PC, simulating the ATmega in a thread. | GPL-3.0, C | Last pushed 2018 (`9bdd165`); builds with GRBL v1.1h and `-fcommon`. Spike: steps visible as rising edges on the simulated `PORTD`, but real time at best, step timing not reproducible between runs, stdin/stdout only, drops the last lines at end of input. Not a target (ADR aafb). |
| [vgerber/grblHAL-sim](https://github.com/vgerber/grblHAL-sim) | A fork of the grblHAL simulator. | no licence file detected by GitHub | 0 commits ahead of and 473 behind grblHAL/Simulator, last push 2022: adds nothing. |
| [LinuxCNC](https://linuxcnc.org/) sim configs | The full controller with `configs/sim/axis/*.ini`, HAL `stepgen` components and simulated hardware; Vismach models draw machines in 3D. StepConf can create "simulated hardware". | GPL-2.0, C/C++/Python | Not installed on the spike host, so not run. Most `configs/sim/axis` configs loop `motor-pos-cmd` back without stepgen; stepgen sims exist (`configs/sim/qtplasmac/sim_stepgen.tcl`, `configs/sim/axis/corexy`). Tap without patching: HAL `sampler` on `stepgen.N.step/dir` in the base thread plus `halsampler`. Running without a real-time kernel: still **to verify**. |
| [FluidNC](https://github.com/bdring/FluidNC) (ESP32, RP2040) | Grbl-compatible protocol with YAML machine config; upstream POSIX build (`pio run -e linux_x86_64`) with pluggable stepping engines, a stdin console and a telnet server. | GPL-3.0-or-later, C++ | Spike 2 (ADR aafb): builds here (plus a 4-line glibc 2.44 fix); a 105-line `Tap` stepping engine gives deterministic steps on a simulated 1 MHz clock, about 100x real time. Target. |
| [g2core](https://github.com/synthetos/g2) `sim/` | Upstream host build of the motion code (2026) with simulated hardware and time; `--steps` writes every pulse on the 400 kHz DDA tick, `--out` output pins and replies. | GPL-2.0 (BeRTOS exception), C++ | Spike 2: runs with no patch, byte-identical runs, about 34x real time; needs 32-bit libraries (`-m32`); input is a file, no serial or TCP yet; g2core JSON/text protocol. Target. |
| [Marlin](https://github.com/MarlinFirmware/Marlin) LINUX HAL / `NATIVE_SIM` | LINUX HAL (`linux_native`): headless, stdin/stdout, `GPIO_LOGGING` logs every pin edge. `NATIVE_SIM` (MarlinSimUI): GUI simulator with its own virtual clock. | GPL-3.0-or-later, C++ | Spike 2: LINUX HAL builds and steps, but runs on the wall clock in real time with non-reproducible intervals (as grbl-sim). `NATIVE_SIM` needs SDL2, OpenGL and GLM: to verify. |
| Smoothieware (v1 LPC1769, V2 STM32H745) | Laser/CNC/3D printer firmware. | GPL-3.0, C++ | Spike 2: no host build (tests run on the board), registers written directly, no QEMU machine. Renode spike (ADR vy7t, 2026-12-13): SmoothieV2 v1.0.12 release image on Renode's STM32H743 boots, reads `config.ini` from an SD image (with an IDMA fix), answers G-code on USART2 and steps, byte-identical in two runs; the timers need their 200 MHz clock set by hand. v1 (LPC1769): no Renode platform, stops in the IAP ROM call. |
| RepRapFirmware (Duet; STM32/LPC ports by TeamGloomy) | 3D printer/CNC firmware; M37 simulation mode estimates time on the board. | GPL-3.0, C++ | Spike 2: SAME70/SAME54 boards only, no host build, no QEMU machine. Renode spike (ADR vy7t): Duet 3 MB6HC (SAME70) image stops on the unmodelled step timer; STM32 port v3.6.4 (`skr3_h743`) runs after an ADC workaround but shows no console and never reads the SD card. |
| Mach3/Mach4 | Closed source (customer 2026-12-11). | closed | Out of scope. |
| Remora | Firmware that connects LinuxCNC to a microcontroller. | to verify | Covered by the LinuxCNC target. |
| [QEMU](https://www.qemu.org/) | Runs unmodified MCU images: `arduino-uno` (ATmega328P), several STM32 boards; ESP32 only in Espressif's fork; RP2040 only as an RFC (2026). | GPL-2.0, C | Spike (docs and source, not run: no `qemu-system-avr`/`avr-gcc` here): ATmega model lacks GPIO and the 8-bit timers GRBL uses for step-pulse reset and spindle PWM; STM32 F-series boards lack GPIO, the L475 board lacks timers. A tap needs a TCG plugin or new device models (ADR aafb). |
| [Renode](https://github.com/renode/renode) (Antmicro) | Emulates whole MCU boards and runs unmodified firmware images on a deterministic virtual clock; Python/C# hooks on GPIO pins; peripheral models in C#, loadable at run time; headless portable release, no root. | MIT, C# | Spike 2026-12-13 (ADR vy7t, [renode-spike.md](renode-spike.md)): v1.17.1. Good STM32H7 platform (GPIO, timers, USART, USB OTG device with an in-emulator CDC host, SDMMC, Ethernet, RCC); RCC ignores the firmware's PLL setup (timers at 64 MHz) and H7 SDMMC lacks IDMA. No LPC17xx, LPC43xx, SAM4E or SAME5x platform; SAM E70 only USART, Ethernet, TRNG. 0.03x-0.45x real time. |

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
grblHAL Simulator, LinuxCNC sim, FluidNC, g2core `sim/`, Marlin) and stock-removal algorithms (CAMotics, voxel/dexel papers). The
new work is the tap, the machine model and the 3D view. See ADR aafb.
