# ADRs for "Machine simulator"

Proposed on 2026-12-11; p789 and ad4v accepted the same day. Slice 1's result can change [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md).

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): run the real firmware as a separate process and tap the step layer, or in QEMU; one step-event stream behind the tap. Slice 1 (2026-12-11): grblHAL Simulator tap confirmed, grbl-sim dropped, QEMU postponed; proposed `FirmwareEvent` in the ADR.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): `machsim-core`, `machsim-firmware-io`, `machsim-server` (headless), `machsim-app` (client).
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): AGPL-3.0-or-later, firmware never linked or vendored (Frage 64nm, A).
- [p789](../../docs/adr/p789-3d-ui-framework.md): Bevy with egui (Frage 32hw, A).
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): TOML configs, heightmap stock first, tool changer as data (Frage fce1).
