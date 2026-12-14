# ADR vy7t: MCU emulation for firmware without a PC build

**Status:** Accepted (customer 2026-12-14: Frage 2zx1 B: SmoothieV2 on Renode as a controller, issue #64, then a two-day RRF STM32H7 spike with go/no-go, issue #65; stock boards stay out). Extends [ADR aafb](aafb-reuse-real-firmware-tap-at-the-step-layer.md)
for Smoothieware and RepRapFirmware only; aafb's "QEMU dropped" note stands for every other firmware.

## Context

Smoothieware (v1: LPC1768/1769, mbed; V2: STM32H745, FreeRTOS) and RepRapFirmware (Duet: SAM4E, SAM4S, SAME70, SAME5x;
STM32 and LPC ports by TeamGloomy) have no PC build; aafb Spike 2 rated both "not feasible". On 2026-12-13 the customer
answered Frage phj5: a protocol emulator (its option A) is pointless, "then I can just check the G-code"; check whether
Renode or QEMU can run the real firmware images (its option C). Needed: boot, a G-code console (serial, USB-CDC or
network), the config file from an SD card image (Smoothie `config.ini`, RRF `config.g`), step/dir GPIO edges on a
deterministic virtual clock, and endstop/probe inputs we drive.

Spike of 2026-12-13 (Renode v1.17.1 portable, headless, no root; commands, scripts and checksums in
[renode-spike.md](../research/renode-spike.md)), checked by a second run; where the check refuted the spike, the checked
version is written here.

| Target | Result |
|---|---|
| SmoothieV2 v1.0.12 release `.bin` on `stm32h743.repl` (Cortex-M7 only) | **Steps.** Config read from a FAT32 SD image after adding IDMA to Renode's H7 SD controller (about 40 lines of C#, loaded at run time). Stock CNC config stops at `ERROR: TMC2590 send20bits failed` (on-board driver chips not modelled); with `alpha/beta/gamma.driver = external` it reaches `DEBUG: Command thread running`. `G91` and `G1 X0.5 Y0.25 F600` over USART2 both answer `ok`. A GPIO state-change hook logs exactly 400 X and 200 Y steps (800 steps/mm) with virtual-time stamps; two runs, four in total, byte-identical (sha256 `a427ae82...`). |
| Its step timing | **Wrong out of the box, cause found.** Renode's `STM32H7_RCC` model does not follow the firmware's PLL setup and feeds the timers 64 MHz (HSI default) instead of 200 MHz, so the step timer (firmware: 200 kHz) ticks at 64.6 kHz and the move is about 3.0x slow (X span 226.39 ms instead of about 76 ms). `timer3 Frequency 200000000; timer4 Frequency 200000000` after boot gives X span 72.44 ms, minimum X interval 133.7 us (expected about 135-140 us), pulse 1.35-1.375 us (firmware: 1 us), still 400/200 steps; one run, determinism not re-checked. |
| RRF STM32 port v3.6.4 `firmware_skr3_h743.bin` | **Runs, shows nothing.** Renode crashes in its ADC model (IndexOutOfRangeException); with the ADC replaced by plain memory 5 s without fault, but no UART output, the in-emulator USB host (`USB.USB_UART`) stalls in enumeration, the SD card is never read. No ELF is published, so no trace. |
| Duet 3 MB6HC, RRF 3.7.1 (SAME70) | **Blocked early.** CPU abort on the 9th MPU region; with 16 regions it spins on the unmodelled step timer counter `TC0:CV0`. Missing: PMC, PIOA-D, TC, XDMAC, AFEC, MATRIX, EFC, RSTC, HSMCI (SD), USB. |
| Smoothie v1 edge (LPC1769, own minimal platform file) | **Blocked early.** Touches system control and GPIO, then calls the NXP IAP boot ROM and runs into empty memory; no UART output. |

What Renode has (source of master `9635e00` / renode-infrastructure `0de9a4b`, 2026-12-11): STM32H7 with GPIO+EXTI,
timers with compare interrupts and PWM, USARTs, DesignWare USB OTG (device mode) plus an in-emulator CDC-ACM host,
SDMMC with an SD image, Ethernet, ADC, RCC. Nothing for LPC17xx, LPC43xx, SAM4E or SAME5x; SAM E70 has only USART,
Ethernet and TRNG; SAM4S has PIO and TC but no HSMCI, USB or PMC; no Atmel HSMCI or SAM USB device model at all.
Speed: 0.03x to 0.45x real time with `SetAdvanceImmediately`, dominated by host load (PC builds: FluidNC about 100x).
Endstop/probe inputs: Renode can set GPIO inputs; not tried.

## Options considered

- **A. Renode** (Antmicro, MIT). Runs the shipped image unmodified; GPIO hooks give a time-stamped tap; virtual time
  is deterministic. Works today for SmoothieV2 with two small fixes; every other target needs peripheral models.
- **B. QEMU.** Not run (no user-space build at hand). Upstream has no LPC17xx, STM32H7, SAME70 or SAME5x machine;
  its STM32 F-series boards have no GPIO and the L475 board has no timers (aafb). Lost: it would need whole new
  machines, where Renode already has the STM32H7 one.
- **C. Port a HAL to the PC.** Smoothie's `StepTicker`/`Pin` and RRF's CoreN2G write MCU registers directly (aafb
  Spike 2). Lost: a fork of the firmware we maintain, not the image as shipped; not estimated.
- **D. Not at all.** Smoothieware and RRF stay out. Lost for SmoothieV2, which already steps.

## Decision (Proposal)

A, per family:

- **Smoothieware: SmoothieV2 on Renode, one slice, 2-3 days** (spike: 2-4 days including the timer search, which the
  check solved). Clock fix in our platform file for every timer the
  firmware uses (step, unstep, fast tick, PWM, SysTick), a stub for the TMC2590 SPI drivers so the stock config runs,
  the tap as a Renode GPIO hook feeding the existing step-event adapter in `machsim-firmware-io`, a USART2 pty front
  end, endstop/probe inputs per ADR [f8dh](f8dh-switches-and-control-inputs-from-the-model.md), determinism checked on the corrected run. IDMA goes upstream to
  renode-infrastructure. Smoothie v1 (LPC1769) only if v1 boards matter: about 1.5-2 weeks of new models (clock/PLL,
  IAP ROM, GPIO, multi-match timers, SPI SD, USB stub).
- **RRF: a time-boxed spike first, 2 days, on the TeamGloomy STM32H7 port.** Self-built with an ELF, report or fix the
  ADC crash, find where it waits; go/no-go after. Full target if go: 4-8 days, unclear. Stock Duet (SAME70) means our
  own Renode models for PMC, PIO, TC, HSMCI, XDMAC, ADC and USB or UART: about 2-3 weeks; SAM4E and SAME5x have no
  platform at all (not estimated).

Estimates beyond the measured SmoothieV2 run are the spike's, not measured.

## Consequences

- Renode is pinned like the firmware (portable release in the gitignored `firmware/`, checksum in the build script) and
  runs as a separate process; the images run unmodified, so ADR ad4v's boundary holds. Our `.repl`/`.resc` files and
  runtime-loaded C# models are ours (Renode's models are MIT).
- Runs are slower than real time and host-dependent in speed, not in result; the step stream uses Renode's virtual
  time, so `machsim-core` is unchanged.
- Timing is close, not exact (pulse 1.35 us vs 1 us; the 133.7 us interval is not a multiple of the 5 us tick): the
  model's interrupt latency adds some hundred ns. Whether that depends on `PerformanceInMips` is untested.
- Determinism is shown only for identical command lines on one host and one Renode version.

**Frage 2zx1 (EMU):** Which slice comes next for Smoothieware and RRF?
A: SmoothieV2 on Renode as a target (2-3 days); RRF waits.
B: A, then a 2-day RRF STM32H7 spike with a go/no-go.
C: B plus stock boards (Smoothie v1 LPC1769 about 1.5-2 weeks, Duet SAME70 about 2-3 weeks of Renode models).
D: none; both stay out.
Recommendation B; default A.
