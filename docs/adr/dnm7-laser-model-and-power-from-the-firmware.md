# ADR dnm7: Laser model and power from the firmware

**Status:** Proposed (needs-customer for the material model, a simulation model: Frage zne9 in spec
[qrdr](../../specs/qrdr-laser-cutter-support/specification.md), default A. The power path extends the tap patch of ADR
[aafb](aafb-reuse-real-firmware-tap-at-the-step-layer.md) within Frage yw06 default A and closes its open problem 3.)

## Context

Issue #71 wants laser cutters: a flat machine with a laser head, grblHAL laser mode (`$32=1`, `M3`/`M4`, S as power), and a
sheet that the beam marks, engraves and cuts through by power and speed. Issue #56 points 4 and 5 want the same model for
Curvyo's laser power tests: watts per S value and the time at each, in the state dump of spec kthx. Two things must be decided:
how the real power gets from grblHAL into the event stream, and what the material keeps.

Facts, read and run on 2026-12-14 (grblHAL Simulator `63fd410`, core `ed377fe`, built in scratch, nothing committed):

- The tap writes `M <on> <ccw> <rpm>` from the driver's `spindleSetState`. The `rpm` there is clamped by the *active* spindle
  copy, whose range is set at boot only: the driver's call of `spindle_update_caps` is commented out (`src/driver.c:591`), so
  after `$30=24000` the clamp stays 1000 until a restart (`M3 S12000` gives `M 1 0 1000`; after a restart `12000`). `$32=1`
  is stale the same way. This is aafb open problem 3; `grbl.on_spindle_programmed` is not needed.
- In laser mode the parser forces power 0 outside `G1`/`G2`/`G3` (`gcode.c:4164`, `4232`). Inside motion every power change
  travels with the planner block and is applied per step segment: `get_pwm` when the segment is prepared, `update_pwm` from
  the stepper interrupt at the start of that segment (`stepper.c:1334-1338`, `574-575`). In `M4` the power is
  `S x current speed / programmed feed` per segment (`stepper.c:1326-1329`) and is switched off when the segment buffer
  runs empty (`stepper.c:583-585`, through `update_pwm`). `M4` itself reaches `spindleSetState` with rpm 0.
- The simulator's driver stubs both: `spindleGetPWM` returns 0 and `spindle_set_speed` is empty. So today a laser job's
  power is invisible: `G1 X1` at `S500` in `M3` gives no event at all, and an `M4` job none either.

## Options considered: power path

- **P-A. A core hook (`grbl.on_spindle_programmed`).** Gives the programmed S, not what the firmware applies: no `M4` speed
  scaling, no switch-off outside motion, no override, no clamp, and not timed with the steps. Lost.
- **P-B. Driver-only patch, the PWM path carries S** (built and run in scratch). `spindleGetPWM` returns S in thousandths
  (the simulator has no PWM timer, so its "PWM value" can be S itself); `spindle_set_speed`, called by the stepper interrupt
  at the start of the segment the value belongs to, writes a new event `<tick> Q <S> <duty> <period>`; `<duty>`/`<period>` are
  what a 1 MHz PWM timer would get from `$33` to `$36` (`spindle_pwm.compute_value`). `spindle_update_caps` is enabled, so
  `$30`, `$31` and `$32` take effect without a restart. Both `M` lines print the value with three decimals. About 15 changed
  lines in `src/driver.c`, no change in the grbl core. Measured: `M3 S12000` after `$30=24000` in the same process gives
  `M 1 0 12000.000`; `$32=1` without restart, `G1 X1` at `S500` gives `Q 500.000 100 200` before its first step.
- **P-C. Register `update_rpm` instead of `get_pwm`/`update_pwm`** (the core's other path, which passes the float S
  directly). Lost: the `M4` switch-off at an empty segment buffer calls `update_pwm` unconditionally (`stepper.c:585`), so the
  driver must provide it anyway, and `$33`-`$36` would have no effect.
- **P-D. Compute the power ourselves from the G-code and the `M` events.** Re-implements laser mode (ADR aafb option A).
  Lost.
- **P-E. Carry only the real PWM duty.** Quantised (200 counts at `$33=5000`, 0.5 percent steps), shaped by `$34`-`$36`, and
  S is what Curvyo's power tests key on. Lost; the duty rides along in `Q` for a test that wants it.

## Options considered: material model

- **M-A. A 2D dose map per cell** (recommended). Each cell of the sheet holds the energy per area it received (J/mm²,
  "fluence"); energy is power times time, spread over the beam's footprint. Per material: a mark threshold, a full-dark
  dose, an ablation threshold with depth per dose, and the kerf (beam width) as one constant. Depth = (dose - ablation) x
  depth per dose; cut through when the depth reaches the sheet's thickness. Shows what matters on a laser: raster
  darkness, overlapping passes adding up, `M3` over-burning at corners and line ends where the head slows, the number of
  passes a cut needs, a frame at low power leaving no mark. Costs: a new pure type beside the heightmap and its own stream
  message; the numbers per material are simplifications (below).
- **M-B. A vector trail only** (lit segments coloured by power). Cheapest, but nothing adds up: overlapping passes, speed,
  dwell and `M3` against `M4` look the same, and "is the part cut out" cannot be answered. Lost.
- **M-C. The heightmap of m585 with a beam-shaped "tool".** `Stock::remove` lowers a cell to the tool surface regardless of
  speed and power, so a slow and a fast pass would cut alike; making depth depend on energy needs the dose anyway, and a
  mark without removal (anodised aluminium, light engraving) has no height to show. Lost.

## Decision (Proposal)

**P-B and M-A.**

Power events: `M <on> <ccw> <S>` sets the output state and the power; `Q <S> <duty> <period>` changes the power only. The
power in effect is the S of the latest of the two; the beam is on when the last `M` says on and that S is above 0. `<S>` is
the effective value: after the override, clamped to `$31..$30`, in `M4` already scaled by speed. The parser reads up to
three decimals into an integer count of thousandths (no float in the event model); integer-only files of every controller
parse as before. Rebasing moves `Q` like `M` and `C`. When `update_pwm` receives `spindle->pwm_off_value`, the patch writes
S 0. The patch asserts at compile time that `uint_fast16_t` holds at least 32 bits (S 24 000 is 24 000 000 thousandths; it
is 64 bits on the x86_64 host).

Time that counts (power meter and dose): only the time between two consecutive steps of one busy stretch (no `I` marker
between them), split at `Q` events, at the power in effect at its start. `Q` is written by the stepper interrupt on the step
clock, so this time is deterministic; `M` events and idle gaps are stamped by the host's thread (spec kthx note on
criterion 9) and never add time. A beam that is on while nothing moves is a warning, not dose (spec qrdr part D).

Dose map (`machsim_core`, pure): a grid over the sheet with the material's `cell`, one `u32` per cell in µJ/mm²
(saturating), at most 16 000 000 cells (a texture, not a mesh; the 4 000 000 limit of the heightmap stays for mills),
coarsened as the job rule of spec hzak does. Deposition: the step positions are thinned to vertices at most `cell / 2`
apart, with a vertex at every power change; between two vertices the beam is a top-hat strip of width `kerf` along the
segment (no round caps), or a disc of diameter `kerf` for a segment of length 0; the energy P x Δt goes to the cells in
proportion to their area inside the strip, so the sum of dose x cell area equals the sum of P x Δt (within rounding).
Watts come from S by the machine's power curve: linear from 0 to `power_w` at `s_max`, or a table of (S, W) points,
piecewise linear. The dose after time t is a function of the events up to t, so playing and seeking agree.

Physical simplification, stated in the spec: no Gaussian profile, no focus or Z dependence, no wavelength or material
transparency, no heat spreading, charring growth, flame, smoke or air-assist effect on the result, kerf as one constant per
material, cell-averaged dose (a beam narrower than a cell is averaged over the cell).

## Consequences

- The tap patch `firmware-patches/grblhal-sim-event-tap.patch` grows by the `Q` event and the driver changes; the event
  parser learns `Q` and decimal S; the mill readout shows the rpm the firmware applies (`$30` honoured without restart).
  Recorded fixtures keep their `M ... 1000` lines and still parse.
- LinuxCNC: `spindle.0.speed-out` is already sampled each 25 µs period; a converter can write `Q` on a change with no patch.
  LinuxCNC has no `M4` dynamic power; a laser there scales power by velocity in HAL (a later issue). FluidNC: its tap
  already writes the PWM duty; `Q` is S = duty / period x its `Laser` spindle's speed map (a later issue). g2core: not
  planned.
- `machsim-core` gains the dose map, the power curve, the laser keys of machine and material files, the power meter and its
  dump key; the stream gains a format version (the next free number) with the machine kind, the laser keys, `Power` and a
  dose delta message. No new crate, no new dependency.
- If the customer picks M-B or M-C (Frage zne9), only part C of spec qrdr changes; parts A, B and D stand.
