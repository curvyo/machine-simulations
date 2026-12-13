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

- [ ] A1 Core job values, validation, cell, work zero, TOML reader and writer (criteria 1, 2, 3).
- [ ] A2 Stream format 6 messages and `Hello.job` (criteria 5, 6).
- [ ] A3 Server: `--job`, precedence, `Hello.config.job`, live with a job (criteria 4, 5, 11).
- [ ] A4 Server: `SetJob`, `NewJob`, `Configure.job`, `SaveJob` (criteria 7, 8, 9, 10, 17).
- [ ] A5 Example jobs and `docs/config-formats.md` (criterion 1).
- [ ] A6 App model, number fields and history as pure code (criteria 12, 13, 19).
- [ ] A7 Picking, handles, drag and snapping as pure functions (criteria 14, 15, 16).
- [ ] A8 Selection state, keys, nudge, Esc (criteria 14, 18).
- [ ] A9 Job panel, dirty guard, save and save as, live and disconnected states (criteria 12, 13, 20, 21).
- [ ] A10 Screenshot run and UI review against `ux-notes.md`.

## Validation

Gate of CLAUDE.md section 6 into a file; the `#[ignore]` suite once under `xvfb-run`; screenshots of the Job panel
with the example job, the selected stock, after a drag, after a resize and with an invalid value.
