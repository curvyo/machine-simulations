# ADRs for "Front ends for grblHAL and `machsim-ctl run`"

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): run the real firmware as a separate process; front ends are the firmware's own interfaces (`-p` TCP) and a pty; the "Spike result" lists the open problems this spec turns into criteria or out-of-scope (1 idle gaps: Part B; 2 timed inputs: out; 3 rpm: out). Proposed; the factory builds on Frage yw06 A.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): `machsim-firmware-io` (process, TCP, pty) and `machsim-ctl` are created here; `machsim-ctl run` is the headless "run alone" until `machsim-server` exists; `-ctl` as a crate suffix is named in that ADR's last paragraph.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): the simulator is only ever a child process, never linked; the patch file is ours, the build output stays in the gitignored `firmware/`.

Dated notes (2026-12-11, Proposal; reversible in one PR):
- The pty is a bridge to the simulator's TCP port, not a second transport; one pty crate with a permissive licence (e.g. `rustix` or `nix`, MIT/Apache-2.0) passing `cargo deny`, justified in the PR; Linux and macOS only.
- Process handling uses `std::process` and threads; no async runtime (nothing here needs one), so `anyhow` and `std` only in `machsim-ctl`.
- The idle marker (Frage k8mr A) extends the event file by one tag and the core parser with it; it needs a small ADR (or an addendum to aafb) before Part B, written by the architect when Part A is merged, because it changes the format of spec w51j.

Dated note (2026-12-11, Frage k8mr default A, Proposal): the idle marker. This is the addendum to aafb that the last note above asks for.
- Event format of spec w51j, extended by one line type: `<tick> I <0|1>`. The tap writes `0 I 1` at start-up (the core waits for the
  sender from tick 0, however long the boot takes on this host), then `I 1` whenever the core has nothing to do but wait (state Idle or
  Tool, no planned block, no dwell or other delay running) and `I 0` when it is busy again: just before the first step pulse, or when a delay
  starts. The mark is made at the start of each 1 ms SysTick, so a delay is a whole number of milliseconds between its `I 0` and its `I 1`.
- Rebasing (`machsim-firmware-io::rebase_idle`, `machsim-ctl run --rebased <file> --idle-gap <s>`): between the last step before an
  idle group (or tick 0 at the start) and the first step after it lie exactly the gap (default 1.000 s) plus the time the firmware
  was busy without stepping inside the group (a dwell keeps its 2 s). Other events inside the group (spindle, coolant, tool) move
  to the tick of the step before it, in file order. The markers are dropped. Anchoring on steps on both sides is what makes the
  stream reproducible: the ticks of the marks themselves depend on how fast the host ran the simulator thread ahead.
- Old files (no `I` lines) parse unchanged. `machsim-core` gets `FirmwareEvent::Idle { at, idle }` and `ClockRate::hz()`; applying an
  `Idle` event changes nothing. Before this note an `I` line was a parse error ("unknown tag").
- The tap patch also flushes the event file per line (criterion 6) and makes the simulator listen on loopback only (it listened on all
  interfaces and has no authentication); `machsim-firmware-io` keeps one connection to it for the whole run and bridges every front end to it.
- Measured (live test, two runs of the spike program, one with a 5 s pause of the sender): of 71 982 step intervals 30 differ, each by 1
  tick (spec criterion 10: at most 0.1 percent, at most 2 ticks); the steps drift apart by up to about 25 ticks over the run. A dwell
  of 2 s and a tool wait of 0 s or 3 s give step ticks that differ by at most 2 ticks.
- Known limits: spindle and coolant events that the core runs right after a motion carry the host's latency (up to several ms, they are
  stamped on the core's thread, not on the step clock); a feed hold (`!`) is not an idle state; a sender that does not wait for the
  machine (a full planner) sees the firmware's own planner behaviour, which depends on how fast the sender is.
