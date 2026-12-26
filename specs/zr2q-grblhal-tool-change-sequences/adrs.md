# ADRs for "grblHAL tool-change sequences" (issue #55)

Architect, 2026-12-26. Every firmware fact below was read in `firmware/grblhal-sim` (core `ed377fe`, simulator `63fd410`) and,
where it says "ran", run on the built, patched simulator (`-t 0 -p -P -E`, a throwaway script driving it over TCP; the replies
are quoted in the specification's facts 2 to 7). No new ADR file: every decision below extends an existing ADR inside its own
decision and is reversible in one PR.

## ADRs this spec depends on or extends

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): real firmware or nothing. The sequence is the
  firmware's (the core's handler, or a `tc.macro` the firmware's macro plugin runs); our code adds no step, state or message.
  Dated note added: a `tc.macro` is machine configuration the firmware executes, like `$` settings, not an emulation.
- [neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md): the probe rules (B) stay; this spec changes only which
  tool they use between the `M6` and the `T` event in modes 1 to 3 (D3). Dated note added.
- [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md): the `input` action and the pipe command of decisions 3
  and 6 gain the pin `probe` (D4); state lines (decision 5, `R`) gain one more stretch (D5).
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): fault kinds, effects, dump `format_version` 1 rules. One new
  pin, no new kind (D4); two dump keys under decision 7's "new fields keep the version" (D6, D8). Dated note added.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md) and [ed3f adrs](../ed3f-configuration-files-and-tool-changer/adrs.md):
  `[tool_setter] touch_off_z` and `[changer] macro` are optional keys, file `format_version` stays 1; the `Changer` enum stays
  `Manual`/`Magazine` (a macro is a property of a magazine, not a third kind).
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): parsing, the probe-tool rule, the message and changer parts of the dump
  in `machsim-core`; copying the macro folder, `-d` and 0xA3 in `machsim-firmware-io`; flags in `machsim-ctl`/`machsim-server`. No new crate.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): `-d` mounts a directory; the macro plugin is in the pinned
  simulator tree already; no dependency. Accepted.

## Decisions (all Proposal)

**D1. Where the sequence comes from.** Part A: the core's own handler for `$341=1..3` (`tool_change.c:426-546`), driven by a
sender that sends 0xA3 then `~`. Part B: the firmware's macro plugin runs a hand-written `tc.macro` from a directory mounted with
`-d` (Frage wap6 default A). Rejected: moves computed by our code (a protocol emulation, aafb); `tc.macro` generated from
`[changer]` (our code would decide what a changer does; wap6 B, the customer's call); a hardware ATC plugin (not in the simulator
tree; writing one is C code of ours inside the firmware, an emulation by another name).

**D2. 0xA3 in the built-in senders.** `machsim-ctl run --gcode` and the server's live sender send 0xA3 then `~` at `Tool` only
when the effective `$341` is 3; otherwise only `~`, byte for byte as today. With `$341` 1 or 2 they refuse to start (one line),
because the firmware then waits for a `$TPW` our senders never send. Rejected: always 0xA3 (works in mode 0, ran, but changes
the sender bytes every kthx/yq50 transcript test compares); `$TPW` in our sender (our code would decide the touch-off of a manual mode).

**D3. The tool the probe model uses.** The tap's probe rules switch to the pending tool when the firmware enters `Tool` in modes 1
to 3 (`settings.tool_change.mode` 1..3, no ATC), taking it from `gc_state.tool_pending` (or by chaining `grbl.on_tool_selected`),
and write `<tick> U <tool>` at that tick; the `T` event still comes when the firmware sends it. The core parses `U` as
`FirmwareEvent::Mounted` (rebased like `M`); `probe::transitions` uses the latest `Mounted` or `ToolChanged`, so the n030
cross-check holds. The dump's `tool` and the cut stay on `T` (the firmware's report). Physical reason: in `Tool` the operator has
put the new tool in, before the firmware is told. Mode 0 keeps switching at `T` (no `U`): no mode 0 run changes; a mode 0 sender
that probes in `Tool` after 0xA3 measures with the old gauge length (known limit, docs). Rejected: switching at `on_tool_selected`
(before the retract, while the old tool is still in); changing the firmware's `T` timing (not ours to change); no event (the
core's check and the tap would disagree).

**D4. Per-step failures with the existing fault kinds.** Pin `probe` of kind `input` (effect `firmware`), levels `on`, `off`,
`auto`: the tap's probe level is forced, or back to the rules. Triggers as today: `line` (before `T<n> M6`), `time`, and `position`,
which is what scripts a failure at one step of the one `M6` line (a box at the setter). Pipe command `input probe <on|off|auto>
[<n>]`; a forced change writes `P` and arms the probe barrier as a rule change does; the probe has no interrupt, so the press must
not wait for one (unlike reset and e-stop). `duration` is refused for `probe` (its "opposite level" would be ambiguous; a second
fault with `auto` says it). Slot empty and tool not released: an injected `error` at the `M6` line (kthx, effect `injected`) or
nothing (Frage kbxs default A). No new kind. Rejected: a new kind `probe` (a copy of `input`'s machinery); a `toolchange` kind
that drops or skips steps (emulation); moving the setter per scenario (cannot say "stuck closed").

**D5. What the tap reports.** New event tags: `U <tool>` (D3) and `G <text>` (every `[MSG:...]` line the firmware writes, the text
between `[MSG:` and `]`, caught where `sim_socket_out` already counts reply lines, at the tick of the event before it like `A` and
`R`). States: in modes 1 to 3 the `R` lines are written from entering `Tool` until idle (like the stretch after homing). Rejected
for messages: the broker stamping lines it reads from the wire (host-dependent time); a hook in `report_message` (a core patch for
what the driver already sees). A `(msg, ...)` printed during motion may carry a tick a few steps late (the grbl thread prints it
after the stepper started its block); if Part B's criterion 15 needs exact ticks, the stepper's enqueue (`stepper.c:531`) is
stamped instead, as a dated note.

**D6. Files and formats.** Event file: `U`, `G` (old files parse as before; the parser rejects nothing new). Inputs file: no new
line; header stays `machsim-inputs 4` for a run with an `input` fault; the pin table grows by `probe`. Machine file:
`[tool_setter] touch_off_z`, `[changer] macro`. Scenario: pin `probe`, level `auto`. Dump `format_version` 1: `messages` (left out
when empty) and, Part B, `changer` (magazine machines only). Server stream: no change in Part A; Part B shows the macro's moves
through the existing `Step`/`ToolChange` messages (no bump).

**D7. Setup lines.** `G10 L2 P9` (G59.3; `P8` is G59.2, ran) from the setter's X, Y and `touch_off_z`, after the scenario's
settings, when the effective `$341` is 2 or 3. With a `macro`, no `$341` line at all (the firmware answers `error:53`): the
server's and the job's `$341=0` (`machsim-core/src/job.rs:454`) are left out and a scenario `$341` is a load error.

**D8. Slot occupancy and the tool in the spindle (Part B).** Dump `changer` is the slot model ed3f already has
(`machsim-core/src/changer.rs`, `Changer::with_slots`, the 3D scene's occupancy, ed3f criterion 10) evaluated at the end of the
run from the machine file and the `T` events, marked `"source": "model"`. Rejected: reading the macro's own parameters (its
business, not a firmware report); inferring drops and picks from positions near a slot (a guess that looks like firmware state).

**D9. Out.** Our own changer logic, G30 tool change (`$346` bit 1) and `$TPW` as scripted features, mode 0 probe-tool switch, sensor
inputs (Part C, only with kbxs B: then a patch of `src/driver.c` registering aux ports, its own dated note here), other controllers
(the new keys and pin are refused there in one line).

## Build order

1. **Part A1 (tap and core):** tap `U`, `G`, the `R` stretch, the forced probe level and pipe command; core parser, `transitions`,
   dump `messages`, fault pin `probe`. Recorded fixtures by the documented command.
2. **Part A2 (harness):** `touch_off_z`, `G10 L2 P9`, D2 in both senders, `limits-setter-router`, scenarios, docs. Demo of Part A.
3. **Part B** after A (needs the probe pin and `messages`): `macro`, `-d` with a copy in the run directory, D7's skipped lines,
   dump `changer`, `atc-router` macro. 4. **Part C** only with kbxs B.

## Guards that must stay green (run them, do not rewrite them)

- Manual change, `$341=0`, only `~`: `machsim-ctl/tests/acceptance_yq50.rs` c17; `machsim-firmware-io/tests/all/{pty,rebase,live}.rs`
  c17 / c16_c17; `machsim-server/tests/all/hold_hzak.rs` c32 to c36; `machsim-firmware-io/src/sender.rs` unit tests (`a_firmware_that_holds_gets_its_tilde`);
  `machsim-server/tests/all/acceptance_ed3f.rs` c9, c10, c13; `machsim-firmware-io/tests/all/ports_2vw2.rs` c9_c11; `machsim-core/tests/all/live_setup_hzak.rs`.
- Hold and jog: `machsim-ctl/tests/acceptance_anjs_b_tester.rs` c20; `machsim-ctl/tests/edges_anjs_b_tester.rs` (jog). No test
  jogs in `Tool` today: criterion 5 adds one.
- Probe and tap: `machsim-core/tests/all/tool_length_n030.rs` c13 (the core's transitions equal the tap's `P`);
  `machsim-ctl/tests/acceptance_n030.rs` live_c09, live_c12 (same `P` ticks), live_c15 (rules at most 10 % CPU);
  `acceptance_anjs_b_tester.rs` c24 (at most 5 % CPU); determinism `acceptance_kthx.rs` c10, c11, `acceptance_anjs.rs` c6,
  `acceptance_anjs_b_tester.rs` c17, `acceptance_yq50.rs` c10, c14, c15. A new recording that differs only by `G` lines is
  refreshed in the same commit with the reason.

## Risk to check first in A1

At `-t 0` the clock waits for the sender after each reply (issues 63, 68). In `Tool` the firmware reads no line, yet moves (mode 3);
the ran touch-offs completed, but two runs under load (criterion 7) are the first proof that the `P` ticks of a touch-off inside
`Tool` are deterministic. If not, the implementer stops and the lead decides (a barrier as for the probe start, `I 1`).

## Fragen

No new Frage. Frage wap6 (default A) and Frage kbxs (default A) of the specification stand; both concern Parts B and C only,
so Part A does not wait for them.
