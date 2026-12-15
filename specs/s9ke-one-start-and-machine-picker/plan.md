# Plan: the start screen, s9ke part B with 2vw2 part B and 95sn part C (issue #69, #75, #70)

Branch `issue-69b-start-screen`. Part A is built (PR #76, plan kept at the end of this file's history). This plan builds
**s9ke criteria 13 to 36** (Part B: the start screen), **2vw2 criteria 25 to 32** (Part B: on the start screen) and
**95sn criteria 21 to 24** (Part C: app, read as the notes above them say: they are s9ke 26 to 31 and 36). Part C of s9ke
(37 to 42) is not built; the little of it that criterion 24 names (Ctrl+O shows the screen over a run) is built without
its prefill. Stream format 9 (next free; 2vw2 part A took 8). Fragen 0ewc, z7h6, 8v8j, xfdn, ge7s, dhmw, mea6: default A.

## Affected crates and files

- `machsim-core`: `stream` (`Source::None`, `RunInfo`, `ControllerInfo`, `Programs`, `SenderRequest`, `ClientMessage::Open`,
  `ErrorCode::Open`, `Hello.run/controllers/programs`, format 9), `open` (the request's shape checks, pure), `recent`
  (the recent setups file as text, pure), `Playback::idle`.
- `machsim-server`: `args` (no run flags is the idle server), `host` (the source that `Open` replaces), `open` (checks and
  building the new source), `idle` (the idle session), `controllers` (the lookup as `Hello.controllers`), `files`
  (`programs/`), sessions return an outcome instead of ending the connection.
- `machsim-app` (still `bevy`, `bevy_egui`, `machsim-core`, `signal-hook`): `start_data` (what `Hello` and `Catalog` told),
  `start_screen` (state and actions, pure), `start_machines` (rows, search, filters, details, pure), `start_open` (the
  controller and play choice, the sender fields, the `Open` message, pure), `recent_file` (the file in
  `$XDG_STATE_HOME/machsim/`), `start_plugin` (Bevy glue: keys, send, close, remember), `ui/start*` (thin drawing),
  `screenshot_start` (`--screenshot-start`, the steps a person takes).
- `config/programs/` (examples), docs: `README.md` (start with the app alone), `docs/config-formats.md` ("Programs"),
  cross-notes in the three specs, `specs/README.md` (format 9).

## Tasks (test first; each names its criteria)

- [ ] T1 core: format 9 messages, `Open`, `Hello.run/controllers/programs`, round trips (s9ke 14, 2vw2 25)
- [ ] T2 core: shape checks of `Open` (s9ke 19 first half, 2vw2 27 first half), recent file text (s9ke 34, 2vw2 30)
- [ ] T3 server: the idle server, `Hello.source none`, `Catalog`, refused controls (13)
- [ ] T4 server: `Hello.controllers` (15, 2vw2 25), `Hello.programs` and `config/programs/` (16)
- [ ] T5 server: `Open` of a recording (17), of a program (18), of a catalog machine (23), the job (22)
- [ ] T6 server: refusals that change nothing (19, 2vw2 27), `running` and the end of the old run (20)
- [ ] T7 server: an idle server survives a failed run (21); `Open` with `sender` (2vw2 26)
- [ ] T8 app: model of `Catalog`, `Hello.run`, `controllers`, `programs`, `Error open` (24, 95sn 24)
- [ ] T9 app: machine rows, order, search, filters, disabled rows (26 to 29; 95sn 21, 22)
- [ ] T10 app: details and tags, controller and pace, play list, sender fields, summary, `Open` message (30 to 33, 2vw2 28, 29)
- [ ] T11 app: recent setups (34, 2vw2 30), keys and focus order (35, 2vw2 31, 32), Start server and `--serve` (25)
- [ ] T12 app: drawing (the three columns, the footer), layout test at 1280 x 800
- [ ] T13 screenshots (36), README, `config-formats.md`, cross-notes, gate, ignored suite

## Verification

Tests: `machsim-core/tests/all/stream_s9ke.rs`, `machsim-server/tests/all/idle_s9ke.rs` and `open_s9ke.rs` (stand-in or
recorded fixtures; Unix socket paths short), `machsim-app/tests/all/start_s9ke.rs`, `start_ui_s9ke.rs`. Pictures: the
`screenshot::` tests (stand-in when the firmware is missing) and `--screenshot-start`.

## Deviations (Proposals)

(filled in as they come up)
