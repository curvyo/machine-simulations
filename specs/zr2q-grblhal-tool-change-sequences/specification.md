# grblHAL tool-change sequences: the core's touch-off modes, a macro changer, scripted failures

Status: Part B In progress (branch `issue-55b-macro-changer`); Part A-i Done (PR #124); Part A-ii Done (PR #125); Part A-iii Done (PR #128); Part C only with Frage kbxs B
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
   `stream.c:195-205`, fact 4); only then can the sender move, probe and jog there (`settings.c:2688`; ran, criterion 11).
3. **Modes 1 to 3 are the core's own handler** (`tool_change.c:426-546`) and need all of X, Y, Z homed for 2 and 3, Z for 1
   (`:455-458`; ran, criterion 2). It stops spindle and coolant (`:471-472`), rapids Z to
   the home position (`:505`, the retract height; with `$346` bit 1 via G30 `:497-526`); **only mode 2** then goes to G59.3
   (XY at the home Z, then Z down to the G59.3 Z, `go_toolsetter` `:184-210`, called `:529-532`); then it enters `Tool`.
   Mode 3 goes to G59.3 only after the `~` (fact 6). Ran: `$341=2` stands at the G59.3 X, Y, Z in `Tool`; `$341=3`
   and `$341=1` stand at the old X, Y with Z at its home. **It has no magazine: no drop, no pick, no slots, no step names.**
   The only moves are retract, touch-off and return. A `T<n> M6` with the tool already current does nothing (`gcode.c:4318`, `:431`).
4. **The sender must send 0xA3 (`CMD_TOOL_ACK`, `grbl.h:157`) before `~` in modes 1 to 3** (`stream.c:175-183`, `tool_change.c:405-411`):
   only then `~` is the handler's. Mode 0 needs only `~` to end the change. Nothing in this repo sends 0xA3 today.
   **Without 0xA3, `~` ends the change in modes 1 to 3 as in mode 0**, the touch-off skipped (`protocol.c:1043-1045`; ran, criterion 10).
5. **Mode 1 and 2**: `~` (after 0xA3) before a probe warns and the state stays `Tool` (`tool_change.c:216-219, 362-370`,
   `messages.c:47`, `report.c:250-253`); `$TPW` probes down `$342` from where the tool stands (`:591-659`, modes 1 and 2 only),
   then a prompt (`:653-655`, `messages.c:45`); then `~` returns (`:253-266`, `restore` `:125-167`; texts ran, criterion 17).
   A `$TPW` that touches nothing is no alarm (`probe_is_no_error`, `:615`): ran, `[PRB:...:0]`, `[MSG:Probe failed, try again.]`,
   `error:47`, the state stays `Tool`.
6. **Mode 3** on `~` (`:279-353`): XY to G59.3 at the home Z, Z rapid to G59.3 Z (G59.3 is a machine position the sender stores
   with **`G10 L2 P9`**; `P8` is G59.2, ran), probe down at most `$342` mm at `$344`, pull off 2 mm at `$345`, probe again at
   `$343` (the search is clamped to the travel after homing, `:268-275`); the first change sets the reference (`[MSG:Reference tool
   length offset established]`, `$#` `[TLR:<z>]`, `:335-339`), later ones set the tool length offset (`:341`); then it returns
   (Z to home, XY back, Z to the old Z plus the offset, `:125-167`) and starts the program. The `T` event comes last, after the
   return (`:344-351`, `state_machine.c:472-477`). Ran (pad at Z -60, G59.3 Z -40): two `[PRB:..,-60.000:1]`, `?` said `Tool`
   through touch-off and return, the event file had `P 1`, `P 0`, `P 1`, `P 0`, then `T 2`.
7. **Probe failures are the firmware's alarms**: the probe is closed at the start gives `ALARM:4` (`motion_control.c:1044-1046`), no
   contact within `$342` gives `ALARM:5` (`:1082`); in mode 3 the sequence ends there without a return and without `T`
   (`tool_change.c:315-351`). A probe "not connected" is also `ALARM:4`; the simulator's probe is always connected (the patched
   `src/driver.c:1780`). Ran: G59.3 Z below the pad gives `ALARM:4` at G59.3 (`Pn:P`, no `T`); `$342=10` with the pad out
   of reach gives `ALARM:5` and `[PRB:..:0]` at the search end.
   **Recovery (ran, criterion 14):** after such an alarm `$X` alone makes the next change skip its touch-off; a soft reset
   (0x18) before `$X` gives the whole sequence again. Firmware behaviour, reported, not corrected.
8. **A magazine sequence exists only as a macro or a plugin.** With a file `tc.macro` on the mounted file system `M6` runs it
   (`sdcard/macros.c:224-239, 284-301`; `gcode.c:4334-4340`), as real grblHAL machines with SD cards do; the firmware learns the
   new tool only from the macro's own `M61 Q#<_selected_tool>` (`gcode.c:4337, 4349`). The simulator mounts a host directory with
   `-d <dir>` (`src/main.c:231-236, 354-355`, `fs_stream.c:967`); the build has NGC expressions (`scripts/build_grblhal.sh:56`).
   Ran: `$I` shows `ATC=1` (`report.c:1088`), `$341=1` is `error:53` (`settings.c:1324`), `Tool` never appears; a `G38.2`
   finding nothing gives `ALARM:5`, `[MSG:Warning: error 9 in macro P99.macro]`, `error:9` (`macros.c:110-124`). Not run for the
   current tool, nor `T0` (`macros.c:224-229`). A hardware ATC plugin (`plugins_init.h:216-219`) is not in the simulator tree.
9. **No sensor inputs**: the driver registers no aux ports (`src/driver.c` has no `ioports_add`); ran: `M62` and `M66` give
   `error:20`. The firmware therefore **cannot know** an empty slot or a tool that did not release: a real machine without sensors
   does not notice either, and with sensors a macro would read them with `M66`.
10. **Tap and probe model**: the probe level depends on the tool of the last `T` event (`firmware-patches/grblhal-sim-event-tap.patch:1294`,
    `:801-807`). In modes 1 to 3 the touch-off runs before that event. The firmware has a hook for exactly this,
    `grbl.on_probe_toolsetter(tool, position, at_g59_3, on)` (`core_handlers.h:122`): the core's handler calls it only in modes
    1 to 3 (`tool_change.c:475`), with the tool being changed to before each touch-off (mode 2 `:197, 207`, mode 3 `:299, 311`,
    `$TPW` `:609`) and with the firmware's current tool when the change ends, also after a failure or reset (`:105`, from
    `change_completed` `:120, 260, 348`; `current_tool` is the new tool only after a completed return, `:163`). A G38 outside
    `Tool` calls it without a tool (`motion_control.c:1026-1031`); the simulator installs none (`grbllib.c:441`). The calls at
    `:197, 207, 311` come while queued moves run; a probe cycle synchronises (`motion_control.c:1007`), then calls
    `grbl.on_probe_start`, which the tap chains (patch `:1250-1258`). The tap's `busy()` counts `Tool` as standing (patch line
    1012; `grbl_settled`, line 423, waits it out): right for mode 0; in mode 3 the firmware moves in `Tool` (fact 6).
11. **A macro can take its positions from setup lines** (ran, `-d` with a test `tc.macro`): global named parameters (leading `_`,
    `ngc_params.c:828, 888`) and numbered ones above 30 (`:396`) set by plain lines (`#<_tc_rack_x>=10`, `#1001=3`, each `ok`)
    are read by the macro: `G53 G0 X[#<_tc_rack_x> + [#[1000 + #<_selected_tool>] - 1] * #<_tc_pitch>]` went to the computed X;
    the named ones survived a soft reset (0x18, `$X`, the next `T3 M6` went to the same X, Y). A parameter never set gives
    `[MSG:Warning: error 2 in macro P99.macro]`, `error:2`, the tool stays, and every later line got `error:2` until a soft
    reset. `M61` does not wait for the macro's moves: without `G4 P0` before it the `T` event came before the first move, with
    it after the last. `(msg, ...)` prints its text as written (`[MSG:drop T#<_current_tool>]`); `(print, ...)` substitutes.

## Users

The Curvyo connector's tests first (slices 7 to 9: the Operations tab explains the change step by step and compares "reported"
with "confirmed" state), then a maker who wants to watch an automatic change in the 3D view. **Step names:** in Part A the
firmware gives none, only its own messages (facts 5, 6) and states; a step list in the connector is the connector's own.
Part B's shipped macro prints one `(msg, <step>)` per step.

## Parts (each is a demo and merges alone; build in this order)

- **Part A-i: mode 3, the happy path.** Demo: `limits-setter-router`, `$H`, `$341=3`, `T2 M6` from `machsim-ctl run --gcode`:
  `?` shows `Tool`, the sender sends 0xA3 and `~`, the machine rises, probes twice at the setter, returns; `$#` shows `[TLR:`
  (then `TLO`), `T 2` is in the event file, the probe model measured the new tool. Contains `touch_off_z` and `G10 L2 P9`,
  0xA3 in the built-in senders, the pending-tool switch (`U`), the `R` lines of the `Tool` stretch; the offset is read in `$#`.
  **First task (criterion 1):** `busy()` counts `Tool` as standing (fact 10), right for mode 0, unproven for mode 3. Before
  other work, criterion 3's change runs twice with a test sender, the second under load: rebased `P` ticks, `R` and `T` lines,
  step count and end position equal. If not, `Tool` in modes 1 to 3 is treated like homing (busy while stepping or a delay
  is pending, the idle mark at the steppers' stop, `sim_tap_homing_idle`) and measured again; if still not, the implementer
  stops and the lead decides. Both runs' numbers go into `plan.md`.
- **Part A-ii: the setter fails.** Demo: the same change with pin `probe` forced closed (`ALARM:4`) and open (`ALARM:5`) by the
  fault script, the recovery, the tool the probe model uses after the failure.
- **Part A-iii: the firmware's messages, modes 1 and 2.** Demo: the dump's `messages` of a mode 3 change; a test sender drives
  `$341=1` and `2` through `$TPW` and `~`.
- **Part B: a macro changer against the magazine** (after A-ii and A-iii). Demo: `atc-router`, `T2 M6`: the machine drops T1 at
  slot 1, picks T2 at slot 2, probes the setter, returns; the event file shows these moves, `messages` the macro's step names,
  the dump the tool in the spindle and the slot occupancy. Frage wap6.
- **Part C (only if Frage kbxs says B): sensor inputs.** Demo: a macro reads "slot has tool" with `M66`; a scripted empty slot
  makes it stop with the macro's own message.

## Scope

In, Part A-i:
- `[tool_setter]` gets `touch_off_z` **(Proposal)**: machine mm, above `top_z`, at most the Z `travel_max`; **required** when
  the effective `$341` is 2 or 3 (no default: `limits-router`'s Z `travel_max` is in its limit switch). The harness then sends
  `G10 L2 P9` (criterion 6) after the scenario's settings (`machsim-ctl run`, `machsim-server`, hzak's start lines). The numbers
  are machine-file coordinates, the firmware's `MPos` when its homing settings match the file (ADR f8dh decision 2). A sender
  that sets `$341` itself gets no such line; the firmware uses its stored G59.3.
- The built-in senders (`machsim-ctl run --gcode`, the server's live sender) send 0xA3 then `~` at `Tool` when the effective
  `$341` is 3, only `~` otherwise; with 1 or 2 they refuse **(Proposal)** (the firmware waits for a `$TPW`; a test sender over TCP).
- The probe model's tool follows the firmware's `on_probe_toolsetter` hook (fact 10; adrs D3): the tap installs it, ignores
  calls without a tool, applies a call's tool at the next probe start (the machine stands there) and the end call's tool at
  once, and writes `<tick> U <tool>` when the tool changes. Mode 0 and macros never call it: nothing changes there.
- In modes 1 to 3 the tap writes the states from entering `Tool` until idle (as after homing); mode 0 runs do not change.
- A magazine machine without `macro` and a `$341` of 1 to 3 is a load error **(Proposal)**: the core's handler has no magazine (fact 3).
- `docs/guides/testing-a-sender.md`, new section "Tool changes (spec zr2q)": 0xA3 before `~` in modes 1 to 3; any line in `Tool`
  (jog, probe) only after 0xA3, every mode (fact 2); the five modes; the quirks of criteria 10, 11, 14 as characterised firmware
  behaviour; the probe model's tool. `docs/config-formats.md`: `touch_off_z`; the Known limits line on modes 1..3 goes.
- Example files: `config/machines/limits-setter-router.toml` (`limits-router` plus a setter) and `tests/fixtures/scenarios/tool-change-*.toml`.

In, Part A-ii:
- Fault kind `input` gets `pin = "probe"` **(Proposal)**: `level` `"on"` closed, `"off"` open, whatever the rules say, `"auto"`
  back to the rules; other keys and triggers as for the other pins (effect `firmware`), no `duration`.

In, Part A-iii:
- Event line `<tick> W <text>` per `[MSG:...]` line, written only while the firmware's tool change is mode 1 to 3 or an ATC macro
  (adrs D6). Dump key `messages` (new keys keep `format_version` 1; left out when empty): the texts in the firmware's order,
  without `[MSG:` and `]` (an empty `[MSG:]` is an empty text). **No time** **(Proposal)**: criteria compare text and order only;
  no stamp is exact for both a feedback message of the grbl thread and a `(msg, ...)` of a moving block (adrs D5).
- Docs: `messages`, modes 1 and 2 in the testing guide section.

In, Part B:
- `[changer]` gets `macro = "<name>"` **(Proposal)**, a folder `<config>/macros/<name>/` that holds `tc.macro` (magazine machines
  only). The harness copies the folder into the run's fresh directory and starts the firmware with `-d` on it.
- Positions (Frage wap6 default D): after the settings the harness sends `#<_tc_rack_x>=`, `#<_tc_rack_y>=`, `#<_tc_rack_z>=`,
  `#<_tc_pitch>=` from `[changer]` and `#<1000+tool>=<slot>` per `[[changer.slot]]`; the hand-written macro reads them (fact 11).
- With a macro the harness sends no `$341` line (fact 8; the server's and the job's `$341=0`, `machsim-core/src/job.rs:454`).
- `change_time_s` keeps its ed3f meaning (the stand-still after the `T` event); the shipped `atc-router` sets it to 0 and says why
  **(Proposal)**. Example: `atc-router` gets switches and a setter, `config/macros/atc-router/tc.macro` with one `(msg, <step>)` per
  step (`drop`, `pick`, `measure`, `return`) and `G4 P0` before its `M61` (fact 11).
- Dump key `changer` **(Proposal)**: `{ in_spindle, slots: [{ slot, tool, present }], source: "model" }`, derived from the machine
  file and the `T` events (the tool in the spindle leaves its slot empty): it is not firmware state.

Out:
- Any pick or drop from the core's handler (it has none), a changer that is not a macro, a protocol or state the firmware did not
  produce (aafb), LinuxCNC/FluidNC/g2core (the new keys and pin are refused there in one line, as for switches).
- `$346` G30 option and `$TPW` jogging as scripted features (a test can send them; the firmware does them).
- Slot-empty and tool-not-released as firmware events unless Part C is built. Random-access ATC options (`$675`).

## Failures from the issue, honestly

| Issue | Firmware's own? | What the connector sees | How it is scripted |
|---|---|---|---|
| setter already closed | yes, `ALARM:4` | `ALARM:4`, state `Alarm` | `input` pin `probe` `on` at a `line` before `T<n> M6`; A-ii, B |
| setter not hit | yes, `ALARM:5` | `ALARM:5`, `[PRB:..:0]`; in a macro also `[MSG:Warning: error 9 in macro P99.macro]` and `error:9` | pin `probe` `off`; A-ii, B |
| stays in `Tool` | yes, no timeout | `?` says `Tool` until `~` (modes 0 to 3); a `~` without 0xA3 in modes 1 to 3 ends it without touch-off (fact 4) | the sender does not answer; nothing to script. Macro mode never shows `Tool` |
| "jog during the hold still works" | **no** in `Tool`, any mode: the firmware reads no line until 0xA3 (fact 2) | a `$J=` in `Tool` gets no reply and does not move; after 0xA3 it moves; one sent before 0xA3 runs after the `~` | nothing to script; the sender sends 0xA3 first (testing guide) |
| slot empty, tool not released | **no** (fact 9) | nothing: the machine goes on | not scriptable as firmware. Alternatives: A) an injected `error` at the `M6` line (kthx, effect `injected`), B) Part C |

## Acceptance criteria

Real-simulator tests are `#[ignore]` (nightly) and name the criterion. The default suite runs on recorded transcripts and event
files of the real firmware (as anjs and yq50 criterion 11), recorded by the documented command; no test in it invents a reply.
"Verify" texts are read from the firmware first and the criterion records them. "Two runs" are two runs of the test, one under
load: `alarms`, `states`, `inputs`, `faults` and the texts and order of `messages` in the dump, the `T`, `U` and `A` lines, the
number of steps and the end position are equal; the fault point's `time_ns` is equal. **(Characterisation)** marks a criterion
that pins a firmware quirk: a firmware bump may refresh its expected result, with the reason in the commit.

Part A-i
1. (First task.) Given criterion 3's change run twice, the second under load, then the rebased `P` ticks, the `R`, `U` and `T`
   lines, the number of steps and the end position are equal: measured with a test sender before other work, again at the end.
2. Given `limits-setter-router`, the settings of `limits-home.toml` plus `$341=3`, unhomed, then `T2 M6` is `error:46`, nothing moves.
3. Given the same after `$H`, `T2 M6` from `machsim-ctl run --gcode`, then `?` says `Tool` with Z at its home and X, Y unchanged;
   the sender sends 0xA3 then `~`; the moves are Z to home (at the `M6`), XY to the setter, Z down to the G59.3 Z, probe, pull-off,
   second probe, return (positions from the dump's steps; Z at the retract height before XY moves); `states` has `tool` from the
   `M6` through the return, then `idle`; `T 2` comes after the return and none before; `$#` shows `[PRB:..:1]` with the setter's
   X, Y, `[TLR:` the probe Z and `TLO` 0.
4. Given then `T1 M6` with T1 40 mm longer than T2 (`gauge_length`), then `$#` `TLO` is the difference of the two probe heights
   within one step.
5. Given `T2 M6` with the gauge lengths of `probe-tools`, then `U 2` stands at the first probe's start before its first `P`, the
   second probe stops at T2's height, and the core's probe transitions equal the tap's `P` (n030 criterion 13 holds with `U`).
   A run of the old tap showing the gauge error is review evidence in `plan.md`, not a test.
6. Given `$341` 2 or 3 and a setter with `touch_off_z`, then `G10 L2 P9 X<x> Y<y> Z<touch_off_z>` is sent after the settings,
   answered `ok`, and `$#` shows `[G59.3:` with those numbers (moved by a scenario's setter override); with `$341` 0, 1 or 4 no
   such line. Given `$341` 2 or 3 and no `touch_off_z` (or no setter), loading fails naming the `$341` setting's file, line and
   column and the missing key; a `touch_off_z` at or below `top_z` or above the Z `travel_max` fails with file, line and column.
7. Given `$341=3`, the built-in senders send 0xA3 then `~` at `Tool`; with any other `$341` only `~`, byte for byte as today
   (adrs guards); `machsim-ctl run --gcode` and a live Start with `$341` 1 or 2 are refused in one line and start nothing.
8. Given a magazine machine without `macro` and a `$341` of 1 to 3, loading fails with the setting's file, line and column.
9. Given `$341` 0 or 4 and every recorded run of today, then the recordings replay to the same dumps byte for byte and a new
   run of the same program writes the same event file (no `U`, `W` or new `R`); `$341=0` with only `~` behaves as before (yq50, hzak).
10. (Characterisation) Given criterion 3 up to `Tool` and a `~` without 0xA3, the firmware ends the change at once: `T 2`, `?`
    `Idle`, no step toward the setter, `$#` `TLO` and `TLR` unchanged (fact 4).
11. (Characterisation) Given `$341=0`, `T2 M6` and a `$J=G91 X5` in `Tool`, then it gets no reply and does not move; after 0xA3
    a `$J=G91 Y5` gets `ok` and moves; `~` gives `T 2` and the X jog runs after it (fact 2).

Part A-ii
12. Given `input` `probe` `on` at the line before `T2 M6` (mode 3), then `alarms` `[{ code: 4 }]`, `faults[0].fired`, `effect`
    `firmware`, state `Alarm`, no `T`, `?` shows `Pn:P`; given `off` with the setter in reach, `alarms` `[{ code: 5 }]` after the
    whole probe travel (`$342`) and `$#` `[PRB:..:0]`. Two runs.
13. Given either failure of criterion 12 with T1 before, then the event file has `U 2` (probe start), the `A` line and `U 1`
    (the hook's end call with the firmware's current tool; order verify), no `T`; the dump's `tool` stays 1 (`?` has no
    `T:` in `Alarm`, and never says `T:2`); a `G38.2` to the setter after 0x18
    and `$X` stops at T1's height: the model uses the firmware's tool, physically T2 may be in (known limit, guide).
14. Given `probe` `on`, a second fault `probe` `auto`, a soft reset (0x18) and `$X`, the next `T2 M6` succeeds as criterion 3.
    (Characterisation) Given `$X` without the soft reset, the next `T2 M6` with 0xA3 and `~` ends with `T 2` and no touch-off,
    and the next `G0 Z-10` moves Z only: X, Y stay where the failed change left them, at the setter.
15. Given `pin = "probe"` with `duration` or on another controller, loading fails with file, line and column. Given `probe`
    `off` triggered by a position box around the setter's X, Y above the G59.3 Z, criterion 3's change ends in `ALARM:5` at the search end.

Part A-iii
16. Given criterion 3's first change, then `messages` is exactly `["", "Reference tool length offset established"]` (read on this
    build 2026-12-27: the empty text is the `[MSG:]` the firmware prints at the end of `$H`; the reference comes during the second
    probe), each `W` line is one `[MSG:` line of the wire in wire order, an empty `[MSG:]` an empty text; two runs; a `$341=0` run has none.
    A message the simulator writes in several pieces, two in one write, one cut off by a soft reset and a fast stream of them each give
    exactly one whole `W` line (or, for the cut one, none); a text is cut at 200 bytes and a byte that is not text is U+FFFD.
17. Given `$341=1` and `2` and a test sender: `~` after 0xA3 without `$TPW` adds `Warning: Perform a probe with $TPW first!` and
    the state stays `Tool`; after `$TPW` `Press cycle start to continue.` (mode 2) or `Remove any touch plate and press cycle
    start to continue.` (mode 1), then `~`, the machine returns, `T 2` follows. Mode 2 stands at the G59.3 position from the `M6` on.
    (Texts read from the firmware source, `messages.c`, and from a real run on this build, 2026-12-27. After the return the firmware
    prints one more empty `[MSG:]` before `?` says `Idle`. A `$TPW` that touches nothing is characterised too, fact 5: `[PRB:..:0]`,
    `Probe failed, try again.`, `error:47`, state `Tool`; a `~` after it warns again.)

Part B (under Frage wap6 default D)
18. Given `atc-router` (macro, `change_time_s = 0`), then `$I` has `ATC=1`, the harness sends no `$341` line, and a scenario
    that sets `$341` fails at load with file, line and column.
19. Given `atc-router`, then `#<_tc_rack_x>=150`, `#<_tc_rack_y>=380`, `#<_tc_rack_z>=0`, `#<_tc_pitch>=50` and `#1001=1` to
    `#1006=6` are sent after the settings, each `ok`; given `rack_x = 200` in a copy of the file, the slot moves of criterion 20
    shift by 50 mm in X with the macro unchanged.
20. Given `T2 M6` with T1 in the spindle, then the steps go in order to slot 1's X, Y, Z (within 0.02 mm of the file's rack),
    up, to slot 2, down, up, to the setter, probe; `T 2` comes after the macro's last move; the dump's `tool` is 2, `states` has
    no `tool`, `?` never says `Tool`.
21. Given the stream of criterion 20, then from the macro's first move until the `T 2` event the 3D scene shows T1 in the
    spindle, slot 1 empty and T2 in slot 2; with the `T 2` event, at once, T2 in the spindle, T1 in slot 1, slot 2 empty. The
    scene follows the firmware's `T` (ed3f criteria 25, 26 unchanged): drop and pick are not drawn as they happen (known limit).
22. Given the dump after criterion 20, then `changer` is `{ in_spindle: 2, slots: [{slot 1, tool 1, present true}, {slot 2, tool 2,
    present false}, ...], source: "model" }`.
23. Given `probe` `on` / `off` before `T2 M6` in macro mode, then `ALARM:4` / `ALARM:5`; for `off` also `Warning: error 9 in macro
    P99.macro` in `messages`, `error:9` on the wire, and the machine stands at the setter's search end; two runs.
24. Given the shipped `atc-router` macro and `T2 M6`, then `messages` is `drop`, `pick`, `measure`, `return` in this order.
25. Given a macro folder without `tc.macro`, or `macro` on a manual machine, loading fails with file, line and column.

Docs, every part
26. Each part documents its keys in `docs/config-formats.md` (`touch_off_z`; pin `probe`; `messages`; `macro`, the `#<_tc_...>`
    lines, `changer`) and its rules in the testing guide section; `python3 -I scripts/check_docs.py` passes.

## Fragen

**Frage wap6 (MACRO)**: Who writes the automatic sequence, and where do the slot positions come from (facts 8, 11)? A: a
hand-written `tc.macro` per machine with its own numbers; positions stand in the macro and in the machine file. B: our code
generates `tc.macro` from `[changer]` (one place, but our code then writes the changer's sequence). C: no macro: Part B is
dropped. D: a hand-written `tc.macro` that reads its positions from NGC parameters the harness sets with setup lines from
`[changer]` (`#<_tc_rack_x>`, `_y`, `_z`, `#<_tc_pitch>`, `#<1000+tool>` = its slot; ran, fact 11): one source for positions,
the sequence stays the macro the firmware runs; on a real machine the same lines must come from its sender or the macro's head.
Recommended: D (one source, no sequence of ours; a missing line is the firmware's own `error:2`). Default: D.

**Frage kbxs (SENSORS)**: The firmware cannot know an empty slot or a tool that did not release (fact 9). A: do not build it;
the connector tests those two with an injected `error` at the `M6` line or not at all; this tests only the connector's handling
of an error reply, not a changer failure: no firmware state, move or alarm of a failed drop or pick exists in such a test
(recommended: nothing a real sensorless machine does is hidden; build when a real ATC with sensors is the target). B: Part C:
aux inputs in the simulator driver (a patch of `src/driver.c` through `ioports_add`), `input` pins `aux<n>`, and a macro that
reads them with `M66`; the firmware then raises what the macro says (its message or error), the machine stands. Default: A.

## Links

Issue #55; Curvyo spec `3q0n-machine-setup-and-jog` (SIM-T4, SIM-T5); specs anjs, kthx, ed3f, n030, a9j7, yq50; ADR aafb.
