# ADRs for "Set up the job in the app"

- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): option A (one TOML file per kind, `format_version`) gains a fourth
  kind, `jobs/<name>.toml`; the stock model (heightmap) is unchanged. Proposed.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): job parsing, validation, the derived values (stock box, cell, work zero,
  rule thresholds), the hold logic of the recorded playback and the stream messages are pure code in `machsim-core`; reading and
  writing job files, the live states and Start/Stop in `machsim-server`; the sender's hold and continue in `machsim-firmware-io`;
  picking, handles, the Job tab and the theme in `machsim-app`. No new crate. Proposed.
- [neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md): the rule file is written from the job at Start and re-read by
  the patched simulator at cycle start after a hold (note below). Proposed.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): the firmware stays a separate process; the tap patch stays
  one file. Proposed.
- [p789](../../docs/adr/p789-3d-ui-framework.md): panels stay `bevy_egui`. Accepted. [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md):
  a possible icon crate must be permissive and pass `cargo deny`. Accepted.
- Specs: [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md), [n030](../n030-tool-length-sensor/specification.md),
  [8s5x](../8s5x-gcode-panel/specification.md), [b9zd](../b9zd-server-and-3d-view/specification.md) (Frage f7vs stays: no pause or
  seek of a live run).

No new ADR file: no new crate, platform, licence or simulation model; the job is a further file of whf1's kind, and the stream change is
a `format_version` bump. The server writing files is new and is decided below.

Dated notes (2026-12-13, ux-engineer and product owner, Proposal; each reversible in one PR):

- **Where the setup is kept: its own job file.** Options: (A) `config/jobs/<name>.toml` that names machine, tools and material and
  holds only the setup values (stock box, work zero, plate and setter positions, start tool, mounts, `confirm`); (B) write the values
  back into the material file (stock) and the machine file (plate, setter); (C) keep them in the app's memory only. A wins: a machine
  file describes hardware that many jobs share and a material file describes a material, so B would change every other setup that uses
  `pine` or `probe-router` when one block is resized, and rewriting hand-edited TOML loses comments and order unless a format-preserving
  editor crate is added; C loses the setup at every restart and cannot be pinned in CI. A is what Fusion 360 (setup), CAMotics
  (project file) and LightBurn (project) do. The server writes only into `jobs/`, through a temporary file and a rename, with a
  restricted name (`[a-z0-9][a-z0-9_-]{0,63}`), so no path leaves the folder. The material keeps its blank as the default for a job
  without `[stock]`, so every existing file and test keeps its meaning.
- **Whole job per `SetJob`.** The client sends all job values, the server validates and answers with the effect (restart or `Job`).
  Field-wise patches were rejected: they need a merge rule and an order, and a job is a few hundred bytes. The server is the truth; the
  app shows a ghost during a drag and the real block only after the answer, so a refused value never shows as accepted.
- **Recorded runs never change their path.** A recording is what the firmware did; moving the block, the plate or the work zero
  restarts the playback at 0 and the same path cuts the block where it now lies (what-if). Translating the recorded path to follow a
  new work zero was rejected: it is right only for programs without `G53`, probing and travel limits, and it would show something the
  firmware never did. The work zero and the plate matter for live runs; in recorded runs they are saved with the job for the next live
  run.
- **Live Setup state** (Frage pke1, default A). The firmware starts at `Start`, not at server start, so the rule file and the setup lines
  come from the job as it is then. Each Start uses a fresh run directory because grblHAL keeps `G54` and `TLO` in `EEPROM.DAT`: a second
  run must not inherit the first run's offsets.
- **Work zero as a setup line.** `G10 L2 P1 X Y Z` after `$341=0` and before the program; the program's own `G10 L20` (as in
  `tool-length.nc`) still overrides it. Anchor `machine` sends nothing, which is today's behaviour. grblHAL only in this spec.
- **Start tool as `M61 Q<n>`.** grblHAL's "set current tool without a change" makes the firmware's tool, its `T:` report and the probe
  rule selection agree with the drawn tool from the start. The implementer checks in the nightly test that the pinned grblHAL accepts
  `M61` and whether it emits `on_tool_changed` (a `T` event); if it rejects `M61`, the lead decides the fallback: the rule file's tool-0
  lines carry the start tool's gauge and no setup line is sent. Recorded runs: the start tool is the cutter until the first `T` event.
- **Mounts by program tool number.** "When the program asks for T2, T3 goes in" is one entry per number, stable across reloads, live and
  recorded runs and saved jobs; a per-change list was rejected (change indices shift when the program changes). A mount added at a
  recorded hold re-simulates the run from 0 to the hold time, so the picture always equals a run that had the mount from the start,
  including an earlier change to the same number. In a live run a new mount applies from the hold on.
- **Holds in the sender.** `send_program` gets a hold policy and a channel: at `<Tool` (manual changer with `confirm`) and at `<Hold:0`
  after an `M0` line it reports the hold (line number, programmed tool) and blocks until Continue or cancel, then sends `~`. Polling `?`
  while the `ok` of an `M0` line is outstanding covers both orders in which grblHAL may answer (not verified; the stand-in follows the
  nightly recording). `machsim-ctl run` keeps the automatic `~`: it has no client.
- **Rule file re-read at cycle start** (neer amendment). The rule file selects thresholds by the firmware's tool number, which a mount
  or an `M0` change does not change. Before the `~` the server rewrites the file so that the firmware's current number carries the
  mounted tool's thresholds, and the tap patch re-reads it when grblHAL leaves `Tool` or `Hold` for a cycle (`grbl.on_state_change`),
  a deterministic point. If the hook or the re-read does not work in the pinned core, the lead decides the fallback: on a machine with
  probes a live hold offers only the programmed tool, and the picker says so in its disabled tooltip.
- **Cell grows instead of failing.** A 600 x 400 block at 0.15 mm is 10.7 million cells, over m585's limit of 4 million; the job takes the
  next multiple of 0.05 mm that fits (0.25 mm there) and shows it, so dragging a handle never ends in an error.
- **Picking without a new dependency.** Ray against the table plane and the block's top plane, hit tests against rectangles in XY, in
  pure functions of camera, viewport and job values, testable headless; `bevy_picking` was not needed for boxes and handles.
- **Select before drag.** A left drag orbits the camera today, and the block fills the middle of the view; dragging on an unselected
  block would move it every time the customer orbits. One click selects, a drag on the selection moves it (Figma's model).
- **Stream format 6.** `Hello.job`, `Hello.live`, `Hold`, `LiveState`, `Job` and `programmed` are fields a format 5 client would misread
  or drop, so the version is bumped as every earlier change did. New optional fields are skipped when empty, so the format 5 messages of
  a run without a job stay byte-identical apart from `format_version` (criterion 5).
- **Theme module** (Part D). All colours, spacings and sizes of `ui/` in one module that mirrors `docs/design-system.md`; an icon crate
  (`egui-phosphor`, MIT) only if a release matches the pinned egui, else painter-drawn icons. Justified in the PR with licence and
  `cargo deny` output.

## Lead proposals, 2026-12-13 (review of part A; vetoable at the demo)

- **A job's names have one owner.** The names of edited values (`SetJob`) are the job's and win over an explicit choice
  only for the names they carry; a job read from its file yields to flags and `Configure`. `SetJob` no longer copies the
  job's names into the explicit choices, so `Reload` and `Configure { job }` give the same result whether an edit came
  before.
- **A new machine, tool library or material changes a file-backed job like an edited one** (spec scope "precedence" and
  criterion 10 do not say): the job's values are taken from the file first, the ones the choice makes void (pads for
  another machine, the stock for another material) are dropped, and the job is then unsaved (`dirty`).
- **`SetJob` that cannot be read** (an unknown `anchor`, a wrong type) answers `Error job`, like one that is read but out
  of range (criterion 7), not `bad_message`.
- **Stock flags**: with `--stock` or `--no-stock` a `SetJob` that changes the stock is refused with `Error job` naming
  the flag; the stream format does not grow a field for it.
- **Cell of a job's block** reaches 100 mm (`Stock::new_coarse`), so that "a large block never fails" holds for the
  whole range of validated sizes.


## Verified against real grblHAL, 2026-12-14 (part B, implementer; Proposal)

Pinned simulator `firmware/grblhal-sim/build/grblHAL_sim` (nightly tests `machsim-firmware-io/tests/all/hzak_live.rs`,
`machsim-server/tests/all/live_hzak.rs`, criterion 27):

- **`G10 L2 P1 X Y Z` holds.** Sent as a setup line after `$341=0`, the firmware answers `ok`, G54 is at the machine point given and
  `G0 X0 Y0` of the program moves the machine to (50, 40) (`MPos:50.000,40.000`). Work zero as a setup line stays as decided.
- **`M61 Q<n>` holds.** The firmware answers `ok` and writes one `T <n>` event, so the live stream carries `Tool` for the start tool at
  once; the fallback of the start-tool note (rule file's tool-0 lines) is not needed.
- **New finding: `T1 M6` does not hold while T1 is the current tool.** With `M61 Q1` before it the firmware never reports `<Tool`; the
  sender waited 60 s and failed ("the firmware did not wait for `~`"). The sender now lets an `M6` go when the firmware has been idle
  for 1 s (`NO_HOLD`), so a job whose start tool is the program's first tool runs. Part C's hold logic must treat the same case: no
  hold, no `Hold` message, when the programmed tool equals the one in the spindle.
- **The rule file is not re-read at cycle start (does not hold).** The tap patch calls `probe_load` once, from the `-P` argument at
  start; nothing in it listens to `on_state_change`. The fallback of the "Rule file re-read at cycle start" note therefore applies from
  now on: on a machine with probes a live hold offers only the programmed tool, and the picker's disabled tooltip says so. Writing the
  re-read hook into `firmware-patches/grblhal-sim-event-tap.patch` is part C's decision (one patch file, ADR aafb); part B writes the
  rule file once, at `Start`, from the job as it is then, which is all that part needs.
- **Plate probe in the nightly test** (criterion 27): the program probes the plate at X 80 Y 40 and stops at contact (a `Probe`
  message and the position within 0.6 mm of the contact point, the stop distance of 150 steps measured in n030); with the plate moved to
  (20, 20) by `SetJob` before `Start` the tool runs the whole 60 mm without a contact. The test sees the firmware's `ALARM:5` as that
  missing contact, since the stream carries no alarm text.

## Part C, 2026-12-14 (implementer; Proposal)

- **The rule file is read again at a cycle start (neer amendment, now built).** `firmware-patches/grblhal-sim-event-tap.patch` gains a
  `grbl.on_state_change` hook: when the core leaves `Tool` or `Hold` the tap reads the rule file again under its own lock and
  evaluates the probe input anew (`probe_reload`). The server writes a whole new file through a rename before it releases the sender's
  `~`, so the fallback of part B (a hold on a machine with probes offers only the programmed tool) is not needed. Nightly test
  `hzak_live::c37_the_rule_file_is_read_again_when_the_firmware_leaves_a_hold`: the firmware holds T2 (contact at -37.5), the rule file
  is replaced during an `M0` hold, the probe after it touches at -30.000. One patch file, as ADR aafb says.
- **`M0` in real grblHAL** (seen 2026-12-14): the line gets no `ok` until the `~`; the status says `<Hold:0|...>` meanwhile. The sender polls
  `?` while the `ok` of an `M0` line is outstanding and reports the hold when the status says `Hold`; the stand-in follows this.
- **Holds in the sender**: `HoldGate` (firmware-io) is the one place the sender and the server meet: the sender publishes what it waits at
  (`M6` with the last `T` word, or `M0`, with the program line) and sleeps until `release`; the server's worker records the hold behind
  the events written so far, so a client sees the path before the card. `machsim-ctl run` keeps `send_program` (no `M0` handling, the
  automatic `~`).

## Part C, 2026-12-14 (lead-proposal notes after the tester's and the review's findings; Proposal)

- **Criterion 36 holds for a changer with a change time.** A change without a wait sends no `ToolChange` (ed3f: a machine with
  `change_time_s = 0` behaves as m585), and the `config/machines/hobby-router.toml` of the tester's test has `change_time_s = 0`. A tool put
  in by hand at an `M0` is the same kind of change: `Tool { tool: 2, programmed: null }` at the hold time always, `ToolChange` only when the
  machine's changer has a change time. The test now gives its copy of the machine 2 s. The text of criterion 36 should read "makes a change
  to 2 (a `ToolChange` when the changer takes time)".
- **A tool put in by hand is not an event of the firmware.** The server does not add a `ToolChanged` to the event list (the mount table
  would map it and the timeline would take its number for the firmware's); the hold's record says "by hand: T" (`Release.hand`) and each
  client's playback applies it as a change at the end of the events so far (`Playback::intervene`). A late client replays the holds that
  are over in the same way, with the mount table as it was before each of them, so it cuts what the other clients cut.
- **The rule file follows the spindle at every release.** The pair "firmware number gets the thresholds of the tool in the spindle" is
  recomputed from the run at each `Continue` (spindle = the timeline of the run, mounts and hand changes applied) and put on top of the
  mounts, which are all applied to the original rules. Known limit: with `confirm = false` the program can change to a number whose lines
  were replaced at an earlier `M0` without a hold to rewrite the file; that needs a hand change followed by an unconfirmed `M6` to the same
  number.

## Part D, 2026-12-14 (lead-proposal notes after the tester's and the review's findings; Proposal)

- **"Sends nothing" of criterion 13 means nothing goes to the server.** The panel hands every typed text to the job state as a
  `JobIntent::Typed`, and the state marks an invalid field and answers with no message (`JobUi::handle`). The tester's test counted the
  intents, not the messages; it now feeds the intents to the state and asserts that no `ClientMessage` comes out and the field is marked.
  The spec text is right as it is.
- **Leaving a field by a click on a tab or a section header commits it.** The click frame no longer draws the field, so the field cannot
  report that it lost the focus; the tab switch and the section toggle send the pending valid texts (`JobUi::pending`). The "Save as"
  name field commits only with Enter, as before, so it is not affected.
- **A hover or pressed primary button has its own fill.** `ACCENT` is never behind text, so the design system gets `ACCENT_FILL_ACTIVE`
  `#2A5FC4` (white on it 5.9 : 1) next to `ACCENT_FILL`; both are in the contrast test. The design system also gets the "3D view" section
  that ux-notes promised (35, 40 and 60 percent, `BG_VIEW` as the clear colour) and the 12 px chip and 15 px card heading in the Type
  section.
