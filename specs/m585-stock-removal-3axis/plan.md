# Plan: Stock removal for 3-axis cutting, live in the view

Spec: [specification.md](specification.md), ADRs: [adrs.md](adrs.md). Issue #5, branch `issue-5-stock-removal`.
Fragen d3k4 and zfyz: default A (no cut with the spindle off; default box plus server flags). Numbers in brackets are
acceptance criteria.

## Affected

- `machsim-core`: units `Mm3`, `Um`, `Degrees`; new module `stock` (heightmap `Stock`, `Tool`, the swept lowest tool
  surface per cell in `stock/sweep.rs`); new module `cut` (`ToolTable`, `StockRun`: events to cut vertices to `remove`);
  `stream` format 2 (`Hello.stock`, `Hello.tools`, `StockDelta`, a decoder that knows the `Hello` grid);
  `playback` carries an optional `StockRun` and sends `StockDelta` after `Position`, a full grid after `Reset`.
  No new dependency.
- `machsim-server`: flags `--stock`, `--cell`, `--no-stock`, `--tool`; the default stock; the live late join sends the stock so far.
- `machsim-app`: `stock` module (grid folded from the stream, top mesh data, tool shape parts), scene systems, the stock
  and tool meshes in `visuals`, the `S` toggle and the readout line.

## Tasks

Part A
- [x] T1 Tests, then units and `Stock::new`, cell centres, queries (height, volume, deepest, rectangle). [1]
- [x] T2 Tests, then `Stock::remove` with the closed-form sweep for flat, ball and V: invariants with a fixed-seed generator,
  determinism, idempotence, the 100-piece comparison. [2, 3, 8]
- [x] T3 Golden helper (polyline to step events at 250 steps/mm, spindle on first) and the golden cuts: pocket, drill (flat,
  ball, V), arc, V-carve line. [4, 5, 6, 7]
- [x] T4 Tests, then `StockRun`: spindle rule, tool changes, outside the box, never raises, chunked feeding equals one go;
  fixtures `3axis-fast-a`, `-b`, `-realtime`. [9, 10]
- [x] T5 CPU-time tests in `machsim-core/tests/cpu_time/` (thread CPU time from `/proc/thread-self/schedstat`). [11]
- [x] T6 Tests, then stream format 2: round trip, version errors both ways, `StockDelta` length and grid errors. [12]
- [x] T7 Tests, then `Playback` with stock: delta after the `Position` that changed cells, seek (`Reset`, full grid, path),
  live late join; server flags and their errors; socket client tests. [13, 14, 15, 16, 17]
- [x] T8 Dependency and wasm checks. [18]

Part B
- [x] T9 Tests, then the stock grid and top mesh data under `MinimalPlugins`: block, vertices per cell, delta update with
  normals, reset, bad delta, one update per frame, CPU time of rebuild and 32 x 32 delta. [19, 20, 21]
- [x] T10 Tests, then toggle `S`, disabled without stock, tool shape from `Hello.tools`, version and reconnect handling. [22, 23, 24]
- [x] T11 Meshes in `visuals`, egui toggle and readout line; the `#[ignore]` screenshot test counts cut-colour pixels. [25]

## Validation

Gate of CLAUDE.md §6 into one file; `cargo deny check`; `cargo build --target wasm32-unknown-unknown -p machsim-core`;
ignored tests once (`--run-ignored only`; the screenshot test needs a display or software Vulkan).

## Decisions on the way (Proposal)

- Cut vertices: besides the `cell / 2` distance rule, the position farthest off the chord from the last vertex becomes a
  vertex when the path since that vertex leaves the chord by more than `cell / 100` (5 um by default). Without it a
  reversal (bottom of a drill, end of a zig-zag line) or a corner is never a vertex and the cut misses up to `cell / 2`
  there, which breaks criteria 4, 5, 7 and 10. It still depends only on the events up to t, so criterion 9f holds;
  vertices may then be closer than `cell / 2`.
- At a spindle start, and at a tool change while the spindle runs, the current position is a vertex at once (a point cut
  with the current tool); positions after the last vertex when the spindle stops do not cut (the lag of the spec).
- `StockRun::take_changes` returns the bounding rectangle of the cells lowered since the last call; `Playback` turns it
  into one `StockDelta` after the `Position` of that time.
- `decode_server` checks a `StockDelta`'s length; a `ServerDecoder` that remembers the last `Hello` also checks the
  rectangle against the grid (criterion 12); the app uses the decoder.
- `--no-stock` together with `--stock` or `--cell` is an error naming both flags.
- Server CPU time (criterion 14) is measured for the whole server process (an upper bound of its threads' time), as in b9zd.
- The server shuts down its live source before it exits (it waits up to 2 s for its sessions), and the server tests stop
  the server with SIGTERM before SIGKILL; before, a killed server left its firmware child running.
- Functions over ~60 lines: `SideMesh::build` (63, four sides as data) and `visuals::sync_stock` (62, Bevy system
  parameters); `stream.rs` is 529 lines (message types with their field docs). Kept as they are.
- App: one top mesh for the whole grid (24 000 vertices by default); a frame updates only the vertices of the union of
  the deltas that arrived and their neighbours' normals, then copies the arrays into the Bevy mesh once.

## Findings for the spec owner

- Criterion 4: a zig-zag joins its rows only at alternate ends, so beside a row end without a join the flat 6 mm tool
  leaves a scallop: cell (40.25, 44.25) is 2.75 mm from the rectangle but 3.02 mm from the path and stays uncut. The test
  checks full depth where the centre-line passes within 2.9 mm, the unchanged band beyond 3.1 mm of the rectangle and the
  volume (within 1.5 percent) as written.
- Criterion 6: at the groove's rim the ball surface is steep (d depth / d e = e / sqrt(4 - e^2), 17 at e = 1.9965) and
  the step path lies up to half a step (2 um) off the circle per axis, so 0.02 mm of depth cannot hold for e near 2. The
  test checks 0.02 mm for e <= 1.9 and, for 1.9 < e <= 2, the profile at e +- one step (4 um) plus 0.02 mm.

## Measured (2026-12-12, this machine)

| What | Measured | Ceiling |
|---|---|---|
| `StockRun`, 1 017 751 zig-zag steps, 400 x 300 cells (thread CPU) | 0.18 s | 3.0 s |
| `StockRun`, `3axis-fast-a` on the default stock (thread CPU) | 0.012 s | 0.5 s |
| Server, `3axis-fast-a` at `Speed max` with stock (process CPU) | 0.03 s | 4 s |
| `StockDelta` lines of `3axis-fast-a` | 115 411 bytes in 462 deltas | 8 MB |
| App: top mesh 200 x 120 plus sides, built (thread CPU) | 3.7 ms | 50 ms |
| App: 32 x 32 delta on the top mesh (thread CPU) | 0.55 ms | 2 ms |

## Issue 33: finer default cell (2026-12-12)

- [x] Measure `StockRun`, delta bytes and server CPU at 0.5, 0.2, 0.15 and 0.1 mm; pick the finest cell that keeps the
  ceilings (criteria 11, 14): 0.15 mm (dated note in [adrs.md](adrs.md)).
- [x] `DEFAULT_CELL` 0.15 mm, shipped materials `cell = 0.15`; golden tests keep 0.5 mm explicitly (`GOLDEN_CELL`).
- [x] App, test first (`machsim-app/tests/all/stock_issue33.rs`): Sobel-weighted vertex normals (criterion 20 still
  holds), the top mesh uploaded in 64 x 64 chunks, only touched chunks re-uploaded.
- [x] Screenshots of a hobby-router run (pocket, holes, ball arc, V-carve) before and after, by hand (xvfb, lavapipe).

| What (default stock, 0.15 mm, 667 x 400 cells) | Measured | Ceiling |
|---|---|---|
| `StockRun`, `3axis-fast-a` (thread CPU) | 0.082 to 0.092 s | 0.5 s |
| Server, `3axis-fast-a` at `Speed max` with stock (process CPU) | 0.14 to 0.15 s | 4 s |
| `StockDelta` lines of `3axis-fast-a` | 3 541 705 bytes | 8 MB |
| App: top mesh 667 x 400 plus its 77 chunks, built (thread CPU, debug) | 64 to 69 ms | 500 ms |
| App: one-frame change of the 6 mm tool, 44 x 40 cells, 4 chunks (thread CPU) | 1 ms | 10 ms |
