# ADRs for "Front ends for grblHAL and `machsim-ctl run`"

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): run the real firmware as a separate process; front ends are the firmware's own interfaces (`-p` TCP) and a pty; the "Spike result" lists the open problems this spec turns into criteria or out-of-scope (1 idle gaps: Part B; 2 timed inputs: out; 3 rpm: out). Proposed; the factory builds on Frage yw06 A.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): `machsim-firmware-io` (process, TCP, pty) and `machsim-ctl` are created here; `machsim-ctl run` is the headless "run alone" until `machsim-server` exists; `-ctl` as a crate suffix is named in that ADR's last paragraph.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): the simulator is only ever a child process, never linked; the patch file is ours, the build output stays in the gitignored `firmware/`.

Dated notes (2026-12-11, Proposal; reversible in one PR):
- The pty is a bridge to the simulator's TCP port, not a second transport; one pty crate with a permissive licence (e.g. `rustix` or `nix`, MIT/Apache-2.0) passing `cargo deny`, justified in the PR; Linux and macOS only.
- Process handling uses `std::process` and threads; no async runtime (nothing here needs one), so `anyhow` and `std` only in `machsim-ctl`.
- The idle marker (Frage k8mr A) extends the event file by one tag and the core parser with it; it needs a small ADR (or an addendum to aafb) before Part B, written by the architect when Part A is merged, because it changes the format of spec w51j.
