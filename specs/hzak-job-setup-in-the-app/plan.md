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
