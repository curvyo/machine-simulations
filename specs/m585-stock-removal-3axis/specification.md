# Stock removal for 3-axis cutting, live in the view

Status: Done (PR #17); criterion 25 (screenshot) not verified on a GPU
Priority: Must
Origin: Customer (epic mw9q, slice 4)

Issue: https://github.com/curvyo/machine-simulations/issues/5. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on: [w51j](../w51j-core-step-events-position/specification.md) (Done: units, `FirmwareEvent`, `Machine`, `MachineState`, `Run`), [b9zd](../b9zd-server-and-3d-view/specification.md) (stream format 1, `machsim-server`, `machsim-app`); live source needs [yq50](../yq50-front-ends-run-alone/specification.md) part A.

## Goal

The customer runs a 3-axis job (recorded or live) and sees the block of material being cut: the
tool removes material exactly where it moves with the spindle on, the cut surface appears in the
3D view while the job runs, and after a seek it is the right surface for that time. The same
surface is available headless as numbers (heights, removed volume), so a G-code program can be
checked in CI ("the pocket is 3 mm deep", "nothing was cut below Z -8").

## Users

- A maker who wants to see what a program cuts before it runs on the machine.
- A Curvyo developer who checks the CNC output against depths and volumes without a GPU.
- Later slices: tool and material config (slice 5), 4/5-axis with a dexel stock (slice 11).

## Parts (build A first)

- **Part A**: `machsim_core::stock` (heightmap, tools, swept removal), `machsim_core::cut` (events
  to cuts), stream format 2 (`machsim_core::stream`), `machsim-server` sends stock messages. Headless; tested with golden
  cuts and a socket client; no GPU.
- **Part B**: `machsim-app` shows the stock as a mesh that follows the stream. Mesh and update logic is
  tested headless; pictures are checked by `--screenshot` outside the gate.

## Scope

In:
- `Stock`: a heightmap over a box in machine coordinates (X, Y, top Z, bottom Z) with an explicit
  `cell` size in mm (default 0.5 mm, *0.15 mm since issue 33, lead note 2026-12-12 in [adrs.md](adrs.md)*; allowed 0.05 to 5 mm; at most 4 000 000 cells, else an error).
  One height per cell, stored as integer micrometres (4 bytes per cell), read at the cell centre:
  cell (i, j) has its centre at `(x0 + (i + 0.5) cell, y0 + (j + 0.5) cell)`. **(Proposal)**
- Default stock (until slice 5 has config files): X 0..100, Y 0..60, Z -20..0 mm in machine
  coordinates (top at Z 0, as G-code programs with G54 at the machine origin expect), 200 x 120 cells (*667 x 400 at 0.15 mm since issue 33*).
  Flags of `machsim-server`: `--stock <x0>,<y0>,<x1>,<y1>,<thickness>`, `--cell <mm>`, `--no-stock`
  (Frage zfyz). **(Proposal)**
- Tools as Rust values: flat end mill, ball end mill, V-bit (included angle 10 to 170 degrees), each with a
  diameter. Tool table on the server: repeatable `--tool <n>=flat:<d>`, `--tool <n>=ball:<d>`,
  `--tool <n>=v:<d>:<angle>`; a tool number without an entry is a flat 6 mm end mill. The tool
  that cuts is the one of the last `ToolChanged` event (none yet: the 6 mm flat). **(Proposal; slice 5 replaces the flags by `tools/*.toml`.)**
- `Stock::remove(tool, from, to)`: removes everything the tool touches while its tip moves in a straight line from
  `from` to `to` (3 coordinates in mm). Pure, deterministic, never raises a height (nothing is ever added).
  Tool surface at horizontal distance d from its axis, as height above the tip: flat 0 for d up to r;
  ball `R - sqrt(R^2 - d^2)` for d up to R (R = radius); V `d / tan(angle / 2)` for d up to r.
  A cell is lowered to the lowest tool surface over the move at its centre.
  No shank, holder or flute modelling: the tool is a solid of revolution that reaches up through everything.
- Cutting rule (`machsim_core::cut::StockRun`): positions come from `MachineState::position` (steps divided by steps per mm,
  never from the firmware's status); removal only while the spindle output is on and a tool is current
  (Frage d3k4). Consecutive step positions are thinned to cut vertices at least `cell / 2` apart
  (3D distance, from the last vertex; the first position after the start, a tool change or a spindle start is a vertex); `remove` runs
  along the line from vertex to vertex. The stock after time t is the function of the events up to t only: a
  position not yet a vertex has not cut yet, so the cut lags the tool by less than `cell / 2` (0.25 mm by default) and
  playing through t or seeking to t gives the same stock.
- `Stock` answers: height of a cell, `removed_volume()` in mm^3 (`Mm3` newtype), deepest point, cells of a rectangle.
- Stream format 2 (b9zd's table, JSON lines): `format_version` becomes 2; `Hello` gets `stock`
  (`x0`, `y0`, `x1`, `y1`, `top_z`, `bottom_z`, `cell`, `nx`, `ny`, or `null` with `--no-stock`) and `tools` (number, kind, diameter, angle);
  new message `StockDelta` with `at_ns`, `i0`, `j0`, `w`, `h` and `heights_um` (row-major, absolute Z in integer micrometres) for the bounding
  rectangle of the cells that changed. `Reset` also means: the client sets every cell to `top_z`. The server sends a `StockDelta` directly after each
  `Position` whose time step changed cells, never a delta for unchanged cells.
- Seek (recorded) and a late client (live): `Reset`, then one `StockDelta` of the whole grid with the stock at that
  time, then positions. The server keeps one `StockRun` per run and, for Seek, a fresh one run to the target.
- `machsim-app`: stock mesh updated from `StockDelta`, stock toggle, tool drawn with its diameter and tip shape from `Hello.tools`.

Out:
- Undercuts, rotary axes, 4/5 axes (slice 11); a tool that cuts sideways under the surface of a part of the stock above it.
- Shank, holder and flute collisions, tool length, cutting forces, chip load, tool wear, heat; spindle-off plunges as crashes (Frage d3k4).
- Work coordinate offsets (G54 is the machine origin in these fixtures); the stock is placed in machine coordinates.
- Material types and colours from files (slice 5), several stocks, stock from a model or an STL, fixtures and clamps.
- Exporting the stock (STL, image), measuring tools in the UI, undo of cuts, simulating a job twice on the same stock.
- Mesh LOD or GPU height-field rendering for grids beyond 4 000 000 cells.

## Acceptance criteria

Part A (`machsim-core`, `machsim-server`; core tests in `machsim-core/tests/`, golden tests share one
helper that turns a polyline of mm positions into step events at 250 steps/mm, spindle on first;
expected numbers below are computed from geometry, not recorded from the code; tests may not loosen a tolerance without a spec change).

Test stock of the golden cuts: X 0..100, Y 0..100, Z -20..0 mm, cell 0.5 mm (200 x 200 cells), flat top at Z 0; "depth" is the cell height below Z 0.

1. Given a new `Stock` with a cell size outside 0.05..5 mm, a grid beyond 4 000 000 cells, or a box with x1 <= x0, y1 <= y0 or zero thickness, then construction returns an error naming the value; otherwise every cell is at `top_z`, `removed_volume()` is 0 and the cell centres are as stated in Scope.
2. Given any sequence of `remove` calls (fixed-seed pseudo-random moves, all three tool kinds, inside, across and outside the stock), then no cell height ever increases, no height goes below `bottom_z`, and `remove` with `from` and `to` entirely above the top changes nothing and returns an empty rectangle.
3. Given the same `remove` calls twice, then the two stocks are equal cell for cell, and doing the same calls again on the result changes nothing.
4. **Pocket** (flat, 6 mm): plunge at (43, 43) to Z -3, then at Z -3 along the centre-line zig-zag Y = 43, 46, 49, 52, 55, 57 (X from 43 to 57 and back, 3 mm steps, the last 2 mm), then up. Then every cell whose centre is at most 2.9 mm from the tool-centre path has depth 3.000 mm within 0.01 mm (lead note 2026-12-12: the zig-zag joins its rows only at alternate ends, so near an unjoined end a cell 2.75 mm from the rectangle is 3.02 mm from the path and stays uncut; measured from the path, not the rectangle); every cell whose centre is 3.1 mm or more from it is unchanged; cells in between are not checked; `removed_volume()` is 1 176.8 mm^3 within 1.5 percent (400 mm^2 less four corners of (1 - pi/4) 3^2 mm^2, times 3 mm).
5. **Drill cycle**, flat 6 mm at (30, 30): tip from Z 5 down to Z -8 and back up. Cells with centre within 2.9 mm of (30, 30) have depth 8.000 mm within 0.01 mm; cells with centre farther than 3.1 mm are unchanged; `removed_volume()` is 226.2 mm^3 (cylinder r 3, h 8) within 3 percent. Same with a ball 6 mm to Z -3: a cell with centre at horizontal distance d <= 3 from (30, 30) has depth `sqrt(9 - d^2)` within 0.01 mm (the cell centred (30.25, 30.25) has 2.979 mm) and `removed_volume()` is 56.55 mm^3 (hemisphere r 3) within 4 percent. With a V of 90 degrees and 10 mm to Z -4: depth is `4 - d` (cell (30.25, 30.25): 3.646 mm) within 0.01 mm and the volume is 67.0 mm^3 (cone r 4, h 4) within 4 percent.
6. **Arc**: ball 4 mm, tip at Z -2, along the circle of radius 20 around (50, 50), a full turn given as step-derived positions (0.004 mm steps, through step events and `StockRun`). Then every cell whose centre is at radial distance e <= 2 from the circle has depth `sqrt(4 - e^2)` within 0.02 mm for e <= 1.9, and for 1.9 < e <= 2 the depth lies within 0.02 mm of the profile at some e' with |e' - e| <= 0.004 mm (lead note 2026-12-12: the rim is steep and the step path is up to 2 µm off the circle); cells farther than 2.1 mm from the circle are unchanged; `removed_volume()` is 789.6 mm^3 (2 pi 20 mm times a half disc of r 2) within 3 percent.
7. **V-carve line**: V 90 degrees 10 mm, tip at Z -2 from (20, 50) to (80, 50). Then the cells with Y centre 49.75 and 50.25 and X centre between 22 and 78 have depth 1.750 mm within 0.01 mm; a cell at distance e <= 2 from the line has depth `2 - e` within 0.01 mm; cells farther than 2.1 mm from the line are unchanged; `removed_volume()` is 248.4 mm^3 (60 mm times a triangle of width 4 and depth 2, plus a cone r 2, h 2 at the ends) within 3 percent. With a V of 60 degrees the depth at distance e is `max(0, 2 - e / tan(30 degrees))` within 0.01 mm.
8. Given the same moves in one `remove` call and in a polyline of the same line cut into 100 pieces, then the two stocks differ by at most 0.01 mm per cell (flat, ball, V) (the swept result is exact for a straight line, the pieces only add steps).
9. Given `StockRun` fed with `FirmwareEvent`s, then (a) steps with the spindle off, or before any `Spindle { on: true }`, change nothing, (b) `Spindle` on then the same steps cut, (c) a `ToolChanged` to another table entry changes the cutting shape from the next vertex, (d) positions outside the stock box cut nothing and are not an error, (e) no event ever raises a height, and (f) the state after time t is the same whether `StockRun` was fed all events up to t in one go or one by one with `advance` calls in between.
10. Given the fixture `3axis-fast-a` (the spike program; T1 is the default flat 6 mm) and the default stock, then after the last event: the cell with centre (10.25, 8.25) (on the pocket pass at Y 8) has depth 1.000 mm within 0.01 mm; the cells with centres (5.25, 20.25), (10.25, 20.25) and (15.25, 20.25) (the three drilled holes) have depth 3.000 mm within 0.01 mm; the cell (25.25, 25.25) (on the G2 arc around (25, 20), Z -1) has depth 1.000 mm within 0.01 mm; no cell is deeper than 3.01 mm; every cell with Y centre above 30 mm is unchanged. `3axis-fast-b` and `3axis-realtime` give a stock equal to `3axis-fast-a` cell for cell.
11. Given about 1 000 000 step events of a synthetic zig-zag (40 lines of 100 mm along X, 0.5 mm apart in Y, at 250 steps/mm, Z -1 mm, spindle on, flat 6 mm) and a stock of 400 x 300 cells (200 x 150 mm, cell 0.5 mm), then feeding them to `StockRun` takes at most 3.0 s of thread CPU time; the recorded fixture `3axis-fast-a` (71 983 steps) on the default stock takes at most 0.5 s. Both are ceilings measured with thread CPU time (`machsim-core/tests/cpu_time/`, CLAUDE.md §5), set at least five times above the first measurement; the tester records the measured values in the PR so a regression shows long before the ceiling.
12. Given every stream message including `Hello` with `stock` and `tools` and `StockDelta`, when encoded and decoded, then the result equals the original and an encoded message is one line; given `Hello` with `format_version` 1 sent to this decoder (or 2 to a version 1 decoder), then decoding fails naming the supported and the found version, as b9zd criterion 2 says; a `StockDelta` with `heights_um` of a length other than `w * h`, or a rectangle outside the `Hello` grid, is a decode error naming the line.
13. Given `machsim-server --events 3axis-fast-a --socket <s>`, when a client sends `Speed max` and `Play`, then it receives `Hello` with `format_version` 2 and `stock` as the default stock, a `StockDelta` directly after the first `Position` that changed cells and none for a `Position` that changed none, and when the client applies every delta to a grid of `top_z` cells, then at `Ended` the grid equals the core's `StockRun` result for the whole run cell for cell (micrometre equal), and at every `Position` it equals the stock of the core at that `at_ns`.
14. Given the same run, then the sum of the encoded `StockDelta` lines is at most 8 MB, no delta is larger than the bounding rectangle of its changed cells (a test with a job that cuts in two far corners within one tick: the delta is that rectangle, which is legal, and the sum is still within the ceiling), and streaming the run at `Speed max` with stock takes at most 4 s of server thread CPU time (b9zd criterion 13 without stock stays at 2 s). Ceilings, same rule as criterion 11.
15. Given `Seek` to time t in `3axis-fast-a`, then the server sends `Reset`, then one `StockDelta` of the whole grid whose cells equal the core's stock at t (also for t = 0: the flat grid), then `Position` messages as b9zd criterion 8 says; and `Play` after a seek ends with the same stock as an uninterrupted run, byte for byte in the messages of the second run (b9zd criterion 9 with stock).
16. Given `--no-stock`, then `Hello.stock` is null, no `StockDelta` is ever sent, and the byte stream equals format 2 without stock messages; given `--stock` or `--cell` values that are invalid (criterion 1), `--tool` entries that do not parse (kind, diameter <= 0, angle outside 10..170), then `machsim-server` exits non-zero with a one-line message naming the flag and leaves no socket file behind.
17. Given a live source (yq50 stand-in process in the gate, the real simulator `#[ignore]`, nightly), when a client connects late, then it gets `Hello`, `Reset`, one `StockDelta` of the whole grid with the stock so far, then live positions and deltas; the final stock equals the stock the core computes from the events the server saw.
18. Given `machsim-core`, then it has no new dependency beyond `serde` and `serde_json` of b9zd, still builds for `wasm32-unknown-unknown` and uses `#![forbid(unsafe_code)]`; no function in `stock.rs` or `cut.rs` is over ~60 lines without a note in the PR; and `cargo tree` shows no Bevy, egui or windowing crate below `machsim-core` or `machsim-server`.

Part B (`machsim-app`; mesh logic tested with Bevy `MinimalPlugins`, no window, no GPU):
19. Given `Hello` with a stock of 200 x 120 cells at 0.5 mm, then the scene has a stock block with its top at `top_z`, its sides down to `bottom_z`, and the top mesh has one vertex per cell centre whose Z equals the cell height (initially `top_z`); positions and size in the scene equal the machine millimetres within 0.001 mm (b9zd criterion 19's scene units).
20. Given a `StockDelta`, then exactly the mesh vertices of the delta rectangle and their normals (and the neighbours that share them) are updated and every vertex Z equals the delta's height within 0.001 mm; a `Reset` sets every vertex back to `top_z`; a delta outside the grid is ignored with a log line and does not panic.
21. Given a mesh update, then rebuilding the whole 200 x 120 top mesh takes at most 50 ms of thread CPU time and a delta of 32 x 32 cells at most 2 ms (measured on the mesh-building function, ceilings as in criterion 11); one `Update` frame applies all deltas that arrived since the last frame, not one frame per delta.
22. Given the key `S` or the stock checkbox, then the stock is shown or hidden without losing its state, and the trail and the travel box stay as in b9zd; given `Hello.stock` is null, then there is no stock and the control is disabled.
23. Given `Hello.tools` and a `Tool` message, then the tool in the scene has the diameter of that table entry (flat: cylinder, ball: cylinder with a hemisphere tip, V: cylinder with a cone tip of the given angle) and its tip stays at the `Position` (within 0.001 mm) for every kind; a tool number without an entry is the default flat 6 mm. *Lead note (2026-12-12, issue 32, (Proposal)): the drawn tool is more detailed than these solids, which stay its outline: a shank (3 to 6 mm), helical flutes (30 degrees; straight for a V-bit) in the number of the table's `flutes` (default 2) over its `length` (default three diameters), and the flat, ball or V end with the table's diameter and angle; it turns about its axis while the spindle runs, at 1.5 turns per second, not the real speed.*
24. Given `Hello` of format version other than 2, then b9zd criterion 25's message applies and no stock message is interpreted; given the server goes away, then the stock is kept as it was and the next `Hello` plus `Reset` replaces it.
25. Given `cargo nextest run --workspace`, then criteria 19 to 24 run in the gate without a display, GPU or network. Given a machine with a display (or software Vulkan) and `machsim-server --events 3axis-fast-a`, when the `#[ignore]` test (nightly or by hand) starts `machsim-app --screenshot out.png`, sends `Speed max` and `Play` and waits for `Ended`, then the PNG shows a non-empty image with at least 1 000 pixels of the cut colour (UX notes) and the process exits 0; the tester or lead views the PNG: the pocket, three holes and the arc groove of the spike program are visible.

## UX notes **(Proposal; no UX engineer runs before this slice)**

- The stock is a light wood-coloured block in the travel box: top face lit, sides darker. Cut cells get a darker shade by depth
  (colour ramp from the top colour at 0 mm to 60 percent of it at the stock's full thickness), so a 1 mm pocket and a 3 mm hole
  can be told apart without a legend. No wire-frame, no depth numbers on the surface.
- The tool is drawn with its real diameter and tip (flat, ball, V), in the steel grey of b9zd; the machine parts are not affected.
- Lead note (2026-12-12, issue 32, (Proposal)): the tool shows its shank, its flutes winding as a helix (darker towards the gullet bottom) and its end shape, held in a collet under a hex nut and the spindle nose; it turns while the spindle is on (clockwise from above for `M3`). The stock lies on the table: the table top is the stock's bottom (no riser).*
- `S` toggles the stock (tooltip names the key), next to the trail toggle in the bottom bar; the readout panel gets a line "Stock: removed
  <volume> mm^3 (client estimate from the received heights)" (needs the client to sum `cell^2 * (top - h)`; no volume message).
- At the seek of the timeline handle the surface may be replaced in one frame (a full delta); no animation.
- Large cut areas are cheap: only changed chunks of 32 x 32 cells are rebuilt per frame.

## Fragen

**Frage d3k4 (SPINDLE)**: Does a move cut while the spindle is off? A: no, material is removed only while the spindle output is on (recommended: a program that forgets `M3` shows an uncut stock, which is what the machine would do or break; nothing is faked). B: every move cuts, whatever the spindle does (shows the intended shape even when the program lacks `M3`). Default: A. Changing it is one condition in `cut.rs`.

**Frage zfyz (STOCK)**: Where does the stock come from before slice 5 has config files? A: a default box in machine coordinates plus flags `--stock`, `--cell`, `--tool` (recommended: smallest, replaced by `materials/*.toml` and `tools/*.toml` in slice 5). B: pull a small stock and tool file (TOML) forward from slice 5 into this slice. Default: A.

Decided as **(Proposal)**, vetoable at the demo: heightmap cell 0.5 mm by default, centre-sampled heights stored as integer micrometres, the cut vertex spacing of `cell / 2` (so the cut lags the tool by under 0.25 mm), the default stock box and its Z range, the flat 6 mm default tool, `StockDelta` as one bounding rectangle per `Position`, absolute heights in micrometres in JSON lines, no client-side removal (the server owns the stock; the app only draws it), stock sent also for live runs.

## Links

Requirements: epic [mw9q](../mw9q-machine-simulator/specification.md) slice 4. ADRs: [adrs.md](adrs.md). PR: (set when opened)
