# ADRs for "Stock removal for 3-axis cutting, live in the view"

- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): the heightmap (option C) behind one `Stock` type with `remove(tool, from, to)` is built here; dexel (D) stays the replacement for slice 11. Tools and the default stock are Rust values and server flags until slice 5 brings the TOML formats. Proposed; the factory builds on it.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): `Stock`, tools and the cut logic live in `machsim-core` (no I/O, no UI, wasm-capable); the server owns the stock and the stream carries it ("stock changes" are named there); the app only draws it. No new crate. Proposed.
- [p789](../../docs/adr/p789-3d-ui-framework.md): the stock mesh is a Bevy `Mesh` built from the heightmap in chunks. This slice is the test of p789's fallback clause (wgpu + egui if the stock mesh fights Bevy): if criterion 21 cannot be met, the architect is asked before any switch. Accepted.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): positions come from step events, never from the firmware's status; the stock follows the same rule. Proposed.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): no new dependency; `serde` and `serde_json` of b9zd are reused. Accepted.
- Specs: [w51j](../w51j-core-step-events-position/specification.md) (`MachineState`, `Run`), [b9zd](../b9zd-server-and-3d-view/specification.md) (stream, server, app, `format_version`), [yq50](../yq50-front-ends-run-alone/specification.md) (live source).

No new ADR is needed: nothing here is on the list of CLAUDE.md §3 that asks for one (no new crate, platform, dependency or licence); the stream change is a `format_version` bump the document model of b9zd already provides for.

Dated notes (2026-12-12, Proposal; reversible in one PR):
- Heights are integer micrometres (`i32`, newtype), computed in `f64` and rounded once per cell update, so the stock is bit-equal for equal input on one build and the stream carries integers (no float formatting in the delta). Cross-platform bit-equality is not promised: `tan` of the V angle is computed once per tool and `sqrt` is exact, nothing else is transcendental in the per-cell path.
- Removal is the exact sweep of the tool solid of revolution along a straight segment, sampled at cell centres; per cell the lowest tool surface is found by the closest approach of the cell centre to the segment (flat, V: closed form on the segment's horizontal projection and the end points; ball: closed form per cell). If the implementer finds a closed form too costly for criterion 11, a fine sampling of the segment (at most `cell / 4` apart) is allowed when criteria 4 to 8 still hold; say so in the PR.
- Cut vertices are at least `cell / 2` apart (criterion 9f, "state at t depends only on events up to t") instead of one removal per step: at 250 steps per mm a step is 0.004 mm, so per-step removal would cost about 125 times more for no visible gain.
- Stream: `StockDelta` is the bounding rectangle of the changed cells with absolute heights, not a list of cells; a worst case is a full grid per tick, which is why criterion 14 has a byte ceiling. If it fails on real jobs the next step is run-length coding in a format 3, not a smarter delta in format 2.
- The client holds no removal logic and does not know tools; it only receives heights. This keeps the stock identical for every client (app, a web client later, `machsim-ctl` checks).
- Heightmap memory: 4 bytes per cell, 16 MB at the 4 000 000 cell limit; the limit exists so a typo in `--cell` does not allocate gigabytes.

Dated note (2026-12-12, issue 33, lead Proposal; reversible in one PR): **the default cell is 0.15 mm**, fixed, not
adaptive.
- Measured on the default stock (100 x 60 mm) with `3axis-fast-a`, thread CPU time of `StockRun`, the summed
  `StockDelta` lines of a `Speed max` run and the server's CPU time:

  | cell | grid | `StockRun` | deltas | server CPU |
  |---|---|---|---|---|
  | 0.5 mm (m585) | 200 x 120 | 15 ms | 0.12 MB | 0.03 s |
  | 0.2 mm | 500 x 300 | 47 ms | 1.48 MB | 0.08 s |
  | 0.15 mm | 667 x 400 | 92 ms | 3.54 MB | 0.15 s |
  | 0.1 mm | 1000 x 600 | 265 ms | 9.85 MB | 0.41 s |

- 0.1 mm breaks the 8 MB delta ceiling of criterion 14; 0.15 mm is the finest that keeps every m585 ceiling as it
  is (0.5 s, 8 MB, 4 s), so none is re-stated. The margin of the delta ceiling shrinks to 2.3 times the measurement;
  the next step for a finer cell is run-length coded deltas in a format 3 (note above), not a looser ceiling.
- Adaptive (`min(0.2 mm, smallest tool diameter / 20)`) was rejected: it couples the stock to the tool table, a later
  tool change cannot refine a stock that exists, and with the hobby tools it gives the same 0.15 mm.
- The shipped materials (`config/materials/pine.toml`, `acrylic.toml`) get `cell = 0.15` too, so the hobby-router run
  is as fine as the built-in default. The golden tests of criteria 1, 10, 14, 15 and 17 keep their explicit 0.5 mm
  cell on the default box (`GOLDEN_CELL`); criteria 11, 13 and 14's budgets run on the new default.
- The app: the top mesh is uploaded in chunks of 64 x 64 squares (seam vertices shared), a change re-uploads only the
  chunks holding its vertices; the vertex normal uses Sobel weights over the 3 x 3 neighbourhood (still only the direct
  neighbours, so criterion 20 holds) so round walls are not lit as stairs. Building the whole 667 x 400 top mesh and
  its 77 chunks takes 69 ms of thread CPU time (debug build of the app), a one-frame change of the 6 mm tool (44 x 40
  cells, 4 chunks) 1 ms; ceilings 500 ms and 10 ms (`machsim-app/tests/all/stock_issue33.rs`). Criterion 21's
  ceilings for the 200 x 120 grid stay.
