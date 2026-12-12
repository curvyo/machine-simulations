# ADRs for "LinuxCNC as the second firmware target"

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): run the controller as a separate process and tap it at the step layer; the "Spike result" row "LinuxCNC sim" is the starting point and is replaced by Part A's numbers (HAL `sampler`/`halsampler` on `stepgen.N.step/dir`, no patch; unverified so far). Proposed; the factory builds on Frage yw06 A.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): LinuxCNC (GPL-2.0) is only a child process (or a container), never linked; the build output stays in the gitignored `firmware/`.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): the launcher and the `halsampler` converter go into `machsim-firmware-io` (no new crate); `machsim-core` stays untouched if the converter writes the existing event file at 16 MHz ticks (sample index times base period, converted).

Dated notes (2026-12-12, Proposal; reversible in one PR):
- No new ADR before Part A: the choice of installation way (Frage x3vg) and the idle source (criterion 7) are results of the spike and go into the aafb "Spike result" as the notes of yq50 did. If C wins, the container is an implementation detail of `scripts/build_linuxcnc.sh` and `machsim-firmware-io`'s launcher (one more process kind: `podman run`), still no new crate; the architect checks that when Part B starts.
- A new dependency in Part A or B (for example a container API crate) needs `cargo deny` and a line in the PR; the plan is to use `std::process` only.
- (2026-12-12, lead decision) `linuxcncrsh` binds every interface upstream; the build script applies a one-line patch (`firmware-patches/linuxcnc-rsh-loopback.patch`) so that it binds 127.0.0.1 only. The tap stays unpatched.
- (2026-12-12, lead proposal, criterion 15) A "sender that waits" is a client of the printed `linuxcncrsh` port that types MDI lines (`set mdi ...`) with pauses; `machsim-ctl run --controller linuxcnc` without `--gcode` is that mode. `--gcode` keeps sending the file with `set open`/`set run` (LinuxCNC runs it without pauses), so no line-by-line feeder was built.
