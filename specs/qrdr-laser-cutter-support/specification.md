# Laser cutter support: real power from the firmware, a laser machine, a dose map, framing and hints

Status: Done (parts A and B: PR #82; parts C and D: PR #86; the CPU bound of criterion 6 is issue #81); Frage zne9 built with default A
Priority: Must
Origin: Customer (issue #71, 2026-12-15; issue #56 points 4 and 5, filed by the Curvyo lead session); the file keys, the
material numbers, the dump key, the warnings and the drawing are Proposals

Issue: https://github.com/curvyo/machine-simulations/issues/71. Covers the laser part of #56 (points 4 and 5; its points 1 to 3
stay there) and closes ADR aafb open problem 3. Decisions: [adrs.md](adrs.md), ADR
[dnm7](../../docs/adr/dnm7-laser-model-and-power-from-the-firmware.md).
Depends on: [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (files, Done),
[hzak](../hzak-job-setup-in-the-app/specification.md) (jobs, live Start; part D's theme when built),
[kthx](../kthx-test-harness-scenario-dump-faults/specification.md) part A (scenario, dump, Done),
[m585](../m585-stock-removal-3axis/specification.md) (vertex thinning, stream stock messages). Criterion 17 needs spec
[95sn](../95sn-machine-catalog-from-the-open-database/specification.md) (issue #70, the machine database); everything else
does not. Spec [s9ke](../s9ke-one-start-and-machine-picker/specification.md) (issue #69) enables laser rows in its picker once
part B is merged: its picker reads the `Catalog` entry's `runnable`, which part B sets, so s9ke needs no change then.
Cross-spec note (architect, 2026-12-14): the shared build order, stream numbers, key owners, catalog API and the laser flow are
in [95sn's adrs.md](../95sn-machine-catalog-from-the-open-database/adrs.md) ("Cross-spec note"). Changed here: stream format 11
(2026-12-16: planned as 9; 95sn took 7, 2vw2 8 and 10, s9ke 9; the next free number at merge); catalog `kind = "cnc"` is the machine kind `mill`; the laser rows also go into
`Catalog` `facts`; `Hello` names each machine file's `kind` for s9ke's Kind filter; the setup lines go to grblHAL only; the
Laser section's tag is `assumed`.

## Goal

A maker loads a diode or CO2 laser (from a machine file or the machine database), a sheet of plywood, acrylic, cardboard or
anodised aluminium, and runs a LightBurn- or Curvyo-made job on the real grblHAL in laser mode. The view shows a laser head, the
beam when it fires, the sheet darkening where it was engraved and holes where it was cut through, as the firmware's real power
and speed make them. A Curvyo test reads, from the state dump, which S values were fired, how many watts each means and for how
long, and whether the frame enclosed the job. A mill's spindle shows the rpm the firmware applies.

## Users

- A maker checking a laser job before the material is on the bed: are the passes enough to cut through, does `M3` over-burn
  the corners, did the frame cover the work.
- A Curvyo developer whose laser power tests (Curvyo SIM-C2, issue #56 point 4) run in CI without a laser.

## Parts (each is a demo; build in this order)

- **Part A: the real S in the stream.** Tap patch (ADR dnm7 P-B), `Q` event, decimal S, `$30`/`$32` without restart, the
  readout. Demo: live grblHAL with `--setup '$30=24000'`, `M3 S12000` shows "12000 rpm cw"; the laser program of the ADR
  gives `Q` lines in the event file.
- **Part B: the laser machine.** `kind = "laser"` and `[laser]` in the machine file, the catalog mapping, the setup lines
  (`$32=1`, `$30`, `$31`), the laser head, the beam on/off, air assist, the readout. Demo: `diode-laser-10w` live, a square
  at `M4 S500`: the head moves, the beam shows only on the `G1` sides, M8 lights the air ring.
- **Part C: the dose map.** Material `[laser]` keys and four presets, deposition, darkening, cut-through, the stream message,
  the power meter in the dump. Demo: the plywood demo job engraves a raster and cuts a circle in two passes; the second pass
  opens the hole; the end dump lists S, watts and time.
- **Part D: framing and safety hints.** Beam-off travel drawn and boxed, the `travel` and `marked` boxes, three warnings.
  Demo: a frame with `G0` and one at `M4 S10`, then the job: no mark from either frame, the frame box encloses the marked box;
  `S300` on a line of its own gives the `beam_on_still` warning.

## Scope

In:
- **Tap and events** (ADR dnm7): `<tick> Q <S> <duty> <period>`; `M` and `Q` S with up to three decimals, held as an integer
  count of thousandths; the power in effect is the S of the latest `M` or `Q`; the beam is on when the last `M` says on and
  that S is above 0. Rebasing moves `Q` like `M` (2026-12-16, as built: a `Q` in an idle group goes to the rebased tick of the first step after it, as `L` does, because the `M` line before it carries the host's latency and criterion 3 needs equal ticks; see plan.md).
- **Counted time** (ADR dnm7): power-meter time and dose come only from the time between two consecutive steps of one busy
  stretch, split at `Q` events, at the power in effect at its start. Idle gaps and the time after an `M` event before the
  next step never count.
- **Machine file** (Proposal; `format_version` stays 1, every old file loads with the same meaning):
  - `kind`: `"mill"` (default) or `"laser"`.
  - `[laser]` (laser only, required there): `power_w` (optical watts at `s_max`, above 0, at most 500), `s_max` (1 to
    100 000, default 1000), `curve` (optional: 2 to 64 pairs `[S, W]`, S strictly ascending from 0 to `s_max`, W from 0 to
    `power_w` and not decreasing; without it W = `power_w` x S / `s_max`), `air_assist` (boolean, default false: M8 (flood)
    is air assist).
  - A laser may omit `[axis.z]` (no Z: Z steps are not drawn and give one `z_without_axis` warning per run) or have it (a
    focus axis: the head moves, the dose does not depend on Z). A laser with `[changer]`, `[tool_setter]`, `[touch_plate]`
    or `[laser]` on a mill is an error naming the key.
- **Setup lines** for a laser on grblHAL (2026-12-14: other controllers get no `$` lines, as in 95sn and s9ke Frage z7h6):
  `$32=1`, `$30=<s_max>`, `$31=0`, after the catalog's lines of spec 95sn (if any) and
  before the scenario's settings, the job's lines and `--setup`, so those can override them. On `machsim-ctl run` and on
  every live Start of `machsim-server`.
- **Catalog mapping** (spec 95sn builds the catalog and its mapping table; this spec adds the laser rows, Proposal; the
  catalog's `kind = "cnc"` is the machine kind `mill`, `laser` is `laser`; the rows appear in `Hello.machine_facts` and in the
  entry's `Catalog` `facts`, 2026-12-14):
  `optical_power_w` to `power_w`, `s_max`, `air_assist` from the entry (`vendor`); otherwise the assumed constants
  `LASER_POWER_W` 10, `LASER_S_MAX` 1000, `LASER_AIR_ASSIST` false, marked `assumed` as every assumed value of 95sn. Travel,
  the Z of 95sn's `LASER_Z_TRAVEL` (a focus axis) and steps per mm stay as 95sn maps them. With part B a laser entry is
  `runnable` (true, `why_not` null), and the "needs issue #71" texts of 95sn go.
- **Material file** `[laser]` (Proposal; laser runs only, ignored by mills): `kerf` (mm, 0.01 to 2), `mark` (J/mm², at or
  above 0: below it nothing shows), `dark` (J/mm², above `mark`: full `mark_color` from here), `mark_color` (`#rrggbb`),
  `ablate` (J/mm², optional, at or above `mark`: removal starts; absent: the material is only marked, never removed),
  `depth_per_dose` (mm per J/mm², above 0, at most 10, required with `ablate`). Depth = (dose - `ablate`) x
  `depth_per_dose`; a cell is cut through when its depth reaches the sheet's thickness. A laser run with a material without
  `[laser]` is an error naming the material. The sheet is the job's or material's `[stock]` (only its X, Y and thickness
  count).
- **Presets** (Proposal; numbers calibrated to "a 10 W diode cuts 3 mm plywood at 300 mm/min in two passes", not measured):

  | File | Sheet | `kerf` | `mark` | `dark` | `ablate` | `depth_per_dose` | Colour, mark colour |
  |---|---|---|---|---|---|---|---|
  | `plywood-3mm` | 300 x 200 x 3 | 0.15 | 0.1 | 1.0 | 1.0 | 0.15 | `#d9b98c`, `#3b2a1a` |
  | `acrylic-3mm` (cast, opaque) | 300 x 200 x 3 | 0.2 | 0.5 | 2.0 | 0.8 | 0.16 | `#202020`, `#e8e8e8` |
  | `cardboard-2mm` | 300 x 200 x 2 | 0.2 | 0.05 | 0.5 | 0.3 | 0.5 | `#b08a5a`, `#2a1d10` |
  | `anodised-aluminium` (marking) | 150 x 100 x 1 | 0.08 | 0.5 | 2.0 | none | none | `#1d1d1f`, `#f2f2f2` |

  All with `cell = 0.1`. Machines: `diode-laser-10w` (X 0..400, Y 0..400, no Z, 250 steps/mm as the simulator's default
  `$100`/`$101`, 10 W, `s_max` 1000, linear, air assist) and `diode-laser-curve` (the same with `curve = [[0, 0], [100, 0.5], [500, 6], [1000, 10]]`); jobs
  `laser-demo` (diode-laser-10w, plywood-3mm, sheet at X 0..300, Y 0..200, anchor `machine`) and `laser-curve`
  (diode-laser-curve, the same sheet). Not `laser` as a machine name: `machsim-server/tests/all/config_ed3f.rs` uses it as
  the name that does not exist.
- **Dose map** (ADR dnm7 M-A): a grid over the sheet, one value per cell in µJ/mm², at most 16 000 000 cells, the cell
  coarsened as hzak does; the warning `cell_coarser_than_kerf` when the cell in use is above the material's `kerf`.
  Deposition as in the ADR (top-hat strip of width `kerf`, area-proportional, vertices at most `cell / 2` apart and at every
  power change).
- **Power meter** (#56 point 4, Proposal): a new key `laser` in the kthx dump (`format_version` stays 1, new keys keep it),
  `null` for a mill: `power_w`, `s_max`, `curve` (the pairs or `null`), `beam_ns` (counted time with the beam on), `energy_j`
  (sum of W x time, 0.001), `by_s` (one entry per S above 0 that counted time, ascending: `s` (0.001), `watts` (0.001),
  `time_ns`, `energy_j`), `travel` (the box `{ x0, y0, x1, y1 }` of all positions reached with the beam off, or null),
  `marked` (the box of cells at or above `mark`, or null), `cut_area_mm2` (cut-through cells x cell area, 0.001). The
  dump's `spindle.rpm` is the S in effect (0.001).
- **Stream** (`format_version` 11 for parts A and B (2026-12-16; planned as 9, after 95sn's 7 and s9ke's 8) and 12 for parts C
  and D (2026-12-17, the next free number; `Hello.sheet`, `DoseDelta`, `Meter` and the four warning kinds), the next free number at
  merge, [specs/README.md](../README.md); part A takes 11, since the `Spindle` value becomes thousandths): the machine's `kind` and
  `[laser]` and the material's `[laser]` in `Hello`, each machine file's `kind` in `Hello.available` (so s9ke's Kind filter
  sorts files; until then a file counts as CNC), the
  `Power` message (time, S, watts) at every power change, a dose delta message (a cell rectangle and its values) like
  `StockDelta`, the new warning kinds. No heightmap is sent for a laser run.
- **Warnings** (part D; in the stream, the app's warning list and the dump's `warnings`, each with `time_ns` of the last step
  before it and the position): `beam_on_still` (an `M` event sets S above 0 with the beam on, which is power while nothing
  moves, or the beam is still on when the first `M` event after a step arrives, which is motion that ended with the
  beam lit; an `I` event ends the counted stretch and raises nothing (2026-12-17, see adrs.md); once per busy stretch, with S),
  `beam_outside_sheet` (counted beam time at a position outside the sheet; once per busy stretch), `cut_without_air` (a
  cell is cut through while M8 is off on a machine with `air_assist = true`; once per busy stretch),
  `tool_change_on_laser` (a `T` event on a laser; once per run), plus `z_without_axis` (part B) and
  `cell_coarser_than_kerf` (part C).
- **App** (UX notes below): laser head instead of the cutter, beam, air ring, readout, sheet texture with holes, the power
  table, travel drawing and the two boxes.
- Docs: "Laser" sections in `docs/config-formats.md` (machine and material keys, presets, the dump key, the simplifications
  below); the `Q` event in the tap's event-format description; a dated note closing aafb open problem 3.

Out:
- Fire, flame, smoke, fumes, the enclosure and its interlock, optics (lens, focus, beam divergence, wavelength, mirrors), a
  material's transparency to a wavelength (a blue diode does not cut clear acrylic; the `acrylic-3mm` preset is opaque),
  heat spreading and charring growth, kerf that varies with power or speed (one constant per material), a part falling out
  or moving after it is cut free, rotary attachments (#12), camera alignment.
- A Frame button or any G-code sent by the app: framing is what the sender does (`G0` or `$J=` jogs, with or without low
  power); the simulator shows and measures it.
- Laser support for FluidNC, LinuxCNC and g2core (ADR dnm7 Consequences; FluidNC and LinuxCNC as later issues), Ruida and
  other closed controllers (`docs/research/controller-coverage.md`).
- `M7` as air assist; air assist changing the result; the dose map for a mill; engraving depth drawn as geometry (it is
  shown as shading and given as numbers).

## Physical simplifications (stated in `docs/config-formats.md`)

The beam is a top-hat of width `kerf` with no Gaussian profile; dose is energy per area, averaged over a cell, and does not
depend on focus, Z, wavelength, ambient temperature, air assist or the order of passes; depth grows linearly with dose above
one threshold; a cell is cut through when that depth reaches the sheet's thickness; a beam lit while nothing moves warns
but adds no dose (its duration is host time); the material numbers are plausible orders of magnitude, not measurements.

## Acceptance criteria

Tests that need the real simulator are `#[ignore]` (nightly) and name the criterion; the rest use recorded event files.
Timing claims measure CPU time. Tolerances are stated per criterion.

Part A: the real S in the stream
1. Given the patched, built grblHAL with a fresh run directory and `--setup '$30=24000'`, when `M3 S12000` is sent in the
   same process, then the event file has `M 1 0 12000.000`; without the setup it has `M 1 0 1000.000` (the default `$30`).
2. Given `$32=1` sent in the same process (no restart) and `tests/fixtures/laser-mode.nc` (`G21 G90 F600`, `M3 S500`,
   `G1 X1`, `S250`, `G1 X2`, `G0 X3`, `M4 S800`, `G1 X4`, `G1 X5 S400`, `M5`), then: `Q 500.000 100 200` comes before the first
   step of `G1 X1` (`$33=5000`, so 50 percent of 200); `M 1 0 250.000` follows the last step of `G1 X1`; a `Q 0.000` comes
   before the first step of `G0 X3`; `M4 S800` gives `M 1 1 0.000`; during `G1 X4` the `Q` values rise and stay above 0
   and below `800.000` (at the default `$120=10` the head does not reach F600 within 2 mm), during `G1 X5` below
   `400.000`; a `Q 0.000` follows the last step of `G1 X5`; `M5` gives `M 0 0 0.000`.
3. Given two runs of criterion 2, then the rebased event files have the same `S` and `Q` lines, ticks included (the `M`
   lines' ticks may differ, kthx note on criterion 9).
4. Given event files with `Q` lines and with decimal S in `M`, then `machsim-core` parses them to thousandths
   (`M 1 0 12000.000` and `M 1 0 12000` give the same value); `Q 1.5 1 2` (one decimal) parses; `Q 1.0001 1 2`, a missing
   field and a negative S are errors naming the line; every existing fixture of every controller parses to the same events
   as before; rebasing moves `Q` like `M`.
5. Given a mill run of `tests/fixtures/grblhal-3axis.nc` with `--setup '$30=24000'` (live, the app connected), then the
   readout shows "12000 rpm cw" while `M3 S12000` is in effect and "8000 rpm cw" after `S8000`; the dump's `spindle.rpm`
   at the end equals the S of the last `M` or `Q` event.
6. Given the 3-axis program on the patched and the unpatched simulator, then the simulator's CPU time differs by at most 5
   percent, and the steps per axis, their directions and the final position are the same (the patch changes no motion).
   (2026-12-17, lead: the motion half holds and is tested, the planner blocks are byte-identical. The CPU half is not
   met and not asserted: the event tap that `main` already had costs 0.36 s against 0.23 s unpatched, the laser patch
   adds nothing measurable on top. The bound moves to issue #81.)
   (2026-12-24, lead-proposal, issue #81: the tap was not the main cost. A last program line without its newline held the
   stepper for the 200 ms of real time of the held-line rule with both threads spinning, and a flood of lines on stdin that
   filled the receive buffer did so once per wait; both end the hold now, and the held ticks are jumped over instead of
   ticked. Measured with CPU time, median of 9, on the 3-axis program: unpatched 0.225 s, patched without events 0.224 s,
   with `-E` 0.236 s; on a program ten times as long 1.12 s, 1.15 s and 1.22 s. Event lines other than steps are still flushed
   one by one; steps are written without `printf` into a 64 KB buffer that is flushed every 20 ms of machine time (by a
   step or a SysTick) when the run has a pace (`-t` not 0), so a viewer sees a slow move within 20 ms. The 5 percent bound holds without events and
   is 5 to 8 percent with them: the rest is the price of writing every step, and the clock ticks of 10 ms and a loaded host
   move one run by more than that. `c06` asserts the least of five runs: with events at most 1.25 times the patched
   simulator without them plus 0.02 s, and each of the two at most 1.25 times the unpatched build plus 0.02 s.)

Part B: the laser machine
7. Given `config/machines/diode-laser-10w.toml`, then it loads as a laser with travel X 0..400, Y 0..400, no Z, 10 W,
   `s_max` 1000, linear, air assist; `Hello` carries `kind` `"laser"` and those values.
8. Given machine files with `kind = "laser"` and no `[laser]`, `[laser]` on a mill, `power_w = 0`, `s_max = 0`, a `curve`
   whose S does not start at 0 or end at `s_max`, a falling W, one point, 65 points, and a laser with `[changer]`, then each
   fails with one line `<file>:<line>:<column>: <message>` naming the key; one fixture per case.
9. Given `machsim-ctl run --scenario tests/fixtures/scenarios/laser.toml` (job `laser-demo`) and `--setup '$32=0'`, then
   the firmware received `$32=1`, `$30=1000`, `$31=0` before the scenario's settings and `--setup` lines, each answered `ok`,
   and `$$` lists `$32=0` (the later line wins); without `--setup` it lists `$32=1`, `$30=1000.000`, `$31=0.000` (verify the
   decimals). The same three lines are sent at a live Start of `machsim-server --job laser-demo`.
10. Given a laser run with a `G0 Z5` in the program on `diode-laser-10w`, then there is exactly one `z_without_axis` warning
    and the positions of X and Y are as without the Z move; given a laser machine with `[axis.z]`, no such warning.
11. Given a laser run with `T2 M6`, then one `tool_change_on_laser` warning and no tool is drawn; the Job tab shows no tool,
    probe or tool-change section.
12. Given the app on a laser run, then the head (a box with a nozzle, no tool, collet or spindle) is drawn at the tapped X,
    Y (and Z if the machine has one); headless, the scene's shape data has the head's solids and none of the cutter's
    (tool, collet, collet nut, spindle nose).
13. Given the recorded run of criterion 2's program on a laser machine, then the beam is drawn exactly while the beam is on
    (the last `M` on and S above 0): during `G1 X1` and `G1 X2`, not during `G0 X3`, and after `M4` only while `G1 X4` and
    `G1 X5` step; its strength is S / `s_max` (headless: the scene's beam value at chosen times equals S / `s_max` to
    0.001).
14. Given M8 on a machine with `air_assist = true`, then the air ring is drawn and the readout says "Air assist on"; M9
    removes both; on a machine without air assist M8 shows as "Flood (no air assist)".
15. Given a laser run, then the readout shows "Laser off", or "Laser M3" / "Laser M4" with S (to 0.001, trailing zeros
    dropped), the percent of `s_max` and the watts of the curve (0.1 W), e.g. "Laser M4 · S500 · 50 % · 5.0 W".
16. Given a laser machine, then nothing of the changer, setter, plate or tool table is drawn, and no rule file lines for
    probes are written (inputs file of kthx without probe lines).
17. Given `--machine db:creality-falcon2-40w` (spec 95sn), then it runs as a laser: X 0..400, Y 0..415 and Z as 95sn maps
    it, 40 W and air assist `vendor`, `s_max` 1000 `assumed` (`LASER_S_MAX`); the firmware gets 95sn's lines, then `$32=1`,
    `$30=1000`, `$31=0`; its `Catalog` entry has `runnable` true. `db:xtool-d1-pro` gives 10 W `assumed` (`LASER_POWER_W`)
    and `s_max` 1000 `vendor`.

Part C: the dose map
18. Given material files with `[laser]` missing a key, `dark` at or below `mark`, `ablate` without `depth_per_dose`, a
    `kerf` of 0 or 3, and a laser run with a material that has no `[laser]`, then each fails as in criterion 8.
19. Given `laser-demo` and a program that runs `M3 S1000`, `G0 X5 Y10.05`, `G1 X55 F300` once, then the cells with
    centres X 10..50 on the row Y 10.0..10.1 have a dose of 13.33 J/mm² (10 W / (5 mm/s x 0.15 mm)) within 1 percent, the
    rows Y 9.9..10.0 and 10.1..10.2 together half of it within 2 percent (Y 10.05 is 2512.5 steps, so the line lies 0.002 mm
    off the row's centre), the centre row's depth is 1.85 mm within 0.01 and nothing is cut
    through; after a second identical pass the centre row is cut through and the neighbours are not.
20. Given the run of criterion 19, then the sum over all cells of dose x cell area equals the sum of W x counted time
    within 0.5 percent, and equals the dump's `energy_j`.
21. Given the line of criterion 19 at the default acceleration (`$120=10`), then with `M3` the dose of the centre-row cell
    0.5 mm after the line's start is at least 20 percent above the middle's, and with `M4` it is within 10 percent of it (the
    firmware scales power with speed).
22. Given `tests/fixtures/laser-raster.nc` (`M4 S1000 F6000`, lines X 20..40 at Y 20.05 to 30.05 every 0.1 mm, `G0` between)
    with `tests/fixtures/scenarios/laser-fast.toml` (`$110=$111=12000`, `$120=$121=2000`), then every cell with its centre
    in X 25..35, Y 22..28 has a dose of 1.0 J/mm² within 5 percent and is drawn at least 90 percent of the way to
    `mark_color`.
23. Given dose values below `mark`, between `mark` and `dark`, at and above `dark`, then the drawn colour is the material's
    colour, the linear blend towards `mark_color` by (dose - `mark`) / (`dark` - `mark`), and `mark_color` (pure colour
    function, tested headless); a cut-through cell is drawn as a hole, the bed under it visible, with a 1-pixel outline on
    the edge between cut and uncut cells.
24. Given `anodised-aluminium` and any dose, then no cell has a depth and none is cut through.
25. Given a recorded laser run seeked to t, then the dose map equals the one of playing from 0 to t, byte for byte, at three
    values of t; two replays of the same event file give byte-identical dose maps, and the dumps computed from them are equal.
26. Given `tests/fixtures/laser-power-grid.nc` (five 10 mm lines at `M3` F600, S100, S250, S500, S750, S1000, `G0` between)
    with job `laser-curve`, then the end dump's `laser.by_s` has exactly these five S values, `watts` 0.5, 2.5625 (written
    rounded to 0.001), 6, 8, 10, each `time_ns` equals the time from the `Q` that starts its line to the `Q 0.000` that ends
    it in the rebased event file (about 2.0 s each), and `energy_j` is the sum of W x time; on a mill the key is `null`.
27. Given the app on a laser run, then the Power section (under the warnings; 2026-12-17, see adrs.md) lists the same table as `by_s` (S, W, time in s to 0.01) and
    updates while the run plays.
28. Given a 400 x 400 mm sheet with `cell = 0.1`, then the cell in use is 0.1 mm (16 000 000 cells); a 450 x 400 mm sheet
    gets 0.15 mm, with the warning `cell_coarser_than_kerf` for `anodised-aluminium` (kerf 0.08) and without it for
    `plywood-3mm` (kerf 0.15, not above); the dose processing of criterion 22's run takes at most 2 s of CPU time.

Part D: framing and safety hints
29. Given `tests/fixtures/laser-frame.nc` from the machine origin (a `G0` rectangle X 0..260, Y 0..180; the same rectangle
    with `M4 S10 G1 F3000`; then the raster of criterion 22, then `G0 X0 Y0`), then no cell outside the raster reaches
    `mark` (the `S10` frame gives 0.013 J/mm²; `M4` keeps the corners at that), the dump's `travel` is X 0..260, Y 0..180
    (0.001 mm), `marked` is the raster's box within one cell, and `travel` encloses `marked`.
30. Given the app on that run, then beam-off motion is drawn as a thin dashed line in the travel colour and beam-on motion
    is not drawn as a line (the dose shows it); the "Frame" toggle in the Laser section draws the `travel` and `marked` boxes.
31. Given `S300` on a line of its own while `G1` is modal in laser mode (the case of criterion 2's `S250`), then one
    `beam_on_still` warning with S 300 and the position; a program whose last `G1` runs in `M3` and is followed by `G4 P1`
    and `M5` gives one as well; the programs of criteria 19, 22 and 26 give none.
32. Given a lit `G1` line at Y 205 (the sheet ends at Y 200), then one `beam_outside_sheet` warning with the first position;
    given criterion 19's two passes without M8 on `diode-laser-10w`, one `cut_without_air` warning; with `M8` first, none.
33. Given two replays of each recorded run of this part, then the warnings (kind, position, `time_ns`, S) are identical.

## UX notes **(Proposal; checked against hzak's ux-notes and the theme of hzak part D when that exists)**

- Laser head: a dark box 40 x 40 x 60 mm with a cone nozzle; its tip 5 mm above the sheet's top (no Z) or at the tapped Z.
  Beam: a vertical line from the nozzle tip to the sheet in the `beam` token colour, opacity and width growing with
  S / `s_max` (at 0 hidden), with a small glow disc at the sheet. Air ring: a thin cyan ring around the nozzle tip.
- Sheet: a flat plate with the dose texture on its top (one texel per cell), sides in the material colour, holes where cut
  through (the bed's honeycomb grey shows), the outline of cut edges in the `cut` token colour.
- Readout: the spindle line becomes the laser line of criterion 15; "Air assist on" below it.
- Job tab for a laser: Files, Sheet (the Stock section renamed, same fields), Work zero, Laser (the Frame
  toggle, the machine's `power_w`, `s_max` and curve; 2026-12-14: a value the machine file or the catalog entry does not
  state is tagged `assumed`, the word of 95sn and s9ke, not "default"); no Tool or Probes sections. The power table is its own Power section under the warnings (2026-12-17).
- Warnings: the existing warning list; `beam_on_still` reads "Beam on while not moving at X.. Y..: burns a spot. In laser
  mode set the power on the G1 line."

## Fragen

**Frage zne9 (LASERMODEL)**: How the simulated sheet reacts to the beam (ADR dnm7). A: a dose map: every cell adds up energy
per area; thresholds per material decide mark, engrave depth and cut-through, so speed, power, passes and `M3`/`M4` matter as
on the machine (recommended). B: a trail of lit lines coloured by power only (cheap; nothing adds up, "is it cut through"
cannot be answered). C: the mill's heightmap with a beam-shaped tool (depth ignores speed and power, no marks without
removal). Default: A. With B or C only part C changes.

Decided as **(Proposal)**, vetoable at the demo: the machine and material keys and the presets' numbers; the catalog
defaults; `$32`, `$30`, `$31` sent first; air assist on M8; the dump key `laser`; the warning kinds and their rules; the
drawing above.

## Links

Issues #71, #56, #70; ADRs [dnm7](../../docs/adr/dnm7-laser-model-and-power-from-the-firmware.md),
[aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md), [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md),
[kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md), [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md);
[controller coverage](../../docs/research/controller-coverage.md).
