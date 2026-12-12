# Tool length sensor: tool setter and touch plate

Status: Done (PR #43)
Priority: Should
Origin: Customer (issue #34, 2026-12-12)

Issue: https://github.com/curvyo/machine-simulations/issues/34. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on: [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (Done: config files, tool table, changer, stream 3),
[m585](../m585-stock-removal-3axis/specification.md) (Done: stock, cutting), [yq50](../yq50-front-ends-run-alone/specification.md)
(Done: tap patch, `machsim-ctl run`, idle rebasing), [b9zd](../b9zd-server-and-3d-view/specification.md) (Done: server, view).
Decision record: [ADR neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md) (option B: precomputed contact rules).

## Goal

The customer plays a whole job through as on the machine: change the tool (`M6`), measure it on a fixed
tool setter or set the work zero with a touch plate on the stock (`G38.2` against them, with the real
grblHAL), set the tool length offset (`G43.1`), cut. The simulation switches the firmware's probe input
when the simulated tool tip touches the setter or the plate; the tip comes from the tapped steps minus
the tool's gauge length from the tool table. So a measured offset is right for the simulated tool, and an
offset that does not match the tool (a wrong length in the controller's table, a skipped measurement)
cuts at the wrong depth, visible in the stock.

## Users

- A maker with a tool setter or a touch plate who wants to try a tool-change program (or a sender's
  probing macro) before it runs on the machine.
- A Curvyo developer who checks in CI that a program with several tools cuts every depth right.

## Parts (build A first)

- **Part A** (core and firmware feedback, headless): config keys, gauge length in cutting, the contact
  model `machsim_core::probe`, the rule file, the `-P` patch and `P` event (ADR neer), stream format 4,
  server and `machsim-ctl` flags, example config and programs. Tested with the stand-in and recorded
  fixtures in the gate, with the real simulator `#[ignore]` (nightly).
- **Part B** (view): setter and plate drawn, the tool drawn at its gauge length, probe state shown.

## Scope

In:
- **Machine file** (`machines/*.toml`, `format_version` stays 1, new optional tables; ed3f validation
  rules apply, file:line:column errors):
  - `[tool_setter]`: `x`, `y` (centre of the pad, machine mm), `diameter` (pad, above 0 to 100 mm), `top_z`
    (machine Z of the pad's top, mm). Fixed on the table.
  - `[touch_plate]`: `x`, `y` (centre, machine mm), `width`, `depth` (above 0 to 500 mm), `thickness`
    (above 0 to 100 mm). It lies flat on the stock: its top is the stock's `top_z` plus `thickness`.
- **Tool library**: optional `gauge_length` per tool (mm, 0 to 500, default 0): from the spindle's gauge
  line to the tip. The existing `length` key keeps its meaning (cutting length, shown only).
- **Material**: optional `[stock] top_z` (mm, default 0; the blank spans `top_z - thickness .. top_z`).
- **Meaning of machine Z** (Proposal): the machine position is the spindle's gauge line; the tool tip is
  at machine Z minus the current tool's `gauge_length`. With gauge 0 (every existing file and the
  built-in tools) nothing changes. Cutting (`StockRun`), the view and the contact model use the tip.
- **Contact model** (`machsim_core::probe`, Proposal): the probe is triggered when the tool axis (X, Y of
  the machine position) is inside the setter's pad disc or the plate's rectangle and the tip is at or
  below that pad's top; one probe input for both (wired in parallel). Computed in steps, as ADR neer
  says; the tool number is the one of the last `ToolChanged` event (none yet, or not in the library:
  gauge 0, as Frage 330y A of ed3f says for the shape).
- **Firmware feedback** (ADR neer B): `machsim-firmware-io` writes the rule file into the run directory
  and starts the simulator with `-P <file>` when the machine file has a setter or a plate; the tap
  patch evaluates the rules after every step and every tool change, `probeGetState` returns the level,
  and a change is written as `<tick> P <0|1>`. Without a setter and a plate no `-P` is passed and
  everything is as today.
- **grblHAL build**: `scripts/build_grblhal.sh` adds `-DNGC_EXPRESSIONS_ENABLE=1` so a program can store
  and use the probe result (`#5063`, `#100 = ...`, `G43.1 Z[...]`) without a sender macro (Proposal).
- **Core event**: `FirmwareEvent::Probe { at, triggered }` and the `P` tag in the parser; the idle
  rebasing passes it like `M` and `C`.
- **Stream format 4**: `Hello` gets `probes` (`setter`: `x`, `y`, `diameter`, `top_z`, or null;
  `plate`: `x`, `y`, `width`, `depth`, `thickness`, `top_z`, or null) and `gauge_length` in each entry of
  `tools`; new message `Probe` (`at_ns`, `triggered`). A `Reset` (seek, late client, reload) is followed
  by `Probe` with the state at that time.
- **Flags**: `machsim-ctl run` gets `--config`, `--machine`, `--tools`, `--material` (meaning as in
  `machsim-server`, ed3f) to write the rule file; `machsim-server --live` uses the files it already
  loads.
- **Examples**: `config/machines/probe-router.toml`, `config/tools/probe-tools.toml`,
  `config/materials/pine-probe.toml` (values below), the programs `tests/fixtures/tool-length.nc`
  (measuring) and `tests/fixtures/tool-length-fixed.nc` (no measuring, fixed offset), and a section
  "Tool length" in `docs/config-formats.md` that walks through the workflow.

Example values (every number in the criteria follows from these):
- `probe-router`: X 0..300, Y 0..180, Z -100..0 mm, 250 steps/mm, manual changer, change time 0;
  setter `x = 280`, `y = 160`, `diameter = 10`, `top_z = -70`; plate `x = 20`, `y = 20`, `width = 30`,
  `depth = 30`, `thickness = 10`.
- `probe-tools`: T1 flat 6 mm `gauge_length = 40`; T2 flat 3 mm `gauge_length = 32.5`.
- `pine-probe`: stock X 0..100, Y 0..60, `top_z = -60`, thickness 20, cell 0.5 mm (plate top: Z -50).
- `tool-length.nc` (setup `$341=0`; the sender answers the tool-change wait with `~` as today):
  `G21 G90 G49`, `T1 M6`; at X20 Y20 `G38.2` down from Z 0 (machine) to the plate, `G10 L20 P1 Z10`
  (work Z 0 is the stock top for T1); at the setter X280 Y160 `G38.2`, `#100 = #5063` (the reference);
  cut 1 with T1: a line from X30 Y40 to X70 Y40 at work Z -2; `T2 M6`; at the setter `G49`, `G38.2`,
  `G43.1 Z[#5063 - #100]`; cut 2 with T2: a line from X30 Y50 to X70 Y50 at work Z -1. Rapid moves at
  machine Z 0 (`G53 G0 Z0`) between them, probing feed F200, spindle M3 for the cuts only.
- `tool-length-fixed.nc`: the same program without the second setter measurement; it applies
  `G43.1 Z-7.5` (the offset T2 of `probe-tools` should get) as a value from the controller's table would.

Out:
- LinuxCNC and FluidNC probe inputs (ADR neer says how; their own issues), grbl-sim.
- Contact other than tool axis over a flat pad: the edge of a tool's diameter, the shank, probing the
  stock itself (edge finders, metal workpieces), a plate that is removed or moved during the run, a plate
  that rests on a cut surface (its top is always stock `top_z + thickness`).
- Crash detection (the tip running into the setter or plate without probing, overtravel beyond the
  switch's travel); switch pre-travel, debounce, a second probe input (grblHAL's separate toolsetter
  input), probe-connected signals.
- grblHAL's automatic tool-change modes `$341=1..3` and `$TPW` (they need homing, which the simulator
  has no switches for); `G38.4`/`G38.5` are not claimed (they may work, nothing tests them).
- Changing setter, plate or gauge lengths during a live run (live runs cannot reload, ed3f); a firmware
  `N_TOOLS` tool table (`G43 H`, `G10 L1`).

## Acceptance criteria

Part A (`machsim-core`, `machsim-firmware-io`, `machsim-server`, `machsim-ctl`; expected values from the
example values above, not from the code; tests that need the built simulator are `#[ignore]`, nightly, the
rest use recorded fixtures or the stand-in).

Config:
1. Given the three example files, then they load: the setter at (280, 160) with diameter 10 and top -70,
   the plate at (20, 20), 30 x 30, thickness 10, T1 gauge 40.000 and T2 32.500, the stock from Z -80 to
   -60; every shipped file of ed3f still loads with gauge 0 and stock top 0, and every ed3f and m585 test
   passes unchanged.
2. Given a machine or tool file with a value out of range (`diameter = 0`, `width = 501`, `thickness = 0`,
   `gauge_length = -1`, `gauge_length = 501`), a wrong type or an unknown key in the new tables, then
   loading returns one error `<file>:<line>:<column>: <message>` naming the key and its range, as ed3f
   criterion 4 says (one fixture per case, line numbers written by hand).
3. Given a machine with a plate and `--no-stock`, then loading succeeds, `Hello.warnings` has one
   `plate_without_stock` line, the plate is not in the rule file and never triggers.

Gauge length and cutting:
4. Given `probe-router`, `probe-tools`, `pine-probe`, T1 current, spindle on and a cut at machine Z -22
   (tip -62) along Y 40 from X 30 to X 70, then the cells on that line have depth 2.000 mm within 0.01 mm
   below the stock top -60; the same steps with T2 (tip -54.5) cut nothing. With gauge 0 the m585 golden
   cuts (criteria 4 to 10 there) are unchanged.

Contact model (core, unit tests):
5. Given the example config, then for T1 the probe is triggered at machine (280, 160, -30.000) and not at
   (280, 160, -29.996) (one step above); for T2 at -37.500 and not at -37.496; for no tool (gauge 0) at
   -70.000; on the plate with T1 at (20, 20, -10.000) and not at -9.996; with the axis at X 285.004 (5.004
   from the setter's centre) never, at X 284.996 at -30.000; at (5, 20) (plate edge) triggered, at
   (4.996, 20) not.
6. Given the rule file written for the example config, then it has one `disc` line per tool and tool 0
   and one `box` line per tool and tool 0, the thresholds in steps are -7500 (T1 setter), -9375 (T2
   setter), -17500 (tool 0 setter), -2500 (T1 plate), and the core's contact function and a reference
   evaluation of the rule lines agree on 100 000 fixed-seed random positions per tool.
7. Given an event stream with steps and `ToolChanged`, then `machsim_core::probe` computes the level
   transitions (step index and tick); a stream without probes in the config yields none.

Firmware feedback (real simulator, `#[ignore]`, nightly; `machsim-ctl run` with the example config):
8. Given `T1 M6` (acknowledged with `~`), `G53 G0 X280 Y160` at machine Z 0 and `G91 G38.2 Z-60 F200`,
   then grblHAL reports `[PRB:280.000,160.000,-30.000:1]`, the event file has
   one `P 1` at the tick of the `S` line of the step that reached Z -30.000 (step -7500), and the Z
   steps after it total at most 140 (the deceleration from F200 at 10 mm/s^2 is 0.556 mm, 139 steps);
   the same run with T2 reports Z -37.500.
9. Given a `G38.2 Z-10` started at X 150 Y 100 (nothing under the tool), then grblHAL answers
   `ALARM:5`; given a `G38.2` started while the tip is already at or below the setter's top over the pad,
   then `ALARM:4`. No `P 1` in the first case.
10. Given `tool-length.nc` with the example config, then: the plate probe reports Z -10.000, the setter
   probes report Z -30.000 (T1) and -37.500 (T2), `$#` at the end reports a TLO of -7.500 on Z, the
   run ends `Idle` with every line answered `ok`; the stock has depth 2.000 mm within 0.01 mm on cut 1
   (Y 40 from X 32 to X 68) and 1.000 mm within 0.01 mm on cut 2 (Y 50 from X 32 to X 68), and nothing
   is cut anywhere else (cells farther than 3.1 mm from both lines are unchanged).
11. **Wrong length shows**: given `probe-tools` with T2's `gauge_length` changed to 35.5 (3 mm longer):
   with `tool-length.nc`, the T2 setter probe reports Z -34.500, the TLO is -4.500 and cut 2 is still
   1.000 mm deep within 0.01 mm; with `tool-length-fixed.nc`, cut 2 is 4.000 mm deep within 0.01 mm
   (3 mm too deep) and cut 1 is 2.000 mm. With the unchanged library, `tool-length-fixed.nc` cuts the
   same stock as `tool-length.nc` cell for cell.
12. Given two runs of `tool-length.nc` with `--speed 0`, then the rebased event streams have the `P`
   events at the same ticks and the same step index, and the `PRB` lines are identical.
13. Given the recorded event file of criterion 10, then the `P` transitions in it equal the ones the core
   computes from its steps and tool changes (criterion 7) at the same step index, every one.
14. Given a run without a setter and a plate (`hobby-router` or no config), then no `-P` is passed, the
   event file of `grblhal-3axis.nc` has no `P` line and the step counts and final position of the
   `3axis-fast-a` fixture, and the stdin `p` toggle of the fixture `probe-and-hold` still ends its
   `G38.2` (as recorded there).
15. Given the 3-axis program (`grblhal-3axis.nc`) with the example config, then the simulator's CPU time
   (getrusage of the waited child) is at most 10 percent above the same run without `-P` (measured,
   ceiling set as in m585 criterion 11).

Stream and server:
16. Given every format 4 message, including `Hello` with `probes` and `gauge_length` and `Probe`, when
   encoded and decoded, then the result equals the original, one line each; `Hello` of format 1 to 3
   fails naming the supported and the found version.
17. Given `machsim-server --config config --machine probe-router --tools probe-tools --material pine-probe
   --events <criterion 10 file>`, then `Hello` carries both probes and the gauge lengths, `Probe true`
   and `Probe false` follow at the `P` event times, and at `Ended` the stock equals the core's stock of
   criterion 10; a `Seek` to a time while the probe is triggered sends `Reset`, the whole grid, then
   `Probe true`.
18. Given `machsim-ctl run --config config --machine probe-router --tools probe-tools --gcode
   tests/fixtures/tool-length.nc --events out.txt`, then the run behaves as criterion 10; an unknown
   machine name or an invalid file exits non-zero with the ed3f error line before the firmware starts.
19. `machsim-core` gets no new dependency, still builds for `wasm32-unknown-unknown`, keeps
   `#![forbid(unsafe_code)]`; the patch file stays one file (`grblhal-sim-event-tap.patch`).

Part B (`machsim-app`; Bevy `MinimalPlugins`, no window, no GPU):
20. Given `Hello` with the example probes, then the scene has the setter as a cylinder of diameter 10 mm
   centred at (280, 160) with its top at Z -70 and 20 mm tall, and the plate as a box 30 x 30 x 10 mm
   centred at (20, 20) from Z -60 to -50 (within 0.001 mm); without probes, neither exists.
21. Given T1 (gauge 40) and `Position` (10, 20, -5), then the tool tip is at (10, 20, -45) and the tool
   reaches up to the head at Z -5; with gauge 0 b9zd criterion 19 holds unchanged.
22. Given `Probe true`, then the setter's and the plate's tops show the triggered colour and the readout
   shows "Probe: triggered"; `Probe false` and `Reset` without a following `Probe true` show "Probe:
   open"; the tool table panel lists the gauge length of each tool.
23. Given `cargo nextest run --workspace`, then criteria 20 to 22 run in the gate without a display; a
   screenshot test (`#[ignore]`, nightly) of criterion 10's run seeked into the T2 setter probe shows the
   setter, the plate and the tool above the setter, and the tester views the PNG.

## UX notes **(Proposal; no UX engineer runs before this slice)**

- The setter is a dark grey cylinder with a lighter pad on top; the plate a flat copper-coloured box on
  the stock. While the probe is triggered both pads turn green (green is used nowhere else in the
  scene); no animation, no label in the 3D view.
- Readout panel (right) gets a line "Probe: open" or "Probe: triggered"; the tool table panel (ed3f)
  gets a column "Gauge" in mm with 3 decimals.
- The tool is drawn from its tip up to the head at its gauge length, so a longer tool visibly hangs lower.

## Fragen

None open. Decided as **(Proposal)**, vetoable: machine Z is the gauge line and the tip is Z minus
`gauge_length` (default 0, so nothing existing changes); setter and plate in the machine file, the plate
on the stock top; one probe input for both; contact tested at the tool axis; `[stock] top_z` in the
material; grblHAL built with NGC expressions so the example program needs no sender macro; the example
values; the triggered colour green.

## Links

Requirements: epic [mw9q](../mw9q-machine-simulator/specification.md). ADRs: [adrs.md](adrs.md). Issue: #34. PR: (set when opened)
