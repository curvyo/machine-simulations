# Spike 2: more controllers (issue #9)

Throwaway code on `spike/more-controllers`, never merged. The result is in ADR aafb on `main`
(`docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md`, section "Spike 2: more controllers").
Host: Arch Linux x86_64, GCC 16.2.1, glibc 2.44, 8 cores, no root, no system packages installed.

## Layout

| Path | What |
|---|---|
| `scripts/build_more_controllers.sh` | Fetches FluidNC, Marlin and g2core at pinned commits into the gitignored `firmware/more/`, applies the patches, builds the three host programs (51 s from scratch with a warm PlatformIO cache). PlatformIO goes into `firmware/venv`, g2core's 32-bit C library is unpacked from the Arch `lib32-glibc` and `lib32-gcc-libs` packages into `firmware/lib32-root`. |
| `scripts/run_more_controllers.py` | Runs `3axis.nc` (the grblHAL spike program) twice per controller, writes `firmware/more/run/<controller>/<a,b>/events.txt` in the grblHAL tap line format and prints the summary and the determinism check (`transcripts/summary.txt`). |
| `patches/fluidnc-posix-tap.patch` | FluidNC: new stepping engine `Tap` (`FluidNC/posix/tap_engine.cpp`, 105 lines) plus 3-line hooks in `capture/gpio.cpp` and `capture/PwmPin.cpp`; 4 lines in `posix/Console.cpp` fix the build on glibc 2.44 (`B10000000` from `termios.h` clashes with Arduino's `Binary.h`; upstream already undefines the other baud macros). |
| `patches/marlin-linux-cnc-config.patch` | Marlin: `Configuration.h`/`Configuration_adv.h` for a 3-axis CNC on `BOARD_SIMULATED` (no extruder, 250 steps/mm, spindle and coolant on pins 140-143, no min software endstops) and `#define GPIO_LOGGING` in `HAL/LINUX/main.cpp`. No code change. |
| `configs/fluidnc/native_localfs/config.yaml` | FluidNC machine: XYZ 250 steps/mm, step pins `gpio.0-2`, direction `gpio.3-5`, PWM spindle `gpio.6/7`, coolant `gpio.8/9`, engine `Tap`. |
| `configs/g2core/setup.gcode` | g2core JSON settings: motors 1-3 on X/Y/Z, 250 steps/mm, axes enabled. |
| `scripts/ok_sender.py` | Line sender with `ok` handshake over stdin/stdout (Marlin), `stdbuf -o0` because the LINUX HAL never flushes stdout. |
| `scripts/marlin_gpio_to_events.py`, `scripts/g2_steps_to_events.py` | Converters into `<tick> S <step_bits> <dir_bits>`. |
| `scripts/summarize_events.py`, `scripts/compare_runs.py` | From `spike/firmware-tap`. |
| `transcripts/` | Event files of both runs (`.gz`), FluidNC output, Marlin transcript, g2core recording, `summary.txt`. |

Rerun from the repository root: `bash spike/scripts/build_more_controllers.sh && python3 -I spike/scripts/run_more_controllers.py`.

## Results (3-axis program; grblHAL for reference: X 33 000, Y 20 498, Z 19 250 steps, final 0, 0, 1250)

None of the three knows G81, so the three drill holes are missing (Z 7 250 instead of 19 250 steps);
the rest of the program runs on all three.

| | FluidNC `166deb8` | g2core `2007f9b` | Marlin `e7f30d6` (LINUX HAL) |
|---|---|---|---|
| Host build | Upstream POSIX target `pio run -e linux_x86_64` (Arduino-Emulator), 29 s clean; needs the 4-line glibc 2.44 fix. | Upstream `sim/` (2026): unmodified motion sources, `make -C sim`; needs `-m32` (static link against the unpacked lib32 packages). | Upstream `pio run -e linux_native`, 8 s; needs a CNC configuration (LINUX HAL has no `PWM_PIN`, so spindle on/off only). |
| Tap | Patch: stepping engine `Tap` (engines are a plug-in table, `step_engine_t`). | **None**: `--steps <file>`, one line per pulse `tick motor dir`. Plus `--out` JSON lines (`seg`, `out` pins, `tx` replies). | **None**: built-in `GPIO_LOGGING` writes every pin edge to `all_gpio_log.csv`. |
| Clock | Simulated 1 MHz: sum of the step-timer periods FluidNC asks for. Advances only while stepping: idle, `G4` and spindle delays are 0 in the stream; `I 0`/`I 1` markers at timer start/stop (144 in this run). | Simulated 400 kHz DDA tick (2.5 us); the main loop advances it, including SysTick, dwells and idle. | Host wall clock (`high_resolution_clock`) and POSIX timer signals; the HAL itself says "not fit for the purpose". |
| Steps | 33 000 / 20 500 / 7 250, final 0, 0, 1250 | 33 001 / 20 503 / 7 255, final 1, 1, 1251 (one step over per axis, and Y/Z steps 1 tick apart: to investigate) | 33 000 / 20 500 / 7 250, final 0, 0, 1250 |
| Determinism (2 runs) | Identical: 58 769 events, every interval equal. | Byte-identical recordings and step files. | Same 60 750 events and directions, 60 644 of 60 748 intervals differ (up to 182 us). |
| Speed | 15.6 s simulated in 0.16 s wall. | 23.4 s simulated in 0.69 s wall. | Real time only: 18.9 s in 19.6 s wall, 58 s CPU (3 busy threads). |
| Spindle, coolant, M6 | PWM duty and enable pin, flood on/off seen; `T1 M6` accepted (no ATC configured). | `out` records: spindle enable/direction, PWM ramp, coolant pins. | Spindle enable pin 140 and flood pin 142 edges. `M30` and `G54` unknown in this configuration. |
| Front ends | stdin/stdout console (`-c` lines, raw termios) and a telnet server on `$Telnet/Port`. Default 23 needs root and the emulator's `bind()` retries forever, so the runner presets 23023 in the NVS file. Telnet input works (a jog moved 750 steps), but the replies did not come back over telnet in the spike; it binds `INADDR_ANY`. | None interactive: program and setup are files, replies are recorded. A stream input needs a host `xio`. | stdin/stdout only (no flush; `stdbuf -o0` or a pty). |
| Protocol | Grbl 1.1 compatible plus `$` settings and YAML config. | g2core text and JSON (`{"xvm":...}`), not GRBL. | Marlin G-code, `ok` handshake. |
| Licence | GPL-3.0-or-later | GPL-2.0 (BeRTOS exception for component files; `sim/` GPL-2.0-only) | GPL-3.0-or-later |

Better Marlin target, not tried: `simulator_linux_*` (`HAL/NATIVE_SIM` with MarlinSimUI) has its own
virtual-time kernel but needs SDL2, SDL2_net, OpenGL and GLM and opens a window.

## Not feasible

- **Smoothieware** v1 (`91fe428`, LPC1769, mbed) and SmoothieV2 (`2543c4c`, STM32H745, FreeRTOS):
  no host build; the unit tests (`rake testing=1`) run on the board. `StepTicker` and `Pin` write
  LPC registers directly. QEMU has no LPC17xx or STM32H7 machine. A host port is a new HAL.
- **RepRapFirmware** (`6f8cc39`, 3.7-dev): builds only for the Duet SAME70 and SAME54 boards
  (`Boards.cmake`), with the hardware layer in the separate CoreN2G repository; its "simulation mode"
  (M37) estimates print time on the board and emits no steps. QEMU has no SAME70/SAME5x machine.
