# ADR aafb: Reuse the real firmware and tap it at the step layer

**Status:** Proposed (needs-customer: which firmware is reused and how)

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
