# ADRs for "grblHAL tool-change sequences" (issue #55)

Architect, 2026-12-26, revised the same day after an independent critique. Every firmware fact was read in
`firmware/grblhal-sim` (core `ed377fe`, simulator `63fd410`) and, where it says "ran", run on the built, patched simulator over
TCP (replies quoted in the specification's facts 2 to 11). No new ADR file: every decision extends an existing ADR inside its
own decision and is reversible in one PR.

## ADRs this spec depends on or extends

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): real firmware or nothing. The sequence is the
  firmware's (the core's handler, or a `tc.macro` the firmware's macro plugin runs); our code adds no step, state or message.
  Dated note added: a `tc.macro` and the parameters it reads are machine configuration the firmware executes, like `$` settings.
- [neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md): the probe rules (B) stay; this spec changes only which
  tool they use during a touch-off of modes 1 to 3 (D3). Dated note added.
- [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md): the `input` action and the pipe command of decisions 3
  and 6 gain the pin `probe` (D4); state lines (decision 5, `R`) gain one more stretch (D5).
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): fault kinds, effects, dump `format_version` 1 rules. One new
  pin, no new kind (D4); two dump keys under decision 7's "new fields keep the version" (D5, D8). Dated note added.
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
`-d`, its positions from setup-line parameters (Frage wap6 default D). Rejected: moves computed by our code (emulation, aafb);
`tc.macro` generated from `[changer]` (our code would decide what a changer does; wap6 B); a hardware ATC plugin (not in the
simulator tree; writing one is C code of ours inside the firmware).

**D2. 0xA3 in the built-in senders.** `machsim-ctl run --gcode` and the server's live sender send 0xA3 then `~` at `Tool` only
when the effective `$341` is 3; otherwise only `~`, byte for byte as today. With `$341` 1 or 2 they refuse to start (one line):
the firmware waits for a `$TPW` our senders never send. Rejected: always 0xA3 (works in mode 0, ran, but changes the sender
bytes every kthx/yq50 transcript test compares); `$TPW` in our sender (our code would decide a manual touch-off).

**D3. The tool the probe model uses: the firmware's `on_probe_toolsetter` hook.** The tap installs `grbl.on_probe_toolsetter`
(the simulator has none, spec fact 10) and returns `false`, so the firmware's `probing_toolsetter` stays as without a handler.
A call without a tool (a G38 outside `Tool`) is ignored. A call with `on` keeps its tool (the tool being changed to) and applies it
in the tap's existing `onProbeStart`, after the probe cycle's own synchronise: the machine stands there, so the tick is the same
in every run (mode 2's first call comes while the retract still runs). The end call (`on` false, the firmware's current tool:
the new one after a return, the old one after an alarm or a reset) applies at once. Applying writes `<tick> U <tool>` when the
tool differs; the core parses it as `FirmwareEvent::Mounted` (rebased like `M`) and `probe::transitions` uses the latest
`Mounted` or `ToolChanged`, so the n030 cross-check holds. The dump's `tool` and the cut stay on `T`. Mode 0 and macros never
call the hook with a tool: nothing changes there. A tool switched only at the probe start gives the same visible result as a
real machine whose new, longer tool hits the pad during the rapid: `ALARM:4` at the probe start. Rejected: entering `Tool`
(needs `gc_state.tool_pending` or `on_tool_selected`, internal state; no signal when a change fails, so the tool after an alarm
would be a rule of ours; in mode 2 the tool would switch before the machine stands); applying at the hook call's own moment
(host-dependent tick while queued moves run); changing the firmware's `T` timing (not ours).

**D4. Per-step failures with the existing fault kinds.** Pin `probe` of kind `input` (effect `firmware`), levels `on`, `off`,
`auto`: the tap's probe level is forced, or back to the rules. Triggers as today: `line` (before `T<n> M6`), `time`, and `position`
(a box at the setter scripts one step of the one `M6` line). Pipe command `input probe <on|off|auto> [<n>]`; a forced change
writes `P` and arms the probe barrier as a rule change does; the press does not wait for an interrupt (the probe has none).
`duration` is refused for `probe` (its "opposite level" would be ambiguous). Slot empty and tool not released: an injected
`error` at the `M6` line or nothing (Frage kbxs default A). Rejected: a new kind `probe` (a copy of `input`'s machinery); a
`toolchange` kind that drops or skips steps (emulation); moving the setter per scenario (cannot say "stuck closed").

**D5. What the tap reports.** `U <tool>` (D3); `W <text>` per `[MSG:...]` line, the text between `[MSG:` and `]`, caught where
`sim_socket_out` already counts reply lines, at the tick of the event before it (only to keep the file in order). `G` is taken
(`0 G <n> <text>`, the program block, `parse.rs:11`). States: in modes 1 to 3 the `R` lines run from entering `Tool` until idle.
The dump's `messages` holds texts only, no time: criteria compare text and order. Rejected: a time per message (exact only
for messages while the machine stands); stamping a `(msg, ...)` at the stepper's enqueue (`stepper.c:531`; exact for a moving
block, but a feedback message of the grbl thread has no step-layer moment and no criterion needs it); the broker stamping wire
lines (host time); a hook in `report_message` (a core patch for what the driver already sees).

**D6. Old readers and old recordings.** Earlier tags came the same way: `F` only in runs with fault points, `N`, `H`, `O` only
with switches, `R` only in stretches or with inputs header 4 ("none of the recordings of runs without switches may change",
patch `:919-920`); each time old files parse as before (`parse.rs:1-12`). Here: `U` comes only from the hook, i.e. only in a
touch-off of modes 1 to 3, which no recording has (the harness sends `$341=0`); `W` is written only while the firmware's
`settings.tool_change.mode` is 1 to 3 or it reports an ATC (macro), evaluated per line, so every existing recording and every
new run of an old program write the same bytes. No header and no tap flag: the event file has never had a header (adding one
changes every recording), and the inputs headers are cumulative (5 would imply 4's scripted waiting). An older build reading a
new file fails at that line with "unknown event tag" (`parse.rs:329`), never misreads it; event files are made and read by the
same build (also the server's `--events` recordings). Other formats: inputs file unchanged (pin table grows by `probe`; header 4
for an `input` fault); machine file `touch_off_z`, `macro`; scenario pin `probe`, level `auto`; dump `messages`, `changer`; stream
no change (Part B's moves use the existing `Step`/`ToolChange` messages).

**D7. Setup lines.** `G10 L2 P9` (G59.3; `P8` is G59.2, ran) from the setter's X, Y and the required `touch_off_z`, after the
scenario's settings, when the effective `$341` is 2 or 3; a missing `touch_off_z` is a load error (no default: `travel_max`
drives `limits-router`'s Z into its switch). Part B: the `#<_tc_...>` and `#<1000+tool>` lines (spec fact 11), after the
settings. With a `macro`, no `$341` line (`error:53`): the server's and the job's `$341=0` (`machsim-core/src/job.rs:454`) are
left out and a scenario `$341` is a load error.

**D8. Slot occupancy and the tool in the spindle (Part B).** Dump `changer` is the slot model ed3f already has
(`machsim-core/src/changer.rs`, `Changer::with_slots`, the 3D scene's occupancy, ed3f criterion 10) evaluated at the end of the
run from the machine file and the `T` events, marked `"source": "model"`. The scene likewise changes occupancy only at `T`
(spec criterion 21). Rejected: reading the macro's parameters (its business); inferring drops and picks from positions near a
slot (a guess that looks like firmware state).

**D9. A magazine without a macro.** `$341` 1 to 3 on it is a load error; it keeps ed3f's mode 0 with `change_time_s`.
Rejected: letting the core's handler touch off on a drawn magazine (a machine that changes tools without drop or pick).

**D10. Out.** Our own changer logic, G30 tool change (`$346` bit 1) and `$TPW` as scripted features, mode 0 probe-tool switch,
sensor inputs (Part C, only with kbxs B: a patch of `src/driver.c` registering aux ports, its own dated note here), other
controllers (the new keys and pin are refused there in one line).

## Build order (the specification's slices; each merges alone)

1. **A-i:** the determinism measurement first (spec criterion 1, fallback there); then the hook and `U`, the `R` stretch, the core
   parser and `transitions`, `touch_off_z` and `G10 L2 P9`, D2, D9, `limits-setter-router`, the guide section. Recorded fixtures by
   the documented command.
2. **A-ii:** pin `probe`, its pipe command and forced level, the alarm and recovery criteria.
3. **A-iii:** `W`, dump `messages`, modes 1 and 2 with a test sender.
4. **B:** `macro`, `-d` with a copy in the run directory, D7's lines, dump `changer`, the `atc-router` macro. 5. **C** only with kbxs B.

## Guards that must stay green (run them, do not rewrite them)

- Manual change, `$341=0`, only `~`: `machsim-ctl/tests/acceptance_yq50.rs` c17; `machsim-firmware-io/tests/all/{pty,rebase,live}.rs`
  c17 / c16_c17; `machsim-server/tests/all/hold_hzak.rs` c32 to c36; `machsim-firmware-io/src/sender.rs` unit tests (`a_firmware_that_holds_gets_its_tilde`);
  `machsim-server/tests/all/acceptance_ed3f.rs` c9, c10, c13; `machsim-firmware-io/tests/all/ports_2vw2.rs` c9_c11; `machsim-core/tests/all/live_setup_hzak.rs`.
- Hold and jog: `machsim-ctl/tests/acceptance_anjs_b_tester.rs` c20; `machsim-ctl/tests/edges_anjs_b_tester.rs` (jog). No test
  jogs in `Tool` today: spec criterion 11 adds one.
- Probe and tap (the hook is installed in every grblHAL run): `machsim-core/tests/all/tool_length_n030.rs` c13;
  `machsim-ctl/tests/acceptance_n030.rs` live_c09, live_c12 (same `P` ticks), live_c15 (rules at most 10 % CPU);
  `acceptance_anjs_b_tester.rs` c24 (at most 5 % CPU); determinism `acceptance_kthx.rs` c10, c11, `acceptance_anjs.rs` c6,
  `acceptance_anjs_b_tester.rs` c17, `acceptance_yq50.rs` c10, c14, c15. None of their recordings may change (D6).

## Notes

**2026-12-26, lead-proposal (Proposal), review of part A-i.**
- The stretch of the tap (spec scope "from entering `Tool` until idle") hides only the firmware's passes through idle and run.
  A state the firmware really enters inside it, `Alarm` or `EStop`, ends the stretch and is written (`R alarm`), as on `main`
  (ADR aafb: the file shows what the firmware did). A tool the hook announced for a touch-off that never ran is dropped at the
  next `T` event (`onToolChanged`), so it cannot reach a later probe.
- Criterion 4 needs a setup in which one `touch_off_z` serves both tools: above the contact of the longest tool and with `$342`
  reaching the contact of the shortest (the test uses `touch_off_z = -15`, `$342=60`; the shipped example's -40 is below a 72.5 mm
  tool's contact, `ALARM:4`). The spec text stands; `docs/config-formats.md` already says it. Lead-proposal (2026-12-26): criterion 4
  is verified on that modified copy of `limits-setter-router`, not on the shipped example (its numbers cannot serve the plan's tools).
- A feed hold during the touch-off is final until a soft reset (firmware: cycle start is trapped for the handler after 0xA3).
  Not in the spec; characterised in `edges_zr2q_a1_tester` e05 and the testing guide. Not corrected. The tap writes the hold
  (and a door) inside the stretch as `R hold` / `R door`, and `R tool` when the firmware returns to `Tool` after one; e05 asserts it.
- The server refuses `$341` 2 and 3 without setter or `touch_off_z`, and a magazine without macro, when the setup loads, naming
  `<scenario>:<line>:<column>` (or `--setup <line>`) and the machine; a later `Configure` is still refused at `Start` with the
  one-line text (a request carries no positions).

**2026-12-27, accepted by the lead (Proposal), review of part A-ii.**
- Criterion 14, characterisation: the spec text said that after `$X` without a soft reset the next `G0 Z-10` also moves X, Y back to
  those of the `M6` (fact 7). The firmware moves Z only: X, Y stay at the setter (250, 150 on `limits-setter-router`), where the
  failed change left them. The firmware's answer stands and `edges_zr2q_a2_tester` e10 asserts it; the spec text is corrected.
  The change itself still ends with `T 2` and no touch-off, as written.
- Criterion 13, `?`: the firmware's `?` in `Alarm` has no `T:` field (`<Alarm|MPos:..|Pn:P|Ov:..>`), so "`?` `T:` stays 1" could
  not be read there; the spec text is corrected. The tool is what `tool` of the dump says (1);
  `acceptance_zr2q_a2_tester` c13 asserts that and that `?` never says
  `T:2`. The order `U 2`, `R alarm`, `A 4`, `U 1` and no `T 2` hold as written.
- The tap's rest rule changes for a tool change: the machine counts as not at rest from the sender's cycle start until the hook's
  end call (`CYCLE_START_PASSES` in `mcu.c`), because a `line` fault behind `T1 M6` otherwise fell into the pending touch-off. This
  amends the rest rule of ADR f8dh for faults. Line triggers count from a soft reset again but fire once (plan.md, deviations 2, 5).
- The forced probe level (`probe_force`) now reaches the firmware also on a machine without contact rules (setter or touch plate):
  `probeGetState` reads the level when `probe_rule_count || probe_force`. Test: e13.

**2026-12-27, lead-proposal (Proposal), build notes of part A-iii.**
- D5 caught `W` "where `sim_socket_out` already counts reply lines". The simulator then cut a wire line into pieces of 127 bytes there,
  so a message of more than 127 bytes was not one whole line at that place. Since the fix of issue 127 it writes a line whole up to
  1023 bytes (a message is at most about 250); the test hook `MACHSIM_TAP_WIRE_CUT=127` brings the old cut back and `c16` sets it, so
  the rule below stays checked. The tap reads the wire byte by byte instead
  (`sim_tap_wire_byte`, called first in `sim_socket_out`, before the bytes are written) and writes the `W` line when the line end
  arrives: still before the sender can read the message, in wire order, and independent of how the simulator cuts the line. A wire
  line is a message when it starts with `[MSG:`, ends with `]` and ends at its line end; a message cut off by a soft reset is none
  (the firmware did not do this in 60 of 60 tries, the case is checked with the tap's own code in `tests/support/tap_wire_check.py`).
- Untrusted text (D5): the text is cut at 200 bytes (`MESSAGE_MAX_BYTES`, never inside a character, no marker; the longest a
  `(msg, ...)` line can carry is about 250), and every byte that is not text (control bytes, a byte that is not UTF-8, C1 controls,
  U+2028, U+2029) is written as U+FFFD, so the tap's file is always valid UTF-8 and no text can end or forge an event line. The core
  refuses a `W` line over 200 bytes or with a control character and reads bytes that are not UTF-8 as U+FFFD.
- `FirmwareEvent::Message { at, text }` carries a `String`, so `FirmwareEvent` is no longer `Copy`. The three places that copied it
  clone it now; three existing tests (`.copied()` to `.cloned()`) and one exhaustive `match` in a test (a `W` arm) were adapted,
  nothing else in them changed.
- Stream and app (D6): they do not need the message. The stream's messages carry positions, tools, probe levels and warnings; no
  criterion and no UX note asks the app to show a firmware message, and the A-iii demos are the dump and the event file. The stream
  `format_version` stays 18; the server plays a recording with `W` lines (`--events`, tested) and follows a live file with them; the
  rebase tool keeps the text byte for byte. Old recordings parse as before (`tool-change-probe-*` were not re-recorded for that reason; issue 136 recorded them again, and the proof that an old file parses is now `tool-length`, a run without a touch-off mode).
- Read from the firmware (this build): `(msg,)` with no text prints nothing, so the empty `[MSG:]` messages of a run are the firmware's
  own (the end of `$H`, the end of a manual change); `(msg,  text  )` is `[MSG:text  ]` (the leading spaces go, the trailing stay).
  After a `$TPW` that found nothing the firmware does not sync its planner: the next jog without a Z word takes Z from before the
  probe. Both are firmware behaviour, reported, not corrected.
- The spec sentences of criteria 16 and 17 are corrected to what this build prints (the whole list of criterion 16; the final empty
  `[MSG:]` of criterion 17); no sentence of the spec disagreed otherwise.
- Lead proposal 2026-12-27 (part A-iii, criterion 16): "(or, for the cut one, none)" is a statement about the tap, not the
  reader. The simulator writes a whole `W` line or none (a message cut by a soft reset is dropped, `tests/support/tap_wire_check.py`).
  A reader of a file that ends inside a `W` line cannot tell a cut text from a whole one, so `parse_event_file_cut_short` reads
  an unterminated last `W` line as a message; the spec sentence applies to the simulator's output only. Not changed in code.
- **Issue 140 (2027-01-01): where the tap reads the wire.** `sim_tap_wire_byte` is called by the grbl thread in `serialPutC`, where the
  byte goes into the send buffer, not in `sim_socket_out` (simulator thread, when the byte has left the simulated UART about 9 byte
  slots later). The `W` line is then written in the order in which the firmware says things, relative to its own `T` and `R`
  (`W`, `T 2`, `R idle` at the end of a manual tool change); before, the host's scheduling of the two threads decided. The rule of
  one whole line per message holds as before; the hook `MACHSIM_TAP_WIRE_CUT` is removed (the cut of the wire cannot reach the tap
  now) and `c16` no longer sets it.

**2027-01-02, lead-proposal (Proposal), the first task of part B: the macro idea run once by hand on the built simulator.**
A `tc.macro` in a mounted folder (`-d`), the rack and slot parameters sent as setup lines, `M61 Q1`, then `T2 M6`, with a probe rule
file for a setter at X 520, Y 340 (test sender over TCP, the driver of the session). What the firmware did, against facts 8, 9 and 11
of the specification:
- Facts 8 and 11 hold: `$I` has `ATC=1`; the macro ran for `T2 M6` with `_current_tool` 1 and `_selected_tool` 2; the positions came from
  `#<_tc_rack_x>`, `#<_tc_pitch>` and `#<1000 + tool>`; `M61 Q<n>` before the macro's end with `G4 P0` in front put `T 2` after the last
  move (tick 3 266 150 640 against the last step before it); a `G38.2` that finds nothing gave `ALARM:5`, `[PRB:..:0]`,
  `[MSG:Warning: error 9 in macro P99.macro]` and `error:9`, with the machine at the search end; a closed probe gave `ALARM:4` the same
  way. `$341=1` is `error:53`. `Tool` never appeared.
- **Differs or was not in the spec:** (1) `T0 M6` is run now: the firmware selects tool 0 with the event `T 0`, no macro runs, and the
  current tool is 0, and the tool stays in the spindle. The macro cannot see a `T0`, so it keeps the tool it left in the spindle in `#1000` (tool 0 has no slot, so the number is free) and drops that one when `_current_tool` is 0: `T1 M6`, `T0 M6`, `T2 M6` drops T1 (review, round two; a tool set by `M61 Q` alone is not noted). (`T2 M6` with the tool already current does nothing at all, no event.)
  (2) A numbered parameter that was never set reads as 0, no error (`#1009` for a tool of no slot: the macro goes to
  `rack_x - pitch`); only a named one (`#<_tc_...>`) gives `error:2`. (3) A `(msg, ...)` is printed when the block is parsed, which is
  ahead of the moves that precede it in the planner: the `W` lines of one change come before its first step, in order
  (`drop`, `pick`, `measure`, and `return` after the probe, which synchronises), as the criteria say (order only, no time, D5).
  (4) The `L` event and the `Ln:` of the status carry the macro file's own line numbers while it runs: a program line highlighted
  in the app during a change is not the program's line. Firmware behaviour, not corrected, listed in the testing guide. (5) The
  probe model's tool stays the firmware's own until the macro's `M61`: the macro measures with the tool that leaves (fact 10: a macro never calls
  `on_probe_toolsetter`), so a library whose gauge lengths differ shows the old tool's length at the setter; the shipped library has
  gauge length 0. (6) `$#` shows the probe in `[PRB:`; nothing sets a tool length offset unless the macro says so (the shipped one does not).
- Geometry the shipped example needed: `rack_z = 0` is the top of the old Z travel (0), so nothing could lift a tool out of its slot;
  `atc-router` gets `travel_max = 20` for Z (the macro lifts 15 mm above `rack_z`) and a setter at X 420, Y 330, top -90. No switches
  **(Proposal)**: a home switch at the top of a Z that reaches 20 mm past the homed origin would be pressed during every change, and
  `$27` is one pull-off for all axes. Criterion 20's "up" and "down" are then moves of 15 mm at the slots.
- The shipped `atc-router` changes from `change_time_s = 8` to 0 and gains a setter and a macro, as the specification says; the
  earlier tests of the ed3f magazine (criteria 2, 10, 15, 18 of ed3f, a9j7 c34) and of the core's modes on a magazine without macro
  (criterion 8) read a copy of the old file, `tests/fixtures/config-ed3f/`. The n030 check that `atc-router` has no pads now names
  `hobby-router` only, and `switch_s9ke_c` c38 accepts `hobby-router` instead of `atc-router` on FluidNC.
- Criterion 21 needed the scene: it drew every slot's tool always; a slot now stands empty while its tool is the one in the spindle
  (`RackSlot.present`), for every magazine machine, also one without a macro.

## Fragen

No new Frage. Frage wap6 (default D) and Frage kbxs (default A) of the specification concern Parts B and C only, so Part A
does not wait for them.
