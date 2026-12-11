# ADRs for "Core: step events to machine position"

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): the step layer is the tap; the "Spike result" has the event file format, the 16 MHz tick and the proposed `FirmwareEvent`, which this slice implements; position comes from steps, never from the firmware's status. Proposed; the factory builds on Frage yw06 A.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): `machsim-core` is created here (no I/O, no UI); `machsim-firmware-io` and `-ctl` are not.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): Part B fetches and builds firmware into the gitignored `firmware/`; only our own patch file is committed.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): machine axes are data (steps per mm, travel); the TOML format is slice 5, here they are Rust values shaped so that TOML can fill them later.

Dated notes (2026-12-11, Proposal; no ADR needed, reversible in one PR):
- Fixtures are gzip, tested through a dev-dependency `flate2` (MIT/Apache-2.0, must pass `cargo deny`); the core crate itself has no dependency but `thiserror`.
- Out-of-travel is reported and not clamped: the core describes what the firmware did.
- Core CI check for `wasm32-unknown-unknown` is added with the crate, as the Curvyo rule asks.
