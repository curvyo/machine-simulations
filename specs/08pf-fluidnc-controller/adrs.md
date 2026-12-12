# ADRs for "FluidNC as a controller"

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): run the controller as a separate process and tap it at the step layer; "Spike 2: more controllers" has the FluidNC row (build, patches, clock, numbers) that this spec turns into criteria and replaces with measured numbers (criterion 17). Proposed; the factory builds on Frage yw06 A.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): FluidNC (GPL-3.0-or-later) is only a child process, never linked; patches are ours and applied at build time, the checkout and build output stay in the gitignored `firmware/`.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): launcher and `fluidnc_tap_to_events` go into `machsim-firmware-io` (no new crate); `machsim-core` stays untouched: the adapter writes the existing event file (idle markers of yq50 included) at a 1 MHz clock rate, which the parser already carries as `ClockRate`; the architect checks that when the build starts.

Dated notes (2026-12-12, Proposal; reversible in one PR):
- No new ADR: the controller family is already decided in aafb; the open technical choices (cause of the missing telnet replies, the marker that carries a `G4` dwell given FluidNC's clock stops while idle) are results of the build and go into the aafb FluidNC row, as the notes of yq50 and td2h did.
- No new dependency is planned (`std::process`, existing crates). A new one needs `cargo deny` and a line in the PR.
- The patches are split by purpose (not the spike's one file) so each can be offered upstream: glibc fix, a `Tap` engine beside `Simulator`, pin hooks, telnet loopback, telnet replies.
- The tap file format is the grblHAL one (`<tick> S|M|C|T|I ...`), so the adapter for FluidNC is a tick-rate conversion plus idle handling, not a second parser.
