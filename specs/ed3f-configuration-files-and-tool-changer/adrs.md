# ADRs for "Configuration files, tool table and tool changer"

- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): option A (one TOML file per machine, tool library and material, `format_version`) is built here, as are the tool table, magazine and the M6 swap as data. Proposed; the factory builds on it. Machine kinematics stay Cartesian 3-axis.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): parsing and validation take text and live in `machsim-core` (`config`, `changer` modules, no I/O); `machsim-server` reads the files and owns reload; the app only sends `Configure`/`Reload` and shows the result. No new crate. Proposed.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): the tool change comes from the tap's `T` event (`grbl.on_tool_changed`), tool numbers never from `?`; the grblHAL side is `$341=0` and the sender's `~` (spec section "What grblHAL needs for M6"). Proposed.
- [p789](../../docs/adr/p789-3d-ui-framework.md): the panels are `bevy_egui`. Accepted.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): the one new dependency must be permissive and pass `cargo deny`. Accepted.
- Specs: [m585](../m585-stock-removal-3axis/specification.md) (stream format 2, flags, tools), [b9zd](../b9zd-server-and-3d-view/specification.md), [w51j](../w51j-core-step-events-position/specification.md), [yq50](../yq50-front-ends-run-alone/specification.md).

No new ADR is needed: no new crate, platform, licence or persistence decision beyond whf1; the stream change is a `format_version` bump (3).

Dated notes (2026-12-12, Proposal; reversible in one PR):
- **TOML parser.** One new dependency in `machsim-core`: the `toml` crate (MIT OR Apache-2.0, pure Rust, no I/O, builds for wasm) with spans, so errors name file and line; `serde` with `deny_unknown_fields` gives the unknown-key errors. The line of a semantic error (duplicate, range) comes from the span of the key. If a span is not available for a case, the line of the table header is reported and the criterion 4 fixture says so. Justified in the PR with licence and `cargo deny` output.
- **Validation is one pass per file** that returns the first error, in file order; collecting several errors is not needed for files of 20 lines.
- **Change time as timeline rebasing.** `ToolChanged` at t shifts every later event by `change_time`, in the core, in integer nanoseconds, so playback, seeking and `duration_ns` need no special case and the result stays deterministic. The firmware's own state (`Tool`, waiting for `~`) is already collapsed by the idle rule of yq50; the change time is configured time, not measured time.
- **Config in the stream, not in the app.** The app never reads the files; `Hello` carries what it needs (`config`, `available`, `changer`, `tools`, `stock`), so a web client later needs no filesystem.
- **Reload restarts a recorded run at 0** instead of patching the running one: the machine's travel, stock and tools may all change, and a half-old state would be wrong. The simplest correct behaviour; live runs cannot restart.
- **Lookups at the edges.** Tool and slot lookups are by number in a sorted `Vec` (at most 99 entries); no map type, no trait, no plugin interface for changers: one `Changer` enum (`Manual`, `Magazine`) until a third kind is specified.
