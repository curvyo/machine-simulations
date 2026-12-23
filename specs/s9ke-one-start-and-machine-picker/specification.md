# One start and the machine picker: the app starts its own server, the setup is chosen in the app

Status: Done (part A: PR #76, part B: PR #79, part C: PR #102); Fragen 0ewc, z7h6 and 8v8j built with default A
Priority: Must
Origin: Customer (issue #69, 2026-12-15). Proposals: the idle server and the `Open` message, the private socket, the stdin
lifeline, the log files, the `programs/` folder, the recent setups file, the provenance tags, the layout of the start screen

Issue: https://github.com/curvyo/machine-simulations/issues/69. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on (Done): [b9zd](../b9zd-server-and-3d-view/specification.md) (server, app, socket, reconnect),
[ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (config files, `Configure`),
[hzak](../hzak-job-setup-in-the-app/specification.md) parts A to C (jobs, live Setup state, Start/Stop, stream format 6).
*(2026-12-16: qrdr parts A and B are built: a laser entry is `runnable` with `why_not` null, so its row is enabled by the
picker as it is without an app change, and `Hello.available.laser_machines` puts each machine file's kind in the Kind filter,
so a laser file counts as Laser; the criteria below that say "a laser until qrdr part B" are history.)*
Depends on (open): hzak part D (theme tokens, tabs; parts B and C of this spec use them); issue #70, "the machine catalog"
(catalog entries in the picker; without it the picker lists the local machine files only); issue #71 (laser machines; until
then laser entries are listed but cannot be chosen).
UX: [ux-notes.md](ux-notes.md). Decisions: [adrs.md](adrs.md).
Cross-spec note (architect, 2026-12-14): issue #70 is spec [95sn](../95sn-machine-catalog-from-the-open-database/specification.md),
#71 is [qrdr](../qrdr-laser-cutter-support/specification.md); the shared rules are in
[95sn's adrs.md](../95sn-machine-catalog-from-the-open-database/adrs.md) ("Cross-spec note"). Changed here: stream format 8
(95sn takes 7); a machine is one string (file stem or `db:<id>`), also in `Open`; `Catalog` is 95sn's message (with `facts`,
`runnable`, `why_not`; no `error`, the snapshot is compiled in); the tag "default" is `assumed`; this spec's start screen is
also 95sn's part C picker; the test catalog uses real snapshot entries.
Cross-spec note (architect, 2026-12-15): issue #75 is spec [2vw2](../2vw2-sender-mode-and-server-file/specification.md), a third
source **sender** (the controller runs, nothing is played, an outside sender connects over TCP or a pty). Its part A is
is built before this part B and took the next stream format (8, on its branch `issue-75a-sender-source`), so this part B's format becomes 9 (next free at merge);
its part B is built inside this part B and adds to it: `Open` gains `sender: { tcp, pty, open_to_network }` and exactly one of
`program`, `recording`, `sender` (criteria 19 and 32 read so); `Hello.run.sender` (the request; `program` and `recording`
null); `Hello.controllers[].sender` (grblhal, fluidnc true); an `Open` with `sender` turns the controller on at once
(`LiveState setup` with a running firmware, unlike criterion 18); the start screen's Program section is "Play" with
"Nothing: a sender connects" first and the sender port fields (2vw2 criteria 25 to 32 and its ux-notes); `recent.toml`
keeps the sender request.

Dated note (2026-12-15, implementer, Proposal): `L` is the Tools tab since hzak part D, so the Server log drawer opens
with `Shift+L` (criteria 9 and 10 and the ux-notes say `L` for it; read them so). Until part B brings the idle server,
Start server on the No server card starts `machsim-server` without run flags, which exits with its usage and shows as the
Server stopped card.

## Goal

Today a simulation needs two programs in two terminals: `machsim-server` with the machine, the controller and the program
on its command line, then `machsim-app`. After this spec one command or one click is enough: the app starts its own server
when asked, shows a start screen where the customer picks a machine (searching and filtering the machine catalog and the
local machine files), a controller and a program or a recording, and opens it. The server is told what to run by
messages; it is started again only when it has stopped. Later the customer switches machine, controller or program from
the app without touching a terminal.

## Users

- A maker who wants to see their own machine (a LongMill, a 3018, a laser later) run a program, without learning the
  server's flags.
- A developer who starts the app and its server in one command from a checkout, and finds the server's log when something
  fails.

## What exists today (read from the code on `main`, 402442e; nothing run)

- `machsim-server` needs `--events <file>` or `--live --gcode <file>`; the source, the controller, the firmware path, the
  speed and the config folder are fixed for the process (`machsim-server/src/args.rs`, `main.rs`). Machine, tools,
  material and job change at run time through `Configure` and `SetJob`; a live run survives many Start/Stop cycles (hzak).
- `Hello` does not carry the controller, the program path or a list of programs or controllers.
- `machsim-app` takes `--socket` (default `$XDG_RUNTIME_DIR/machsim.sock`, else `/tmp/machsim-<uid>.sock`), retries every
  second and shows "No server at <socket>"; it has no code that starts a process.
- The server logs to stderr only; a failed live run makes it exit after 3 s.
- A machine file has no controller and no kind; only grblHAL supports the tool setter, the touch plate and holds.

## Parts (each is a demo; build in this order)

- **Part A: one command.** `machsim-app --serve -- <server flags>` starts the server as the app's child on a private
  socket, stops it when the app closes or dies, writes its output to a log file and shows the log in the app; a stopped
  server is shown and can be started again. Demo: `machsim-app --serve -- --live --gcode tests/fixtures/grblhal-3axis.nc
  --job pine-sign`, Start, `L` shows the log, the window closed, no server or firmware process left; then the same with
  the server killed by hand, the card, Restart.
- **Part B: the start screen.** The idle server (no run until told), stream format 9 (`Open`, `Hello.run`,
  `Hello.controllers`, `Hello.programs`; `Catalog` is 95sn's format 7), the "No server" card with Start server, the start screen with recent
  setups, the machine list with search and filters, the details with sourced and default values, the controller, the
  program or recording, Open. Demo: `machsim-app` with nothing running, Start server, type "longmill 30", pick grblHAL and
  `plate-at-job.nc`, Open, Start; close the app, start it again, open the same setup from the recent list with one key.
- **Part C: switching later.** The chip names the setup and opens the start screen prefilled (Ctrl+O); the Files
  section's machine choice opens the same picker; changing only the machine keeps the job. Demo: a recorded run on
  `hobby-router` switched to `atc-router` and to a catalog machine; a live run in Setup switched from grblHAL to LinuxCNC.

## Scope

In:
- **App flags** (Proposal): `--serve` starts the app's own server; everything after a `--` is passed to it unchanged
  (`machsim-app --serve -- --events x.events.txt.gz --machine atc-router`); without flags after `--` the server starts idle
  (part B). `--server-bin <path>` names the server binary; default: `machsim-server` in the folder of the app's own
  executable. `--socket` and `--serve` exclude each other; a `--socket` in the passed flags is refused (the app owns it).
- **The child** (Proposal; ADR note in [adrs.md](adrs.md)): a private folder `$XDG_RUNTIME_DIR/machsim-app-<pid>/` (else
  `/tmp/machsim-app-<uid>-<pid>/`), mode 0700, socket `server.sock` in it; the default socket is never used by an owned
  server. The child's stdin is a pipe from the app and it runs with the new server flag `--exit-on-stdin-eof`: when the
  pipe closes (the app ended in any way, also SIGKILL) the server stops as on SIGTERM. The app connects every 50 ms while
  the child lives, for at most 15 s.
- **Shutdown**: closing the window, SIGINT or SIGTERM to the app closes the child's stdin, waits up to 5 s, then kills
  it; the private folder is removed. At start the app removes `machsim-app-*` folders of its user whose pid is not alive.
- **Logs**: the child's stdout and stderr go to `$XDG_STATE_HOME/machsim/logs/server-<YYYYMMDD-HHMMSS>-<pid>.log` (else
  `~/.local/state/machsim/logs/`); at most 20 log files are kept, the oldest removed at start; the app keeps the last 500
  lines and shows them in the Server log drawer (`L`). Firmware output stays where it goes today (out of scope).
- **Stopped server**: when an owned child exits, the app shows how (exit code or signal) and offers Restart server, which
  starts it with the same flags and, for an idle server, sends the last `Open` again.
- **Idle server** (Proposal): `machsim-server` without `--events` and `--live` binds its socket and waits for `Open`. Its
  `Hello` has `source` `none`, `run` null, `controls` empty, and the configuration of its flags as today. A server started
  idle never exits because a run failed: it sends the `Error`, drops the run and sends a `Hello` with `source` `none`. A
  server started with `--live` keeps today's exit on failure.
- **Stream format 9** (2026-12-16: was planned as 8; 2vw2 part A took 8; the next free number at merge, [specs/README.md](../README.md)):
  - `Hello.source` gains `none`. `Hello.run`: null, or `{ source, controller, program, recording, pace }` (controller
    `grblhal`, `linuxcnc`, `fluidnc`, `g2core` or null for a recording; program and recording as given in `Open` or on the
    command line; pace `real_time` or `fast`).
  - `Hello.controllers`: `{ name, available, reason }` for grblhal, linuxcnc, fluidnc, g2core in this order; `available` is
    whether the server's firmware lookup finds that controller's program now; `reason` (when not) names the missing path
    and the build script. Also per controller `pace` (`free`, `fast_only`, `real_time_only`) and `setup` (bool: holds,
    work zero, setter and plate work; true for grblhal only).
  - `Hello.programs`: `{ gcode, recordings }`, the file names in `<config>/programs/` (not in subfolders), sorted: G-code
    `*.nc`, `*.ngc`, `*.gcode`, `*.tap`; recordings `*.events.txt`, `*.events.txt.gz`.
  - `Catalog` as spec 95sn defines it (format 7, sent once per connection right after `Hello` and its `Program` lines):
    `snapshot` and `entries`, each with `id` (`db:<id>`), name, vendor, kind, controller, `stand_in`, work area, `sources`,
    `runnable`, `why_not` and `facts` (every value with its origin `vendor`, `own`, `assumed` or `unstated`, the source's
    title, `at` and URL). The idle server sends it too. (2026-12-14: replaces `supported` and `error`; the snapshot is
    compiled in, so it is never missing.)
  - Client `Open { machine, controller, program, recording, pace, job }`: `machine` is a string as everywhere (2026-12-14):
    a name of `available.machines` or `db:<id>`; exactly one of `program` (live; needs `controller`) and `recording`; a
    file is a name in `programs/` or an absolute path; `pace` optional (default `real_time`, ignored where the controller
    fixes it); `job` optional (missing: the current job values are kept and applied to the new setup, as `Configure` does).
    `Configure.machine` takes `db:<id>` (95sn).
  - Error code `open`; `Open` during a live run that is running or held answers `running` (hzak).
- **Open** on any server (idle or started with flags): the server checks everything first (files, catalog id,
  controller available, the controller's constraints of `args.rs` and `live.rs`, such as a machine with a setter or plate
  needs grblHAL); if a check fails nothing changes. Otherwise it drops the current run (a firmware process ends) and
  sends `Hello`, `Reset`, the whole grid and `State` paused at 0 (recorded) or `LiveState setup` (live, hzak criterion 22),
  as a client of a server started with the matching flags would see.
- **App**: the "No server" card, the start screen, the chip and the Files section's machine choice (Part C), the Server
  log drawer, the Server stopped card; recent setups in `$XDG_STATE_HOME/machsim/recent.toml` (at most 8; the app's own
  file, Proposal); see [ux-notes.md](ux-notes.md).
- **Examples**: `config/programs/` with copies of `tests/fixtures/grblhal-3axis.nc`, `m0-change.nc`, `plate-at-job.nc`,
  `3axis-lines.events.txt.gz` and `3axis-fast-a.events.txt.gz`; a "Programs" section in `docs/config-formats.md`; the
  app's flags and the log place in `README.md`.

Out:
- Linking the server into the app (ADR 0nvx: separate processes), a server on another machine, a web client.
- A native file dialog (Frage 8v8j, default: a list of `programs/` and a path field), editing or saving programs, folders
  inside `programs/`.
- The catalog's contents, its update and its mapping to a machine (issue #70); laser machines and their simulation
  (issue #71); new controllers (Masso, RRF, Marlin and others have their own issues and are not in the controller list
  until they run).
- Tools and material on the start screen: they keep their current choice and change in the Job tab (hzak); a job chosen
  on the start screen other than through a recent setup.
- Firmware output in the log (it goes to null today), log levels, sending logs anywhere.
- Several apps on one server (one client at a time, b9zd), several servers in one app.
- Settings of the app other than the recent setups (window size, theme); anything leaving the machine.

## Acceptance criteria

Expected values come from this spec and the example files, not from the code. App tests run headless (Bevy
`MinimalPlugins`, no window) or call the child and lookup functions directly; server tests use the stand-in and recorded
fixtures as in b9zd and hzak; tests that need a built firmware are `#[ignore]` (nightly). Process tests check by pid and
`/proc`, and wait at most the times named here.

Part A: one command

1. Given `machsim-app --serve -- --events tests/fixtures/3axis-lines.events.txt.gz --machine atc-router`, then the app
   starts one `machsim-server` child whose arguments are `--socket <private>/server.sock --exit-on-stdin-eof` followed by
   the passed flags in their order, connects, and receives the same `Hello` as a client of a server started by hand with
   these flags and that socket.
2. Given `--server-bin /x/machsim-server`, then that binary is started; without it, the binary next to the app's own
   executable; given neither exists, then the app opens its window with "machsim-server not found: <path>" in the error
   colour in the chip and starts nothing (a test of the lookup function and of the model's state).
3. Given an owned server, then the private folder exists with mode 0700, `server.sock` lies in it, the default socket path
   was neither created nor removed, and two apps started with `--serve` at once each connect to their own server.
4. Given `machsim-app --socket a --serve`, or `--serve -- --socket b`, then the app exits 2 with one line naming the
   conflict and the usage, and starts nothing.
5. Given an owned live server with the stand-in running a program, when the window is closed, then within 6 s neither the
   server process nor the stand-in exists and the private folder is gone.
6. Given an owned server, when the app is killed with SIGKILL, then within 6 s the server and its firmware have stopped
   (its stdin closed) and its socket file is gone; the next app start removes the dead app's private folder.
7. Given `machsim-server --events <f> --exit-on-stdin-eof` with stdin closed after the first client connected, then the
   server ends as on SIGTERM (exit 0, socket removed); without the flag a closed stdin changes nothing (today's behaviour).
8. Given an owned server, then its stdout and stderr lines are in a new file `server-<YYYYMMDD-HHMMSS>-<pid>.log` under
   `$XDG_STATE_HOME/machsim/logs/` (a test sets `XDG_STATE_HOME`; unset, `~/.local/state/machsim/logs/`); given 25 old log
   files there, then 20 files remain after the start (the newest ones, the new file included).
9. Given an owned server that wrote 600 lines, when `L` is pressed, then the Server log drawer shows the last 500 in order,
   the log file's path as selectable text and a Copy path button; `L` again hides it; given a server the app did not
   start, then the drawer shows "Server started outside the app" and no path.
10. Given an owned server that exits (killed by a test, or a failed live run of a server started with `--live`), then the
    chip shows "Server stopped (exit code 1)" or "Server stopped (signal 9)" in the error colour and a card with Restart
    server (Enter) and Show log (`L`); Restart starts a child with the same flags, and the app connects to it.
11. Given an owned server whose `Hello` has another `format_version`, then the message of b9zd criterion 25 names the
    server binary's path in addition.
12. Given the workspace, then `machsim-app` still depends on `bevy`, `bevy_egui`, `machsim-core` and `signal-hook` only
    (`cargo tree -p machsim-app --depth 1 -e normal`); process, pipe and file code use `std`.
    (2026-12-15, lead, Proposal: `signal-hook` added for SIGTERM, MIT OR Apache-2.0, already in the tree through
    `machsim-server`; reasons in the lead proposals of [adrs.md](adrs.md).)

Part B: the start screen

13. Given `machsim-server --config config` (no `--events`, no `--live`), then it binds the socket and sends `Hello` with
    `source` `none`, `run` null, `controls` `[]`, `available` as today, `controllers`, `programs` and then `Catalog`;
    `Play`, `Seek`, `Start` answer `Error unsupported`; `Configure`, `SetJob` and `SaveJob` work as for a recorded run
    without the restart of the run.
14. Given every format 8 message (`Hello` with `source` `none`, `run`, `controllers`, `programs`; `Open` with a file name
    and with `db:<id>`; `Error open`), when encoded and decoded, then the result equals the original, one line each; a
    format 7 `Hello` fails naming 8 and 7; the `Position`, `StockDelta`, `Tool` and `ToolChange` messages of
    `3axis-fast-a` and `3axis-lines` are byte-identical to format 7 (numbers as planned; the previous one if the order
    changes).
15. Given a firmware lookup that finds only the grblHAL simulator (a test folder as the working directory and no
    build in the checkout's fallback path, or the lookup's test seam), then `Hello.controllers` lists grblhal available,
    and linuxcnc, fluidnc and g2core not available, each with a `reason` naming the path searched and
    `scripts/build_<name>.sh`; `pace` is `free`, `real_time_only`, `fast_only`, `fast_only` and `setup` true only for
    grblhal.
16. Given the shipped `config/programs/`, then `Hello.programs.gcode` is `grblhal-3axis.nc`, `m0-change.nc`,
    `plate-at-job.nc` and `recordings` is `3axis-fast-a.events.txt.gz`, `3axis-lines.events.txt.gz`; a file in a subfolder
    and a `notes.txt` are not listed; without the folder both lists are empty and nothing fails.
17. Given an idle server and `Open { machine: "atc-router", recording: "3axis-lines.events.txt.gz" }`, then it
    sends `Hello` (source `recorded`, `run.recording` as given, `config.machine` `atc-router`), `Reset`, the whole grid and
    `State` paused at 0, and `Play` at `Speed max` gives the same messages as a server started with `--config config
    --machine atc-router --events config/programs/3axis-lines.events.txt.gz`.
18. Given an idle server and `Open { machine: "probe-router", controller: "grblhal", program: "plate-at-job.nc",
    job: "probe-demo" }` (stand-in), then `Hello` has source `live`, `run.controller` `grblhal`, `run.pace` `real_time`,
    `LiveState setup` follows, no firmware process exists until `Start`, and `Start` behaves as hzak criterion 23.
19. Given each of: an unknown machine name, an unknown `db:` id (95sn's text), a laser entry before qrdr part B (95sn's
    laser text), a missing program, both `program` and `recording`,
    neither, `program` without `controller`, `controller` with `recording`, a controller that is not available,
    `fluidnc` with `probe-router` (a setter needs grblHAL), a relative path that is not a name in `programs/`, then the
    answer is one `Error open` naming the field and the reason, and the run before is unchanged (the next `Play` or `Start`
    gives the old stream).
20. Given a live run that is running or held, then `Open` answers `Error running` ("stop the run to change the setup");
    given a live run in `setup` or `ended` with a firmware process, then after a valid `Open` that process is gone within
    5 s and the new `Hello` follows.
21. Given a run opened by `Open` on an idle server whose firmware exits early (stand-in `dies-late.nc`), then the client
    gets the `Error`, then `Hello` with `source` `none`, and the server process keeps running; a server started with
    `--live` exits as today (b9zd, yq50 criteria unchanged).
22. Given `Open` without `job` after `SetJob` made the job dirty, then the new `Hello` carries the edited job values
    (dirty) applied to the new machine as hzak's lead proposal for `Configure` says; given `Open` with `job`, then that job
    is loaded.
23. Given the catalog (95sn) and `Open { machine: "db:sienci-longmill-mk2-30x30" ... }`, then `Hello.config.machine` is
    `db:sienci-longmill-mk2-30x30` and `Hello.machine` is 95sn's mapping of that entry (its criterion 4). (2026-12-14: the
    "no catalog" case is gone, the snapshot is compiled in.)
24. Given the app connected to a server whose `Hello.run` is null, then the start screen is shown over the dimmed view;
    given a run, it is not shown until Ctrl+O; the view keys of b9zd do nothing while it is shown.
25. Given `machsim-app` without flags and no server at the default socket, then the chip shows "No server at <path>" and
    the No server card shows Start server (Enter); pressing it starts an idle owned server on a private socket and the start
    screen follows; while the card is shown the app keeps trying the default socket every second and connects to a server
    that appears there (Frage 0ewc, default A). `machsim-app --serve` without passed flags opens the start screen directly;
    `machsim-app --socket <path>` shows the card without Start server.
26. Given a test `Catalog` of three snapshot entries (2026-12-14: real values; a grbl CNC "Sienci LongMill MK2 30x30
    (LongBoard)" by Sienci Labs, 810 x 855 mm; a grblhal CNC "Sienci AltMill 4x8" by Sienci Labs, 1265 x 2460 mm; a grbl
    laser "Creality Falcon2 22W" by Creality, 400 x 415 mm, `runnable` false) and the three shipped machine files, then the machine list has six rows: the files first (A to Z), then the catalog by vendor and
    name; the header says "6 machines".
27. Given the list of criterion 26, when "sienci 30" is typed, then only "LongMill MK2 30x30" remains (every word must
    match the name, the vendor or the id, case ignored); when the search is emptied, all six return; Esc in a non-empty
    search empties it, Esc in an empty one closes the screen when a run exists.
28. Given Kind Laser, then one row; Kind CNC and Vendor "Sienci Labs", then two; Controller grblHAL, then the AltMill and
    the three files (a file has no controller and matches any; it counts as CNC until qrdr puts each file's `kind` in
    `Hello`); work area at least X 1000, then the AltMill only; the
    header says "1 of 6 machines"; with no match the list shows "No machine matches" and Clear filters, which resets
    search and filters.
29. Given an entry with `runnable` false (a laser until qrdr part B), then its row is drawn disabled with its `why_not` as
    the tooltip and cannot be chosen; Kind Laser still lists it; with `runnable` true the row is enabled, with no app change.
30. Given the LongMill selected, then the details show name, vendor, kind, controller, work area, Z travel and every other
    value the catalog gives, each with its provenance: a vendor value with a tag naming its source id (hover: the
    source's title, `at` and URL; the same for `own`), a value the simulator fills in (origin `assumed`) with the tag
    "assumed" in the secondary colour, an `unstated` one as "-"; a machine file's values carry the tag "file". The rows are
    the entry's `Catalog` `facts`.
31. Given the LongMill (controller `grbl`) selected, then the Controller section preselects grblHAL with the label
    "grblHAL (for GRBL)" and the state "machine's"; LinuxCNC, FluidNC and g2core follow, unavailable ones disabled with the
    state "not built" and their `reason` as tooltip; Recording is the last row; Pace (Real time, Fast) is shown for grblHAL
    only, the others show their fixed pace.
32. Given a controller chosen, then the Program section lists `programs.gcode`; given Recording, then
    `programs.recordings`; a Path field takes an absolute path; Open is enabled only when a machine, a controller or
    Recording, and a file are chosen, and its line left of it names the setup ("grblHAL · plate-at-job.nc").
33. When Open (or Enter) is pressed, then exactly one `Open` with the chosen values is sent, the button shows "Opening"
    and is disabled until the answer; at the next `Hello` with a run the screen closes and the view frames the machine; at
    `Error open` the server's text is shown above the Open button in the error colour and the field it names is marked.
34. Given a successful Open, then `recent.toml` under `$XDG_STATE_HOME/machsim/` lists that setup first (machine
    as `Open` names it, controller or recording, file, job, pace), at most 8 entries, an equal setup moved to the top; the Recent
    column shows them, newest first; Enter on one sends its `Open` at once; a recent setup whose machine or file is not in
    the server's lists is drawn disabled with the tooltip naming what is missing; an unreadable `recent.toml` gives an
    empty list and is replaced at the next successful Open.
35. Given the start screen, then Tab moves through Recent, Search, the filters, the machine list, Controller, Program,
    Open in this order; `/` focuses the search; Up and Down move in the focused list; typing a letter in the machine list
    goes to the search; Enter opens when Open is enabled; a key test lists the whole key map without duplicates (8s5x
    criterion 23).
36. Given the nightly screenshot run at 1280 x 800, then PNGs exist of the start screen with the test catalog filtered to
    CNC, of the No server card and of the Server stopped card with the log drawer open, and the tester views them against
    the sketches in [ux-notes.md](ux-notes.md); no label is clipped (the layout test of hzak criterion 42).

Part C: switching later

37. Given a run, then the chip shows the machine's name, the controller ("Recording" for a recording) and the file
    ("Recorded · atc-router · 3axis-lines.events.txt.gz"); clicking it or Ctrl+O opens the start screen with the current
    machine, controller, file and pace chosen and the search focused; Esc closes it and sends nothing.
38. Given the start screen opened from a run and only the machine changed, when Open is pressed, then one `Configure {
    machine }` is sent (a file name or `db:<id>`), not `Open`; a recorded run restarts at 0 (ed3f criterion 18), a live
    run in `setup` or `ended` gets the new machine, and the job's values are kept (dirty when they changed).
39. Given the controller, the pace or the file changed, then one `Open` is sent without `job` (the job is kept as criterion
    22); given a dirty job and a recent setup with another job, then the inline row "Discard changes?" of hzak criterion 20
    appears first.
40. Given the Job tab's Files section, then the machine choice is a button with the machine's name and its tag (`file` or
    `catalog`, as the ux-notes); it opens the start screen with the machine list focused; the Tools and Material drop-downs stay.
41. Given a live run that is running or held, then the chip, Ctrl+O and the machine button do not open the start screen
    and show the tooltip "stop the run to change the setup".
42. Given a switch from grblHAL to LinuxCNC on a live run of `hobby-router` in `setup` (nightly, LinuxCNC built), then the chip shows
    "Live · Setup · hobby-router · LinuxCNC · grblhal-3axis.nc" after the `Hello`, and Start runs the program on LinuxCNC.

Dated note (2026-12-16, implementer, Proposal): part B is built on branch `issue-69b-start-screen` together with 2vw2 part B and
95sn part C ([plan.md](plan.md)); stream format 9. What differs from the text above, each reversible in one PR: a machine
file's row has no work area in the list or the details (`Hello.available.machines` carries names only; the area of the
file the server runs is shown) and counts as "no area" for the area filter; Ctrl+O shows the screen over a run that is not
running or held and chooses its setup, without the one-`Configure` shortcut (that is part C); the chip names the setup
only for a sender run (its controller after the machine, 2vw2 criterion 23); an `Open` that the server accepts on a sender
address it already holds takes the ports over, any other sender `Open` binds new ports before the old run ends, so a
refused one changes nothing; the `Open` of a live setup sends `LiveState setup` after `Hello`; the server no longer
refuses another controller for a `db:` machine (Frage z7h6, A), `machsim-ctl run` still does.

Dated notes (2026-12-23, lead-proposal; part C is built against today's `main`, each reversible in one PR):
- **Stream format 18 stays.** Part C changes no message (`Configure` and `Open` carry what they need); 19 is the next free number.
- **The chip (criterion 37).** With `Hello.run` the chip is `<source and state> · <machine> · <controller> · <file> · <job •>`; a
  recording has no controller word ("Recorded" says it, as the criterion's example shows); a file name above 32 characters is cut in
  the middle; a sender run keeps 2vw2's chip (machine, controller, address). A server that names no run keeps the old chip.
  The chip is a button for every state in which the server answers; while a live run runs or holds it shows the tooltip.
- **"Discard changes?" lives in the start screen's footer** (a9j7's plan drew it in the Tools tab, which the sheet covers). It is
  asked before any `Open` or `Configure` while the tool library or the magazine is unsaved (the server replaces both by the files),
  and before an `Open` that names a job (a recent setup) while the job is dirty. The guard a9j7 put in `apply_intents` for
  `OpenSetup` and `OpenRecent` never ran (the start plugin consumes those first) and is removed.
- **A run that runs or holds is refused, not stopped first** (criterion 41 as written): no screen, the tooltip "stop the run to
  change the setup" on the chip and the machine button; Ctrl+O does nothing.
- **Only the machine changed** is one `Configure { machine }` (a file name, `db:<id>` or a variant combination); the controller, the
  pace, the file, the sender fields or a library picked for this `Open` make it one `Open` without `job`. A recent setup always sends
  its `Open`. The server refuses a `Configure` whose machine needs grblHAL (setter, plate, limit switches) on another controller with
  `Error config` at the switch, as it refuses the `Open`; before, the refusal came at `Start`.
- **The sender port is kept.** Over a sender run the empty TCP field stands for the address the run holds (shown as its hint and in
  the summary), so a controller or pace switch binds the same port and the outside sender stays connected; the recent file keeps
  what the customer asked for, so a reopened setup gets a free port again (2vw2 criterion 30). To get a new port type `0`.
  (2026-12-23, lead: corrected. The port and its address stay, the connection does not: a switch turns the old controller off,
  and 2vw2's power rule closes TCP senders when the controller loses power, as Stop does (2vw2 criterion 14). The sender
  reconnects to the same address and meets the new controller; the server test asserts the disconnect and the reconnect.)
- **The screen opened over a run empties the search and the filters**, so that the machine in use is in the list, scrolls it into
  view and shows it in bold; the Tools drop-down shows the library in use for the machine in use and the machine's memory for another.
- **The Files section's machine choice is a button**; Tools and Material stay drop-downs (criterion 40). Pressing it over a run that
  runs or holds does nothing and says why, as the chip does.
- **Criterion 42** is a nightly test of the server (`c42_...`, LinuxCNC and grblHAL built); the default profile tests the chip.
- **95sn criterion 21's other half** (the rows, the disabled lasers) was built with part B; this part sends the one `Configure`.

## UX notes

In [ux-notes.md](ux-notes.md) (ux-engineer, 2026-12-14).

## Fragen

**Frage 0ewc (NO SERVER)**: What does `machsim-app` do when no server is running? A: it shows "No server" with a Start
server button (Enter) and keeps looking for a server started elsewhere; `machsim-app --serve` starts one at once
(recommended: the server starts when the customer says so, by a click or a flag, and a server started by hand still
works). B: it starts its own server by itself whenever none answers within a second (one step less; an app that should
watch a server started by hand may start a second one first). C: only `--serve` starts one; without it the app waits as
today. Default: A. Changing it is one branch in the app's start.

**Frage z7h6 (CONTROLLER)**: May a machine run on a controller other than its own (a LongMill, which ships with GRBL, on
LinuxCNC)? A: yes: every built controller can be chosen, the machine's own one is preselected and marked "machine's"
(recommended: comparing controllers on one machine is what the simulator is for, and the machine data is the mechanics).
B: only the machine's own family (GRBL and grblHAL entries on the grblHAL simulator); local machine files keep every
controller. Default: A. (2026-12-14: 95sn refuses another controller for a `db:` machine until this part B; A lifts that
refusal here and sends the entry's `$` lines to grblHAL only, B keeps it.)

**Frage 8v8j (FILES)**: How is the program or recording chosen? A: a list of `config/programs/` plus a path field for any
other file (recommended: works by keyboard, no new dependency, the same later for a web client). B: the system's file
dialog (familiar; a new dependency, on Linux through the desktop portal or GTK, and a window outside the app). C: both.
Default: A.

Decided as **(Proposal)**, vetoable at the demo: `--serve` with the server's flags after `--`, `--server-bin`, the private
socket folder, the stdin lifeline and `--exit-on-stdin-eof`, 5 s before the child is killed, the log folder and 20 files,
500 lines in the drawer, `L` for the log, the idle server and `Open` instead of restarting the server, an idle server not
exiting on a failed run, stream format 8, `programs/` in the config folder, the recent setups in the app's own file (8),
laser entries listed but disabled until #71, "grblHAL (for GRBL)" as the stand-in label, tools and material not on the
start screen, `Configure` for a machine-only switch, the layout and keys of [ux-notes.md](ux-notes.md).

## Links

Requirements: epic [mw9q](../mw9q-machine-simulator/specification.md). ADRs: [adrs.md](adrs.md). UX:
[ux-notes.md](ux-notes.md). Issues: #69 (this), #70 (the machine catalog), #71 (laser), #51 (hzak part D). PR: (set when
opened)
