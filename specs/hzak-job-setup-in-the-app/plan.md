# Plan: job setup in the app, part A (hzak, issue #51)

Branch `issue-51a-job-stock`. Part A only (criteria 1 to 21): the job file, `--job`, stream format 6, the Job panel with
the stock fields, select-then-drag, handles, snapping, undo, saving. Parts B (live Setup, plate and setter placement),
C (manual tool change) and D (theme, tabs) are not built. Tests first for core logic; criterion numbers are those of
`specification.md`.

## Affected crates

- `machsim-core`: new `job` module (values, anchors, cell, work zero, validation), `config::job` (file parser and
  writer), `stream` (format 6: `Hello.job`, `Hello.live`, `Job`, `LiveState`, `Hold`, `programmed`, `SetJob`, `SaveJob`,
  `NewJob`, `Start`, `Stop`, `Continue`, `Configure.job`, error codes), `playback` (job in `Hello`, new messages
  refused).
- `machsim-server`: `--job`, job file read in `setup`, `SetJob`/`SaveJob`/`NewJob`/`Configure.job` in the recorded and
  live sessions, the job writer (`jobs`).
- `machsim-app`: `job_edit` (fields, numbers, history), `stock_pick` (camera maths, picking, handles, drag, snapping),
  `stock_edit` (selection and drag state, keys), `job_panel` (view model), `ui/job.rs` (egui), model folds `Job`.
- `config/jobs/pine-sign.toml`, `probe-demo.toml`; `docs/config-formats.md` (Job section).

## Tasks

- [x] A1 Core job values, validation, cell, work zero, TOML reader and writer (criteria 1, 2, 3).
- [x] A2 Stream format 6 messages and `Hello.job` (criteria 5, 6).
- [x] A3 Server: `--job`, precedence, `Hello.config.job`, live with a job (criteria 4, 5, 11).
- [x] A4 Server: `SetJob`, `NewJob`, `Configure.job`, `SaveJob` (criteria 7, 8, 9, 10, 17).
- [x] A5 Example jobs and `docs/config-formats.md` (criterion 1).
- [x] A6 App model, number fields and history as pure code (criteria 12, 13, 19).
- [x] A7 Picking, handles, drag and snapping as pure functions (criteria 14, 15, 16).
- [x] A8 Selection state, keys, nudge, Esc (criteria 14, 18).
- [x] A9 Job panel, dirty guard, save and save as, live and disconnected states (criteria 12, 13, 20, 21).
- [x] A10 Screenshot run and UI review against `ux-notes.md`.

## Deviations from the spec (all Proposals, vetoable at the demo)

- **The Job tab is the left Setup panel with a Job section on top.** Tabs, the theme module and the icon toggles are part
  D (criteria 40 to 44); `P` still shows the left panel, `G` the G-code panel, and the files' choices moved into a
  collapsible "Files" section below the Job section.
- **`Job` carries `jobs`.** `Job { job, jobs }` also tells the names in `jobs/`, so that a saved job shows up in the job
  choice without a new `Hello` (criterion 9 says `available.jobs` lists it).
- **Messages of parts B and C exist as types only.** `Start`, `Stop`, `Continue`, `LiveState`, `Hold`, `programmed`, the
  error codes `running` and `not_held` and `Hello.live` (always `running` for a live run) are defined and round-trip
  (criterion 6); the server answers `Start`, `Stop` and `Continue` with `Error unsupported`.
- **A click on empty space clears the selection** (Esc does too); a click on the stock selects it.
- **`Configure` with files keeps the job's other values**: a new machine voids the job's pad positions, a new material
  its stock; `Reload` drops unsaved changes and reads the job file again.
- **The stock-outside-travel warning is one line for both axes** ("along X and Y") and applies to any stock, flag or
  material included.
- **Scrub fields work on the field's name, not inside the text field** (2026-12-13, review): dragging the label sideways
  changes the value (1 mm per 4 px, Shift 10 mm, Alt 0.1 mm) and sends one `SetJob` on release; dragging inside the
  text field still selects text, as a text field must. Cursors: move over the selected block, resize over a handle,
  grabbing while dragging (built; the window cursor itself is not checked by a test).
- **A block's cell may be coarser than 5 mm**: `Stock::new_coarse` allows up to 100 mm for the cell a job's block gets
  (100 000 x 100 000 mm needs 50 mm); `--cell` keeps the m585 limit of 5 mm.
- **`--stock` and `--no-stock` outrank the job**: a `SetJob` that changes the stock under either flag answers `Error job`
  naming the flag instead of being silently dropped; edits of the other values work.
- **Sizes** (CLAUDE.md section 5): `scene.rs` (532 lines) and `model.rs` (524) stay over 500 because the Job state and
  its folding into `Sim` and the systems of the select-and-drag editing belong to the one resource and the one app
  they extend; parts B and C add to them and split them then (a `job` module of `Sim` and a `systems` module of
  `scene`). `setup.rs` was split: the files of the configuration folder are `files.rs`; `Setup::load` is under 60 lines.
- **Test tooling**: `machsim-app --screenshot-job <step>` (`select`, `move:x,y`, `resize:l,w`, `ghost:x,y`,
  `type:<field>=<text>`) makes the job edits of a screenshot run.

## Validation

Gate of CLAUDE.md section 6 into a file; the `#[ignore]` suite once under `xvfb-run`; screenshots of the Job panel
with the example job, the selected stock, after a drag, after a resize and with an invalid value.

# Plan: job setup in the app, part B (hzak, issue #51)

Branch `issue-51b-live-start-pads`. Part B only (criteria 22 to 30): a live run waits in Setup until Start (Frage pke1, default
A), Stop and Start again without restarting the server, the work zero sent as `G10 L2 P1`, the touch plate and the tool setter
placed by drag and by fields, the probe rule file written from the job at Start. Parts C (manual tool change) and D (theme, tabs)
are not built. Tests first for core logic; criterion numbers are those of `specification.md`. Issue #61 (flaky FluidNC stand-in
live test) is fixed first, as its own commit (`Closes #61`).

## Affected crates

- `machsim-core`: `job::setup_lines`, `Playback` live state (`Hello.live`, controls `Start` and `Stop`, `setup_messages`).
- `machsim-firmware-io`: `Simulator::soft_reset` (Stop), `Simulator::flush_events` (issue #61).
- `machsim-server`: `change` (the job changes of both sources), `live_source` (job, states, Start, Stop), `live_session`,
  `live` (a run per Start, own run directory, own stop flag).
- `machsim-app`: model folds `LiveState`; `pad_pick` (pure: pad picking, clamping, snapping, moving with the stock),
  `pad_edit` (selection and drag state), Job panel Probes and Work zero sections, transport Start/Stop, chip, scene markers.
- `tests/stand-in/grblhal_stand_in.py` logs 0x18; an ignored real-firmware test file for criteria 27 and the unverified points.

## Tasks

- [x] B0 Issue #61: the FluidNC converter lags the end of a run; `flush_events` before the last read (no criterion).
- [x] B1 Core: `setup_lines`, live state in `Hello`, `Start`/`Stop` controls (criteria 22, 23, 25).
- [x] B2 Server: Setup state, `SetJob` in Setup, Start, Stop, ended, `Error running` (criteria 22, 23, 24).
- [x] B3 Rule file from the job at Start (criterion 26) and the real firmware: G10 L2, M61, plate probe (criterion 27, nightly).
- [x] B4 App model and bar: live state, Start (Space) and Stop, chip, disabled controls and tooltips (criterion 29).
- [x] B5 Pads: picking, clamping, snapping, moving with the stock (pure) and the selection and drag state (criterion 28).
- [x] B6 Probes and Work zero sections: Plate and Setter fields, anchor picker, work-zero marker (criteria 28, 30).
- [x] B7 Screenshot run and UI review against `ux-notes.md`.

## Deviations from the spec (all Proposals, vetoable at the demo)

- **Setup and Start apply to every live controller** (grblHAL, FluidNC, LinuxCNC, g2core), not only grblHAL: a live run that starts
  at once for one controller and waits for another would be a trap. The setup lines (`M61`, `G10 L2`) and the work zero are grblHAL
  only, as the spec says; the others get what they got before (`$341=0` stays grblHAL's).
- **`Configure`, `Reload` and `NewJob` work in Setup and Ended too** (the spec names `SetJob`; the job choice of criterion 29 needs
  them). While running they answer `Error running` like `SetJob`; `SaveJob` always works. Every `Hello` a change sends is followed
  by `LiveState setup`, so a client resynchronises from one place.
- **`Stop` outside a running run answers `Error unsupported`** ("no run is running"); the spec does not say.
- **A missing firmware build is still reported when the server starts** (a preflight), not at `Start`; a firmware that cannot be
  started or dies is `Error failed` and ends the server, as before.
- **A run that ends by itself stops its firmware** at once (before, it ran until the server ended); the events stay readable.
- **The chip is `Live · <State> · <job>`** (ux-notes) and `play` and `restart` stay in the bar, disabled, for a live run.
- **Pads: no hover lightening** (ux-notes "Hover over a pad lightens its top by 10 %", not a criterion), arrow-key nudging is for
  the block only, and a pad needs a click before it can be dragged (select before drag, as the block).
- **The work-zero marker is drawn by the overlay painter** (three 20 mm lines at 60 percent, 3 px wide), not as scene meshes.
- **Criterion 27 sees `ALARM:5` as "no contact"**: the stream carries no alarm text, so the nightly test asserts that the tool
  runs the whole 60 mm without a `Probe` message. The `[PRB:...]` of the contact is asserted by position (within 0.6 mm, the
  simulator's stop distance of n030).
- **Part A tests that expected `unsupported` for `SetJob` in a live run** (acceptance and job tests of criterion 11, b9zd live
  criteria 15 to 17, ed3f criterion 20) now press Start first and expect `Error running`: the behaviour they pinned is what Frage
  pke1 changes. `Hello.controls` of a live run is `[Start, Stop]` (it was empty).
- **Found with the real firmware**: grblHAL holds no tool change for `T1 M6` while T1 is the current tool; the sender lets such
  an `M6` pass after 1 s of Idle (adrs.md, dated note). The rule file is not re-read at cycle start (note and fallback there).
- **Sizes**: `trail.rs` (from `model.rs`), `scene_input.rs` (from `scene.rs`) and `pad_field.rs` (from `job_edit.rs`) keep every
  module under 500 lines.
- **Test tooling**: `--screenshot-job` knows `select-plate`, `select-setter`, `plate:x,y`, `setter:x,y`, `ghost-plate:x,y`,
  `ghost-setter:x,y`, `anchor:<name>`, `start`, `stop` and `wait:<s>`; for a live run the steps are made one after the other.

## Validation

Gate of CLAUDE.md section 7 into a file; the `#[ignore]` suite once under `xvfb-run`; screenshots of a live run in Setup with
the Start button, the selected plate and after a drag, the setter fields, the run after Start and after Stop.

# Plan: job setup in the app, part C (hzak, issue #51)

Branch `issue-51c-manual-tool-change`. Part C only (criteria 31 to 39): the start tool, holds at a manual `M6` (recorded and
live) and at `M0` (live), `Continue` with a tool picker, mounting another tool than the program asks for. Frage 3bke: default A
(no change of tool at any moment of a paused playback). Part D (theme, tabs) is not built. Tests first for core logic; criterion
numbers are those of `specification.md`.

## Affected crates

- `machsim-core`: `mount` (tool plan, mount table helpers), `changer::Timeline` (start tool, mounts, `Change.programmed`),
  `playback::hold` (the clock of a recorded run stops at a change, `Continue`, `resume_after_hold`, live `Hold` messages),
  `probe::Rules::with_tool_as`.
- `machsim-firmware-io`: `HoldGate`, the sender's holds at `M6` and `M0`, `Simulator::probe_rules_path`.
- `machsim-server`: live holds (`live_hold`, `live_source::continue_run`, `live_session`), recorded `Continue` with a mount
  (`change::mount`), the rule file with the mounts, `live` split (`live_tail`, `live_hold`).
- `machsim-app`: `tool_pick` (picker logic and keys), `ui/hold` (the card), `ui/picker`, `ui/tool` (Tool section), model folds
  `Hold`, `Tool.programmed`; screenshot steps (`screenshot_steps`).
- `firmware-patches/grblhal-sim-event-tap.patch`: the rule file is read again when the core leaves a tool change or a hold.
- `tests/stand-in/grblhal_stand_in.py` (M0, `M6` to the tool it has, `~` log), `tests/fixtures/m0-change.nc`.

## Tasks

- [x] C1 Core: start tool in the playback (state, stock run, `Tool` at 0 and after a seek) (criterion 31).
- [x] C2 Core: mounts in the timeline, `programmed` on `Tool` and `ToolChange` (criterion 33).
- [x] C3 Core: the clock of a recorded run holds at a manual change, `Continue`, `Play`, seeks (criteria 32, 34).
- [x] C4 Core: `Rules::with_tool_as` (criterion 37).
- [x] C5 Firmware-io: `HoldGate`, `send_program_held` with `M6` and `M0` (criteria 35, 36).
- [x] C6 Server: live holds, `Continue`, `LiveState held`, the `Hold` message, the rule file before the `~` (criteria 35 to 37).
- [x] C7 Server: recorded `Continue` with another tool mounts it and starts the run over from 0 to the hold (criterion 33).
- [x] C8 Patch: the simulator reads the rule file again after a hold; nightly test with the real firmware (criterion 37).
- [x] C9 App: hold folded into the state, keys, intents, readout "Tool T3 (program T2)" (criteria 38, 39).
- [x] C10 App: Hold card, picker, Tool section with "In spindle" and "Stop at tool changes" (criteria 38, 39).
- [x] C11 Screenshot run and UI review against `ux-notes.md`.

## Deviations from the spec (all Proposals, vetoable at the demo)

- **The rule file is read again at a cycle start: a small patch does it, so there is no restriction.** The note of part B
  (adrs.md) said a live hold on a machine with probes offers only the programmed tool unless the tap patch re-reads the rules.
  The patch is 25 lines (`on_state_change`: leaving `Tool` or `Hold` reads the file again under the tap's lock), the
  nightly test shows a setter probe at -30.000 instead of -37.5 after a mount, so every hold offers every tool.
- **`Hello.controls` lists `Continue`** for a recorded run with `confirm` on a manual changer, and for every live grblHAL run
  (`M0` holds whatever `confirm` says); the app does not need it: Continue is offered while a `Hold` is open. The part B
  test that pinned `[Start, Stop]` for the grblHAL stand-in now expects `Continue` as well.
- **The start tool is announced** as a `Tool` at time 0 after `Hello` (and after every seek) of a recorded run and a live run in
  Setup; after a `SetJob` in Setup the app takes it from `Hello.job` (no message of its own, so the part B stream of `SetJob`
  stays as it was).
- **A change to the tool the firmware already has holds nothing and changes nothing** (the first `T` event equal to the start
  tool in a recorded run): the real firmware does not hold for it (part B finding).
- **An `M0` hold with a tool** adds a `ToolChanged` event to the run's events at the hold time; a mount for that number still
  maps it (a limitation: the customer's explicit choice at an `M0` is a firmware number).
- **`Continue { tool }` with the programmed number removes a mount** for it instead of adding the entry `2 -> 2`.
- **A client that joins a live run late** sees the mounts as they are now for the whole path so far.
- **The picker is an own widget** (button and list), not an egui ComboBox: its list opens in the card (inline, the card grows
  upwards) and over the Job tab (floating, not clipped by the 45 percent of the left column); digits 1 to 9 choose a tool;
  a run without a tool library offers T1 to T9 as the default flat 6 mm.
- **Space continues with the preset, Enter with the picker's tool**, as ux-notes; at a hold the digit keys choose a tool and no
  longer select a view.
- **Test tooling**: `--screenshot-job` knows `wait-hold`, `wait-mounted`, `open-picker`, `pick:<n>`, `continue[:<n>]` and
  `tool:<n>`; `--screenshot-key g`. Their steps are made one after the other, also for a recorded run.
- **Sizes**: `live.rs` (`live_tail`, `live_hold`), `model.rs` (`model_types`) and `screenshot.rs` (`screenshot_steps`) were split to
  stay under 500 lines.

## Validation

Gate of CLAUDE.md section 6 into a file; the `#[ignore]` suite once under `xvfb-run`; screenshots of the start tool picker in
Setup, a recorded run held at a manual `M6` with the picker open, the same run after `Continue` with another tool mounted, a
live grblHAL run held at `M6` and at `M0`.

# Plan: job setup in the app, part D (hzak, issue #51)

Branch `issue-51d-visual-pass`. Part D only (criteria 40 to 44): the visual and usability pass the customer asked for ("a bit more
visually appealing and easier to operate"). Fragen pke1 and 3bke stay at their defaults. First, as its own commit, issue #68
(the flaky kthx c11), which the simulator patch fixes.

## Affected crates

- `machsim-app`: `ui/theme.rs` (tokens, egui style, contrast), `ui/icons.rs` (painter icons, icon button), `ui/widgets.rs` (tabs,
  sections, number field), `ui/tool.rs` and `ui/tool_list.rs` (the Tools tab), `ui/setup.rs` and `ui/job.rs` (the Job tab), `ui/bar.rs`,
  `ui/chip.rs`, `ui/readout_panel.rs`, `ui/hold.rs`, `left_column.rs` (which tab, headless), `readout.rs` (chip text, travel note,
  the tool a hold would mount), `tool_pick.rs` (the mounted tool's label), `controls.rs` (keys `L`, `,` and `.`).
- `firmware-patches/grblhal-sim-event-tap.patch`: the stepper waits while a program line is on its way (issue #68).
- `docs/design-system.md` (new), `specs/hzak-job-setup-in-the-app/` (status, plan).

## Tasks

- [x] D0 Issue #68: reproduce 4 failures in 28 runs, find the cause, patch, 60 runs without a difference.
- [x] D1 Theme module with the tokens, the egui style, the contrast function; `docs/design-system.md` (criteria 40, 41).
- [x] D2 Tests first: tokens equal the table, no colour or text size outside the theme, contrast of every text pair, 24 px targets,
  nothing elided or cut or overlapping in the Job, Tools and G-code tabs of the three screens at 1280 x 800 and 1920 x 1080
  (criteria 40, 41, 42).
- [x] D3 `LeftColumn`: tabs Job, Tools and G-code, keys `P`, `L`, `G` (show the tab, hide the column when it is shown) (criterion 43).
- [x] D4 Icons drawn with the painter; the bar with icon buttons, tooltips with name and key, toggles shown by their background
  (criterion 43).
- [x] D5 Sections (Files collapsed once a job is loaded, Warnings only with warnings), one row per tool with the gauge in the hover
  card (criterion 43).
- [x] D6 The inconsistencies: the Tools tab names the tool in the spindle and, on its own row, what Continue mounts, the readout
  says so too; the travel note says which axis is how far outside and goes away when it is back; the chip names source and job.
- [x] D7 Default camera: the cutter is inside the framed box wherever it is (see Deviations).
- [x] D8 Screenshots before and after, looked at with the image viewer, two rounds of changes (criterion 44).

## Deviations from the spec (all Proposals, vetoable at the demo)

- **Three tabs, not two**: Job, Tools and G-code. The Job tab with the tool section as well was longer than the window at 1280 x 800;
  the tools are a tab of their own with `L`, and `C` (the tool in the spindle) shows it. The program tab exists only for a run with a program.
- **Tooltips show `,` and `.` for slower and faster**; the bracket keys still work. They sit under AltGr on a German keyboard.
- **The chip reads `Recorded · pine-sign •`** (source, job, unsaved dot), `Live · Setup · pine-sign`; without a job the machine's name
  stands where the job's would. Two earlier assertions of the `readout` tests that pinned `recorded: generic-3axis` follow it.
- **The G-code panel's `shown` flag and `width` moved into `LeftColumn`**; the 8s5x tests that read them ask the column instead
  (same assertions about what is shown).
- **The outside-the-travel line is computed from the position now**, not latched by the first `OutOfTravel` message: it names the
  axis and the distance and disappears when the axis is back. The stream is unchanged.
- **`--window <w>x<h>`** on `machsim-app` (test tooling) opens the window at another size, for the 1920 x 1080 picture.
- **Test tooling**: `--screenshot-key` knows `p`, `l` and `tab`.
- **One test file is longer than 500 lines**: `tests/all/visual_hzak.rs` (the window harness that reads texts back from the shapes
  and the part D tests); the other test files of the crate are longer still.
- **Two changed old assertions**: the 8s5x picture test (`s8s5x_c24`) looks for the accent fill of the theme and presses `g`; the
  `readout` tests expect the new chip text. Nothing was weakened.
- **The travel box is drawn at 35 percent** (ux-notes "3D"): `BOX` in `visuals.rs`.
- **Issue 68**: the cause was the planner's recalculation at a moment that depended on the host (adrs.md of kthx, dated note);
  0 differences in 60 runs after the fix against 4 in 28 before. The two runs of the test take twice as long now.

## Validation

Gate of CLAUDE.md section 6 into a file; the `#[ignore]` suite once under `xvfb-run`; screenshots before and after of the recorded
run with the Job tab, the Tools tab, the G-code tab during playback, a live run in Setup, a hold with the picker, the readout, the
bar, and a 1280 x 800 and a 1920 x 1080 window, in the session's scratchpad (`screens51d/`).
