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
- **Test tooling**: `machsim-app --screenshot-job <step>` (`select`, `move:x,y`, `resize:l,w`, `ghost:x,y`,
  `type:<field>=<text>`) makes the job edits of a screenshot run.

## Validation

Gate of CLAUDE.md section 6 into a file; the `#[ignore]` suite once under `xvfb-run`; screenshots of the Job panel
with the example job, the selected stock, after a drag, after a resize and with an invalid value.
