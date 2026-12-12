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

- Cut vertices: besides the `cell / 2` distance rule, a position also becomes a vertex (the one before the current) when
  the path since the last vertex leaves the straight chord by more than `cell / 20`. Without it a reversal (bottom of a
  drill, end of a zig-zag line) or a corner is never a vertex and the cut misses up to `cell / 2` there, which breaks
  criteria 4, 5 and 10. It still depends only on the events up to t, so criterion 9f holds; vertices may then be closer
  than `cell / 2`.
- At a spindle start, and at a tool change while the spindle runs, the current position is a vertex at once (a point cut
  with the current tool); positions after the last vertex when the spindle stops do not cut (the lag of the spec).
- `StockRun::take_changes` returns the bounding rectangle of the cells lowered since the last call; `Playback` turns it
  into one `StockDelta` after the `Position` of that time.
- `decode_server` checks a `StockDelta`'s length; a `ServerDecoder` that remembers the last `Hello` also checks the
  rectangle against the grid (criterion 12); the app uses the decoder.
- `--no-stock` together with `--stock` or `--cell` is an error naming both flags.
- Server CPU time (criterion 14) is measured for the whole server process (an upper bound of its threads' time), as in b9zd.
- App: one top mesh for the whole grid (24 000 vertices by default); a frame updates only the vertices of the union of
  the deltas that arrived and their neighbours' normals, then copies the arrays into the Bevy mesh once.
