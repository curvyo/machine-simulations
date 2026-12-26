# grblHAL tool-change sequences: the core's touch-off modes, a macro changer, scripted failures

Status: Draft
Priority: Must (customer priority list of 2026-12-14: #55)
Origin: Customer (issue #55, filed by the Curvyo lead session for its slices 7 to 9, SIM-T4/T5); everything below marked
**(Proposal)** is ours and vetoable at the demo

Issue: https://github.com/curvyo/machine-simulations/issues/55. Depends on, all Done: [anjs](../anjs-limit-home-door-estop-inputs/specification.md)
(switches, `$H`, fault kind `input`), [kthx](../kthx-test-harness-scenario-dump-faults/specification.md) (scenario, dump, faults),
[ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (`[changer]`), [n030](../n030-tool-length-sensor/specification.md)
(setter and probe rules), [a9j7](../a9j7-tool-library-editor/specification.md). ADR
[aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): real firmware or nothing.

## Goal

A connector test runs `T<n> M6` against the real grblHAL and sees what a real machine shows: the states, the moves, the
messages, the alarms. Where the issue asks for something grblHAL itself does not do, this spec says so and offers an honest
alternative instead of a stand-in that only looks like firmware.

## What grblHAL does (read from `firmware/grblhal-sim`, core `ed377fe`, simulator `63fd410`; "ran" = ran on the built simulator 2026-12-26)

Paths are under `firmware/grblhal-sim/src/grbl/` unless noted.

1. **`$341` has five values** (`settings.h:860-864`, labels `settings.c:2491`, default `config.h:1454`): 0 Normal, 1 Manual
   touch off, 2 Manual touch off @ G59.3, 3 Automatic touch off @ G59.3, 4 Ignore M6. The issue's "manual / manual+probe /
   auto-relocate / auto" is wrong for 0; the numbers 1 to 3 are right.
2. **Mode 0 has no firmware sequence at all**: `hal.tool.change` stays empty (`tool_change.c:562-564`), `gcode.c:4342-4346`
   sets `EXEC_TOOL_CHANGE`; the state is `Tool` (`report.c:1313`) until a `~` (`state_machine.c:468-485`; the `~` clears the
   pending change, `protocol.c:1043-1045`), no timeout. The `T` event comes after the `~` (`gc_tool_changed`, `state_machine.c:472-477`).
   **In the `Tool` state the firmware reads no line in any mode** until the sender sends 0xA3 (`state_machine.c:434`,
   `stream.c:195-205`, fact 4). The sender can move, probe and jog there (`settings.c:2688`) only after 0xA3. Ran (architect,
   2026-12-26, `$341=0`): `$J=G91 X5` sent in `Tool` got no reply and did not move; after 0xA3 `$J=G91 Y5` got `ok` and moved;
   `~` then gave `T 2`, and the waiting X jog ran after it. A sender that sends only `~` (all of this repo today) works as before.
3. **Modes 1 to 3 are the core's own handler** (`tool_change.c:426-546`) and need all of X, Y, Z homed for 2 and 3, Z for 1
   (`:455-458`; ran: `$341=3`, `T2 M6` unhomed gives `error:46`). It stops spindle and coolant (`:471-472`), rapids Z to
   the home position (`:505`, the retract height; with `$346` bit 1 via G30 `:497-526`); **only mode 2** then goes to G59.3
   (XY at the home Z, then Z down to the G59.3 Z, `go_toolsetter` `:184-210`, called `:529-532`); then it enters `Tool`.
   Mode 3 goes to G59.3 only after the `~` (fact 6). Ran (architect): `$341=2` stands at the G59.3 X, Y, Z in `Tool`; `$341=3`
   and `$341=1` stand at the old X, Y with Z at its home. **It has no magazine: no drop, no pick, no slots.** The only moves are
   retract, touch-off and return. A `T<n> M6` with the tool already current does nothing (`gcode.c:4318`, `:431`).
4. **The sender must send 0xA3 (`CMD_TOOL_ACK`, `grbl.h:157`) before `~` in modes 1 to 3** (`stream.c:175-183`, `tool_change.c:405-411`):
   only then `~` is the handler's. Mode 0 needs only `~` to end the change. Nothing in this repo sends 0xA3 today.
   **Without 0xA3, `~` ends the change in modes 1 to 3 as in mode 0** (it goes the normal way and clears the pending change,
   `protocol.c:1043-1045`): ran (architect, `$341=3`): `~` alone gave `<Idle|...|T:2>` and `T 2` at once, no move to the setter,
   `TLO` unchanged, and the next line moved from the retract position. The touch-off is skipped, not refused.
5. **Mode 1 and 2**: `~` (after 0xA3) before a probe prints `[MSG:Warning: Perform a probe with $TPW first!]` (ran; the text
   has the `Warning: ` prefix of its message type, `tool_change.c:216-219, 362-370`, `messages.c:47`, `report.c:250-253`) and the
   state stays `Tool`; `$TPW` probes down `$342` from where the tool stands (`:591-659`, modes 1 and 2 only; ran in mode 2:
   two `[PRB:...:1]` lines, then `[MSG:Press cycle start to continue.]`; mode 1 says `Remove any touch plate and press cycle
   start to continue.`, `:653-655`, `messages.c:45`); then `~` returns (`:253-266`, `restore` `:125-167`, ran: `[MSG:]`, `T 2`).
   A `$TPW` that touches nothing is no alarm (`probe_is_no_error`, `:615`): ran, `[PRB:...:0]`, `[MSG:Probe failed, try again.]`,
   `error:47`, the state stays `Tool`.
6. **Mode 3** on `~` (`:279-353`): XY to G59.3 at the home Z, Z rapid to G59.3 Z (G59.3 is a machine position the sender stores
   with **`G10 L2 P9`**; `P8` is G59.2, ran), probe down at most `$342` mm at `$344`, pull off 2 mm at `$345`, probe again at
   `$343` (the search is clamped to the travel after homing, `:268-275`); the first change sets the reference (`[MSG:Reference tool
   length offset established]`, `$#` `[TLR:<z>]`, `:335-339`), later ones set the tool length offset (`:341`); then it returns
   (Z to home, XY back, Z to the old Z plus the offset, `:125-167`) and starts the program. The `T` event comes last, after the
   return (`:344-351`, `state_machine.c:472-477`). Ran (architect, setter pad at Z -60, G59.3 at X50 Y50 Z-40): `[PRB:50.000,50.000,-60.000:1]`,
   run-on to -60.6, pull-off to -58, `[PRB:50.000,50.000,-60.000:1]`, the message, return to X100 Y100 Z-10, `<Idle|...|T:2>`;
   `?` said `Tool` through the whole touch-off and return, then `Idle`. The event file had `P 1`, `P 0`, `P 1`, `P 0`, then `T 2`.
7. **Probe failures are the firmware's alarms**: the probe is closed at the start gives `ALARM:4` (`motion_control.c:1044-1046`), no
   contact within `$342` gives `ALARM:5` (`:1082`); in mode 3 the sequence ends there without a return and without `T`
   (`tool_change.c:315-351`). A probe "not connected" is also `ALARM:4`; the simulator's probe is always connected (the patched
   `src/driver.c:1780`). Ran (architect): G59.3 Z below the pad gives `ALARM:4` once the machine stands at G59.3 (`Pn:P`, `A 4`,
   no `T`); `$342=10` with the pad out of reach gives `ALARM:5` and `[PRB:50.000,50.000,-50.000:0]` at the search end.
   **Recovery (ran):** after such an alarm `$X` alone leaves the firmware so that the next `T2 M6`, 0xA3, `~` ends at once with
   `T 2` and no touch-off, and the next `G0 Z-10` also moved X and Y from the setter back to the X, Y of the `M6` (the parser's
   position was not synchronised); a soft reset (0x18) before `$X` gives the whole sequence again on the next `T2 M6`. These
   are the firmware's own behaviour and are reported, not corrected.
8. **A magazine sequence exists only as a macro or a plugin.** With a file `tc.macro` on the mounted file system `M6` runs it
   (`sdcard/macros.c:224-239, 284-301`; `gcode.c:4334-4340`; `M61 Q#<_selected_tool>` inside it makes the `T` event), as real
   grblHAL machines with SD cards do. The simulator mounts a host directory with `-d <dir>` (`src/main.c:231-236, 354-355`;
   `fs_stream.c:967` starts the macro plugin) and the build has NGC expressions (`scripts/build_grblhal.sh:56`). Ran: with
   `tc.macro` in that directory `$I` shows `ATC=1` (`report.c:1088`), `T2 M6` runs the macro (moves, then `T 2`), `$341=1` is
   `error:53` (`settings.c:1324`), the `Tool` state never appears (nothing sets `EXEC_TOOL_CHANGE`). A hardware ATC plugin
   (`plugins_init.h:216-219`) is not in the simulator tree. Ran: a macro whose `G38.2` finds nothing gives `ALARM:5`, `[PRB:x,y,z:0]`,
   `[MSG:Warning: error 9 in macro P99.macro]`, `error:9` (`macros.c:110-124`). The macro is not run for the tool already
   current, nor for `T0` unless a macro option says so (`macros.c:224-229`); the firmware learns the new tool only from the
   macro's own `M61` (without it no `T` event comes, `gcode.c:4337, 4349`).
9. **No sensor inputs**: the driver registers no aux ports (`src/driver.c` has no `ioports_add`); ran: `M62` and `M66` give
   `error:20`. The firmware therefore **cannot know** an empty slot or a tool that did not release: a real machine without sensors
   does not notice either, and with sensors a macro would read them with `M66`.
10. **Tap and probe model**: the probe level depends on the tool number of the last `T` event (`firmware-patches/grblhal-sim-event-tap.patch:1294`,
    `:801-807`). In modes 1 to 3 the touch-off runs before that event, so the model would measure the new tool with the old
    tool's gauge length. In a macro the `M61` before the probe puts the tool in place. The tool being changed to is known
    before the handler runs: `gc_state.tool_pending` (set by the `T` word, `gcode.c:4240-4242`) and `grbl.on_tool_selected`
    (`core_handlers.h:279`, called `gcode.c:4320-4324` before `hal.tool.change`, a plain handler pointer the tap can chain
    like `on_tool_changed`).

## Users

The Curvyo connector's tests first (slices 7 to 9: the Operations tab explains the change step by step and compares "reported"
with "confirmed" state), then a maker who wants to watch an automatic change in the 3D view.

## Parts (each is a demo; build in this order)

- **Part A: the core's touch-off modes 1 to 3.** Demo: a router with switches and a setter is homed (`$H`), `$341=3`, `T2 M6`: `?`
  shows `Tool`, the sender sends 0xA3 and `~`, the machine rises, goes to the setter, probes twice, sets the tool length offset
  (`$#` shows `TLO`), returns, `T 2` is in the event file. The same with the setter forced closed (`ALARM:4`) and forced open
  (`ALARM:5`) by the fault script. Smallest, no macros.
- **Part B: a macro changer against the magazine.** Demo: `atc-router`, `T2 M6`: the machine drops T1 at slot 1, picks T2 at
  slot 2, probes the setter, sets the offset, returns; the 3D view and the event file show these moves and the dump says the tool
  in the spindle and the slot occupancy. Needs Frage wap6.
- **Part C (only if Frage kbxs says B): sensor inputs.** Demo: a macro reads "slot has tool" with `M66`; a scripted empty slot
  makes it stop with the macro's own message.

## Scope

In, Part A:
- Setup of G59.3 **(Proposal)**: `[tool_setter]` gets `touch_off_z` (machine mm, `travel_min` to `travel_max` of Z, default `travel_max`).
  When the effective settings have `$341` 2 or 3 the harness sends `G10 L2 P9 X<x> Y<y> Z<touch_off_z>` of the setter after the
  scenario's settings (`machsim-ctl run`, `machsim-server`, the job's start lines of hzak), answered `ok` like every setup line.
  The numbers are machine-file coordinates; they are the firmware's `MPos` only when its homing settings match the file (ADR f8dh
  decision 2), as in the example files.
- The built-in senders (`machsim-ctl run --gcode`, the server's live sender) send 0xA3 then `~` at a `Tool` state when the effective
  `$341` is 3, and only `~` otherwise (as today). With `$341` 1 or 2 they would wait forever (the firmware needs a `$TPW` from the
  sender), so `machsim-ctl run --gcode` and a live Start refuse them in one line **(Proposal)**; a test or connector sender drives them over TCP.
- The tap uses the tool being changed to for the probe rules from entering `Tool` until the `T` event, in modes 1 to 3 only (fact 10),
  and writes it as an event so the core's own probe check uses it too. Recordings without a tool change, and every mode 0 run, do not change.
- In modes 1 to 3 the tap writes the firmware's states from entering `Tool` until it is idle again (as it does after homing), so the
  dump's `states` shows the change; mode 0 runs do not change.
- Fault kind `input` gets `pin = "probe"` **(Proposal)**: `level = "on"` the probe input is closed, `"off"` open, whatever the
  rules say, `"auto"` back to the rules; the other keys and triggers as for the other pins (effect `firmware`; `Pn:P` shows it).
- Dump key `messages` (new keys keep `format_version` 1; left out when empty, like `states`): `{ time_ns, text }` per `[MSG:...]` line
  the firmware printed, in order, `text` without `[MSG:` and `]` (an empty `[MSG:]` is an empty text). Today the dump has no firmware
  messages; these are the "step names" the firmware really has (facts 5, 6, 8). The time is that of the tap event before the line (as
  for alarms and states): exact for a message printed while the machine stands (every message of Part A); a `(msg, ...)` of a moving
  program may be stamped a few steps late, so two runs compare its text and order.
- `docs/guides/testing-a-sender.md` and `docs/config-formats.md`: the 0xA3 rule, the five modes, the new key, the new pin, the new
  dump key; the "Known limits" sentence "modes 1..3 need homing and are not supported" goes.
- Example files: `config/machines/limits-setter-router.toml` (`limits-router` plus a setter) and `tests/fixtures/scenarios/tool-change-*.toml`.

In, Part B:
- `[changer]` gets `macro = "<name>"` **(Proposal)**, a folder `<config>/macros/<name>/` that holds `tc.macro` (magazine machines
  only). The harness copies the folder into the run's fresh directory and starts the firmware with `-d` on it; the file is
  G-code, its slot positions are the machine file's `rack_x + (slot-1)*pitch`, `rack_y`, `rack_z` (written into the macro once; Frage wap6).
- With a macro the harness sends no `$341` line (the firmware refuses it, fact 8): the server's `$341=0` and the job's `$341=0`
  (`machsim-core/src/job.rs:450`) are left out, and a scenario that sets `$341` for such a machine is an error with file and line.
- `change_time_s` keeps its ed3f meaning (the stand-still after the `T` event); the macro's moves take their own simulated time, so the
  shipped `atc-router` sets it to 0 and says why **(Proposal)**. Example: `atc-router` gets the switches and a setter, `config/macros/atc-router/tc.macro`.
- Dump key `changer` **(Proposal)**: `{ in_spindle, slots: [{ slot, tool, present }] }`, derived from the machine file and the `T` events
  (the tool in the spindle leaves its slot empty); the dump says `"source": "model"`: it is not firmware state.

Out:
- Any pick or drop from the core's handler (it has none), a changer that is not a macro, a protocol or state the firmware did not
  produce (aafb), LinuxCNC/FluidNC/g2core (the new keys and pin are refused there in one line, as for switches).
- `$346` G30 option and `$TPW` jogging as scripted features (a test can send them; the firmware does them).
- Slot-empty and tool-not-released as firmware events unless Part C is built. Random-access ATC options (`$675`).

## Failures from the issue, honestly

| Issue | Firmware's own? | What the connector sees | How it is scripted |
|---|---|---|---|
| setter already closed | yes, `ALARM:4` | `ALARM:4`, state `Alarm` | `input` pin `probe` `on` at a `line` before `T<n> M6`; Parts A and B |
| setter not hit | yes, `ALARM:5` | `ALARM:5`, `[PRB:..:0]`; in a macro also `[MSG:Warning: error 9 in macro P99.macro]` and `error:9` | pin `probe` `off`; Parts A and B |
| stays in `Tool` | yes, no timeout | `?` says `Tool` until `~` (modes 0 to 3); a `~` without 0xA3 in modes 1 to 3 ends it without touch-off (fact 4) | the sender does not answer; nothing to script. Macro mode never shows `Tool` |
| slot empty, tool not released | **no** (fact 9) | nothing: the machine goes on | not scriptable as firmware. Alternatives: A) only an injected `error` at the `M6` line (kthx, effect `injected`, the dump says so), B) Part C |

## Acceptance criteria

Real-simulator tests are `#[ignore]` (nightly) and name the criterion. The default suite runs on recorded transcripts and event
files of the real firmware (as anjs and yq50 criterion 11), recorded by the documented command; no test in it invents a reply.
Texts marked "verify" are read from the firmware first and the criterion records what it says. "Two runs" are two runs of the
test, one under load: the `alarms`, `states`, `inputs`, `messages` and `faults` of the dump, the `T` and `A` lines, the number of
steps and the end position are equal; the fault point's `time_ns` is equal.

Part A
1. Given `limits-setter-router`, settings of `limits-home.toml` plus `$341=3`, `$H` then `T2 M6`, then `?` says `Tool` with Z at its home
   and X, Y where they were; given then `~` without 0xA3, the firmware ends the change at once (fact 4, ran): `T 2` follows, `?` says
   `Idle`, no step goes toward the setter, `$#` `TLO` and `TLR` are unchanged.
2. Given the same and a sender that sends 0xA3 then `~`, then the firmware's moves are Z to its home position (at the `M6`), XY to the setter, Z down
   to the G59.3 Z, the probe, the pull-off, the second probe, the return (positions from the dump's steps; Z at the retract height before XY moves); the
   dump's `states` has `tool` from the `M6` through the return, then `idle`; the event file has `T 2` after the return and no `T` before; `$#` shows `[PRB:..:1]` with the setter's X, Y.
3. Given criterion 2 for the first change, then the dump's `messages` has `Reference tool length offset established` and `$#` `TLO` 0 and `[TLR:` the probe Z; given
   a second change `T1 M6` with T1 40 mm longer than T2 (`gauge_length`), then `TLO` is the difference of the two probe heights within one step.
4. Given `T2 M6` with the gauge lengths of `probe-tools` and no mount by the sender, then the second probe stops at the NEW tool's height
   (fact 10); with the tap unchanged the same run is wrong by the gauge difference (the test fails on the old tap).
5. Given the unhomed machine, `T2 M6` is `error:46`, nothing moves. Given `$341=0`, `$341=4`, every recorded run of today: the
   recorded events replay to the same dumps byte for byte and a new run of the same program gives the same events (besides the new
   message lines of `[MSG:]` the firmware printed); given `$341=0` and only `~`, the change behaves as before (yq50, hzak criteria);
   given `$341=0`, 0xA3, a `$J=` jog in `Tool` and `~`, the jog moves the machine and `T 2` follows (fact 2; new, no test guards it today).
6. Given `$341=1` and `$341=2`: `~` after 0xA3 without `$TPW` gives `Warning: Perform a probe with $TPW first!` in `messages` and the state
   stays `Tool`; after `$TPW` the message `Press cycle start to continue.` (mode 2) or `Remove any touch plate and press cycle start to
   continue.` (mode 1), then `~`, the machine returns and `T 2` follows. Mode 2 stands at the G59.3 position from the `M6` on (ran).
   `machsim-ctl run --gcode` with `$341=1` or `2` is refused with one line and starts nothing.
7. Given `input` `probe` `on` at the line before `T2 M6` (mode 3), then the dump has `alarms` `[{ code: 4 }]`, `faults[0].fired`, `effect` `firmware`,
   state `Alarm`, no `T` event, and `?` shows `Pn:P`; given `off` and the setter in reach, `alarms` `[{ code: 5 }]` after the whole probe travel
   (`$342`) and `$#` shows `[PRB:..:0]`. Two runs.
8. Given `probe` `on`, then a second fault `probe` `auto`, a soft reset (0x18) and `$X`, the next `T2 M6` succeeds as criterion 2; given
   `$X` without the soft reset, the next `T2 M6` with 0xA3 and `~` ends with `T 2` and no touch-off (fact 7, ran: the firmware's own
   behaviour, recorded, not corrected). Given `pin = "probe"` with `duration` or on another controller: loading fails with file and line.
   Given `probe` `off` triggered by a position box around the setter's X, Y above the G59.3 Z, the change of criterion 2 ends in `ALARM:5`
   at the search end (one step of the one `M6` line scripted by position).
9. Given `$341=3` and a `[tool_setter]` with `touch_off_z`, then a setup line `G10 L2 P9 X.. Y.. Z..` is sent before the program and `$#` shows `[G59.3:` with those numbers;
   without mode 3 or 2 no such line is sent.

Part B
10. Given `atc-router` (macro, `change_time_s = 0`), `$I` has `ATC=1`; `$341=0` would be `error:53` and the harness sends none; a scenario that sets `$341` fails at load.
11. Given `T2 M6` with T1 in the spindle, then the event stream shows the macro's moves in order: to slot 1's X, Y, Z (within 0.02 mm of the file's rack), up,
   to slot 2, down, up, to the setter, probe; `T 2` after the pick; the dump's `tool` is 2, `states` has no `tool`; no `Tool` is ever in `?`.
12. Given the `ToolChange` and `Tool` messages of the stream for criterion 11, then the 3D scene shows the tool at slot 1 and 2 positions (ed3f criterion 25/26 unchanged, the
   rack drawn from the same file).
13. Given the dump after criterion 11: `changer` is `{ in_spindle: 2, slots: [{slot 1, tool 1, present true}, {slot 2, tool 2, present false}, ...], source: "model" }`.
14. Given `probe` `on` / `off` before `T2 M6` in macro mode, then `ALARM:4` / `ALARM:5`; for `off` also `[MSG:Warning: error 9 in macro P99.macro]` and `error:9` in `messages` and on the wire, and the machine
   stands at the setter's search end; two runs.
15. Given a hand-edited macro with a `(msg, drop T1)` line, then `messages` has `drop T1` at the time of the line, between the moves around it.
16. Given a macro folder without `tc.macro`, or `macro` on a manual machine: loading fails with file and line.

Docs, both parts
17. `docs/config-formats.md` documents `touch_off_z`, `macro`, pin `probe`, `messages`, `changer`; a docs-only check (`scripts/check_docs.py`) passes; the testing guide lists the order 0xA3 then `~`.

## Fragen

**Frage wap6 (MACRO)**: Who writes the automatic sequence (fact 8)? A: a hand-written `tc.macro` per machine in
`config/macros/<name>/`, named by `[changer] macro`; the maker can read and change it, as on a real grblHAL machine; slot positions
stand in the macro and in the machine file (recommended: the file is what the firmware really runs, and no code of ours decides
what a changer does). B: generate `tc.macro` from `[changer]` (one place for slot positions, but our code then writes the changer's
sequence). C: no macro: Part B is dropped, only Part A is built, the issue's drop and pick are not done. Default: A.

**Frage kbxs (SENSORS)**: The firmware cannot know an empty slot or a tool that did not release (fact 9). A: do not build it; the
connector tests those two with an injected `error` at the `M6` line or not at all (recommended: nothing a real sensorless machine does
is hidden; build when a real ATC with sensors is the target). B: Part C: aux inputs in the simulator driver (a patch of `src/driver.c`
through `ioports_add`), `input` pins `aux<n>`, and a macro that reads them with `M66`; the firmware then raises what the macro says
(its message or error), the machine stands. Default: A.

## Links

Issue #55; Curvyo spec `3q0n-machine-setup-and-jog` (SIM-T4, SIM-T5); specs anjs, kthx, ed3f, n030, a9j7, yq50; ADR aafb.
