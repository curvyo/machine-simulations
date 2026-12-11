# Plan: machine simulator (rough)

Not an implementation plan yet: each slice gets its own spec and `plan.md` when it is scheduled.
Order and parallelism:

```text
1 tap spike ──┬─> 2 core ──> 3 3D view ──> 4 stock ──> 5 configuration
              ├─> 6 front ends (serial/TCP, run alone) ──> 9 Curvyo in CI
              └─> 7 LinuxCNC (after 2) ──> 8 more controllers (one spike each)
```

## First steps (this week)

1. Fragen answered 2026-12-11 (32hw A, 64nm A, vv2z A with LinuxCNC next); fce1 default A.
2. Slice 1, a spike on `spike/firmware-tap`, never merged: result goes into ADR aafb.
   - Build the grblHAL Simulator and grbl-sim from upstream (pinned commit) into `firmware/`.
   - Run a 3-axis test program (a pocket, a drill cycle, an arc) through each, stdin and `-p`.
   - Find where step/dir pulses appear: log, driver hook, or a small patch to the simulated driver.
     Record cost of a patch and the effect of "approximate real time".
   - Same question for LinuxCNC in sim mode: HAL `stepgen` outputs through `halcmd`/a HAL component.
   - And QEMU: does `qemu-system-avr` run a GRBL image, can the step/dir pins be read; what do STM32/RP2040/ESP32 boards give.
3. Write the specs of slices 2, 3, 6 from the spike's answer.

## Open technical questions

- Time base: does each firmware give us a usable timestamp per step, or do we derive time from the
  step rate and the planner's feed? (decides how `machsim-core` gets time)
- Do the PC builds support everything we need: spindle, coolant, tool-change (M6), probing?
- Can grblHAL's simulator run faster than real time, or should the view only be real time?
- LinuxCNC without a real-time kernel in sim mode: does it work on a plain Linux box and in CI?

## Reuse list

| Need | Reuse |
|---|---|
| MCU images as shipped | QEMU (AVR, STM32, ESP32 fork) |
| GRBL behaviour | grbl-sim, grblHAL Simulator (separate process) |
| LinuxCNC behaviour | LinuxCNC sim configs, HAL stepgen |
| Stock removal reference | CAMotics results as golden checks; heightmap/dexel algorithms from the literature |
| Test programs | cnccoder, Curvyo's CNC output |
| 3D | Bevy, glTF machine models |
| Senders for tests | ioSender, UGS, Curvyo connector |
