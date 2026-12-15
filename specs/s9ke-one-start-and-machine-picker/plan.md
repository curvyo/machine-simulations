# Plan: one start, part A (s9ke, issue #69)

Branch `issue-69a-one-start`. Part A only (criteria 1 to 12). Parts B and C (idle server, stream format 8, start screen,
switching) are not touched. First commit on the branch fixes issue #74 (flaky `c19_reload`).

## Affected crates and files

- `machsim-server`: flag `--exit-on-stdin-eof` (`args.rs`, `main.rs`).
- `machsim-app` (still `bevy`, `bevy_egui`, `machsim-core` only; process, pipe and file code are `std`):
  - `cli.rs` the command line (`--serve`, `--server-bin`, `--`, conflicts), moved out of `main.rs`.
  - `server_child.rs` binary lookup, argument list, private 0700 folder, stale folders, spawn with the stdin lifeline, stop.
  - `server_log.rs` log folder and file name, keeping 20 files, the 500-line tail, the pump threads.
  - `server_state.rs` the note (`Outside`, `NotStarted`, `Missing`, `Starting`, `Running`, `Stopped`) and the cards that follow.
  - `server_host.rs` the owned server as one value (start, poll, restart, shutdown) without Bevy.
  - `server_plugin.rs` Bevy glue: keys `Enter` and `Shift+L`, the link's socket, the note in `Sim`.
  - `ui/server.rs` the cards, the dimmed view, the Server log drawer. `net.rs`: the link's target can change.
  - `screenshot_card.rs`: `--screenshot-card <png>` for the pictures of the cards.
- Docs: `README.md` (one command), spec status, this plan.

## Tasks

- [x] T0 #74: c19 waits for the answer's last message instead of a fixed 800 ms (own commit, `Closes #74`).
- [x] T1 Server flag `--exit-on-stdin-eof`, test first (criterion 7).
- [x] T2 `cli.rs`: flags, conflicts, exit 2 with one line (criteria 2 flag, 4).
- [x] T3 `server_child.rs` and `server_log.rs`, tests with a fake server script (criteria 1, 2, 3, 8).
- [x] T4 `server_host.rs`, `server_state.rs`: Starting, Running, Stopped, Restart, shutdown (criteria 5, 10, 2 state).
- [x] T5 Process tests with the real server and the stand-in: window closed, SIGKILL of the app, two apps (criteria 1, 3, 5, 6).
- [x] T6 Bevy glue, chip, cards, drawer, keys (criteria 9, 10, 11); layout test, screenshots.
- [x] T7 Criterion 11 (the format message names the binary), criterion 12 (`cargo tree`), README, gate, ignored suite.

## Verification

- Tests: `machsim-app/tests/all/server_s9ke.rs` (criteria 1 to 6, 8 to 12; names carry the numbers), `server_ui_s9ke.rs`
  (keys, buttons, the cards and the drawer in a headless 1280 x 800 window), `machsim-server/tests/all/lifeline_s9ke.rs`
  (criterion 7). Criterion 12 is a test of `Cargo.toml`'s dependencies.
- Pictures: `machsim-app --screenshot-card <png> [--screenshot-key enter|log]` waits for a card that stays (No server,
  Server stopped), presses the keys and saves one picture; the pictures of the review were made with it.

## Deviations (Proposals)

- Key of the Server log drawer: `Shift+L` (the spec's `L` is the Tools tab since hzak part D).
- SIGINT and SIGTERM to the app are not caught (no signal dependency in the app): the process ends, its stdin closes and
  the server stops itself through the lifeline; the 5 s wait then kill applies to closing the window.
- Until part B, the idle server does not exist: Start server on the No server card starts `machsim-server` with no run
  flags, which exits with its usage; the app shows that as the Server stopped card (log, Restart).
- Log file times are UTC (no time zone database without a dependency).
- The drawer is resizable by dragging its edge (6 to 30 lines); `Shift+L` and the card's Show log button open it.
- Both outputs of the server go through one pipe, so the log keeps the order the server wrote them in.
- Log lines are the server's stdout and stderr only; a healthy server writes none yet, so the drawer of a running server
  shows only the path (the server does not print "listening" lines; adding them is a change of its output for part B).
- The Server stopped card shows the whole last line (wrapped); the drawer has all lines.
