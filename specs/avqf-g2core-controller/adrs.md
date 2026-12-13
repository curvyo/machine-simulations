# ADRs for "g2core as a controller"

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): run the controller as a separate process and tap it at the step layer; "Spike 2: more controllers" has the g2core row (build, clock, numbers, the two oddities) that this spec turns into criteria and replaces with measured numbers (criterion 20). Proposed; the factory builds on Frage yw06 A.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): g2core (GPL-2.0, `sim/` GPL-2.0-only) is only a child process, never linked; nothing of it or of the unpacked 32-bit libraries is committed (gitignored `firmware/`).
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): launcher and `g2core_steps_to_events` go into `machsim-firmware-io` (no new crate); `machsim-core` stays untouched: the adapter writes the existing event file at the 16 MHz clock every reader uses (400 kHz x 40, exact). The architect checks that when the build starts.

Dated notes (2026-12-13, Proposal; reversible in one PR):
- No new ADR: the controller family is decided in aafb; the open technical results (cause of the one-step offset and the close Y/Z pulses, how `M6` and program lines show in the recording, the PWM duty to rpm table) go into the aafb g2core row, as the notes of 08pf and td2h did.
- No firmware patch: `--steps` and `--out` are upstream features of `sim/`. If the findings of criteria 5, 6 or 10 turn out to need one, that is a change of scope: the implementer stops and the lead asks (a patch to g2core is a patch to GPL upstream code that we then carry).
- The unusual part is the build: `-m32`. System multilib first (CI), otherwise the distribution's packages unpacked in user space and linked statically, pinned by name and sha256 (the spike used Arch `lib32-glibc-2.44+r95+ga19add984c22-1` and `lib32-gcc-libs-16.2.1+r23+gd564253eb6c8-1`; archive packages stay downloadable). No `sudo`, nothing outside the project directory.
- Batch means the launcher runs `g2core-sim` to completion and converts afterwards; the live view of `machsim-server --live` then plays a finished event stream (as it does for recorded files), not a stream produced during the run. That is a limit of batch, named in the guide.
- No new dependency is planned (`std::process`, existing crates).

Dated notes (2026-12-13, lead proposal after the tester and review findings; reversible in one PR):
- Only `lib32-glibc` is pinned, not `lib32-gcc-libs` as the spike and the criterion-2 text say: a static link never reads the latter (only shared objects); `libstdc++.a`, `libgcc.a` and `crtbeginT.o` come from the host gcc's `32/` directory and are not checksummed. The script no longer fetches `lib32-gcc-libs`.
- Lines that are only `%` and `$` lines are not sent to g2core (the shared sender keeps them for the other controllers): g2core-sim runs nothing after a leading `%`, and a `$` group read answers with dozens of replies, which breaks the one-reply-per-line pairing of rejections.
- A `dwell` record is written when the item before the dwell is loaded, so the adapter starts a dwell at the end of the dwell or spindle ramp before it; its `ms` is a single-precision float.
