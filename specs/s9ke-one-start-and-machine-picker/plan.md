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

- [x] T1 core: format 9 messages, `Open`, `Hello.run/controllers/programs`, round trips (s9ke 14, 2vw2 25)
- [x] T2 core: shape checks of `Open` (s9ke 19 first half, 2vw2 27 first half), recent file text (s9ke 34, 2vw2 30)
- [x] T3 server: the idle server, `Hello.source none`, `Catalog`, refused controls (13)
- [x] T4 server: `Hello.controllers` (15, 2vw2 25), `Hello.programs` and `config/programs/` (16)
- [x] T5 server: `Open` of a recording (17), of a program (18), of a catalog machine (23), the job (22)
- [x] T6 server: refusals that change nothing (19, 2vw2 27), `running` and the end of the old run (20)
- [x] T7 server: an idle server survives a failed run (21); `Open` with `sender` (2vw2 26)
- [x] T8 app: model of `Catalog`, `Hello.run`, `controllers`, `programs`, `Error open` (24, 95sn 24)
- [x] T9 app: machine rows, order, search, filters, disabled rows (26 to 29; 95sn 21, 22)
- [x] T10 app: details and tags, controller and pace, play list, sender fields, summary, `Open` message (30 to 33, 2vw2 28, 29)
- [x] T11 app: recent setups (34, 2vw2 30), keys and focus order (35, 2vw2 31, 32), Start server and `--serve` (25)
- [x] T12 app: drawing (the three columns, the footer), layout test at 1280 x 800
- [x] T13 screenshots (36), README, `config-formats.md`, cross-notes, gate, ignored suite

## Verification

Tests: `machsim-core/tests/all/stream_s9ke.rs`, `machsim-server/tests/all/idle_s9ke.rs` and `open_s9ke.rs` (stand-in or
recorded fixtures; Unix socket paths short), `machsim-app/tests/all/start_s9ke.rs`, `start_ui_s9ke.rs`. Pictures: the
`screenshot::` tests (stand-in when the firmware is missing) and `--screenshot-start`.

## Deviations (Proposals)

- A machine file's row has no work area (`Hello.available.machines` carries names only, spec: the stream's `available` stays
  as it is); the details of a file show the area only for the machine the server runs. The area filter drops a file.
- Laser entries are listed and disabled (their `why_not` is the tooltip); the picture of "a laser selected" is made with the
  `machine:` step, which a click cannot do.
- Ctrl+O shows the screen over a run that is not running or held and chooses its setup; the one-`Configure` shortcut and the
  chip naming the setup (part C) are not built. The chip names the controller after the machine for a sender run only.
- The job is not chosen on the start screen (spec: a job other than through a recent setup is out); a recent setup keeps its
  job and `Open` sends it.
- `Open` after which the server has a live setup sends `LiveState setup` after `Hello` (the criteria say it follows).
- A sender `Open` on the address the old sender source holds takes its ports over: with the same pty choice the bound ports
  stay, the new firmware starts while the old one still runs (each run has its own working folder) and the old one is
  powered off by the replace, so a refusal changes nothing. Any other address is bound new before the old run ends.
- Stream numbers: `Hello.run.pace` is `real_time` for a recording (no pace there).
- `machsim-ctl run` still refuses a catalog machine on another controller; `machsim-server` runs it (Frage z7h6, A). The two
  tests of 95sn criterion 18 that asserted the server's refusal were removed; `z7h6_a_catalog_machine_runs_on_another_...`
  replaces them.
- Screenshots of the No server and the Server stopped card (criterion 36) are those of part A (`--screenshot-card`).
- Modules over 500 lines: `machsim-app/src/model.rs` (was 521, now a few lines more, the folded stream).
- Functions over ~60 lines and modules over ~500 lines that remain (2026-12-16, review): `machsim-server/src/args.rs`
  `parse` (the flag table is one `match`; its size is the number of flags, a split would only move arms), `machsim-server/src/setup.rs`
  (510 lines, the request, its loading and the values of one setup; no second responsibility to cut off), `machsim-app/src/model.rs`
  (the folded stream, see above). `execute` and `live` no longer grow: the recorded load, the sender start and the `Open`
  refusal are shared with the flags path.
