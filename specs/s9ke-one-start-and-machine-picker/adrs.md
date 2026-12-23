# ADRs for "One start and the machine picker"

- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): **still separate processes.** The app only spawns
  `machsim-server` as a child process and talks to it over the same Unix socket and stream as to a server started by
  hand; nothing of the server, `machsim-firmware-io` or the firmware is linked into the app, `machsim-app` keeps depending
  on `machsim-core` only (spawning, pipes and files are `std`), and the server stays a binary crate. Run alone (server
  plus `machsim-ctl`), a replaceable UI and Bevy out of the server all hold as before. No ADR change, no new crate.
  Proposed.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): machine files stay as they are; a catalog machine becomes
  a machine through the catalog's own function (95sn's mapping; named `db:<id>` as every machine name is a string); `programs/` is a further folder of the config folder.
  Proposed.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md) and
  [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): the firmware stays a separate process started by the
  server, as today; the app never starts a firmware. Proposed / Accepted.
- [p789](../../docs/adr/p789-3d-ui-framework.md): the start screen, cards and drawer are `bevy_egui`. Accepted.
- Specs: [b9zd](../b9zd-server-and-3d-view/specification.md) (socket, one client, reconnect; Frage f7vs stays),
  [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) ("config in the stream, not in the app"),
  [hzak](../hzak-job-setup-in-the-app/specification.md) (live Setup state, stream format 6, part D tokens).

No new ADR file: no new crate, platform, licence or simulation model. The stream change is a `format_version` bump (8, after 95sn's 7;
taken at merge). Cross-spec note (2026-12-14) shared with 95sn and qrdr:
[95sn's adrs.md](../95sn-machine-catalog-from-the-open-database/adrs.md) ("Cross-spec note").

Dated notes (2026-12-14, ux-engineer and product owner, Proposal; each reversible in one PR):

- **Tell the server by messages, restart it only when it stopped.** Options: (A) the app restarts its child with new
  flags whenever controller, source or program change; (B) the server learns an idle start and an `Open` message that
  replaces its run in-process; (C) link the server into the app. C breaks 0nvx. A needs the lists for the start screen
  (catalog, programs, built controllers) before any server exists, so the app would read the config folder and the
  catalog itself, against ed3f's note that the app never reads files (and a later web client cannot); it also works only
  with a server the app owns. B wins: everything the start screen shows comes in `Hello` and `Catalog`, `Open` works on a
  server started by hand too, and the server already rebuilds most of a run per `Start` (hzak). The server restarts only
  when it has exited (crash, kill, a `--live` failure); then the app starts it with the same flags and sends the last
  `Open` again.
- **`Open` replaces the run, `Configure` keeps it.** A machine-only change stays a `Configure` (it keeps the job and the
  recorded events, ed3f criterion 18); controller, source kind and program are process-wide today and change only by
  `Open`, which drops the old source after every check passed, so a refused `Open` changes nothing.
- **The idle server does not exit on a failed run** (it was started to be told what to run); a server started with
  `--live` keeps exiting, so scripts and CI that rely on that keep working.
- **Private socket per owned server.** A folder `machsim-app-<pid>` with mode 0700 under `$XDG_RUNTIME_DIR` holds the
  socket: two apps each get their own server, a server started by hand on the default socket is never replaced, and no
  other user can reach it. Stale folders of dead pids are removed at the next start.
- **Stdin as the lifeline.** The child's stdin is a pipe that only the app holds; `--exit-on-stdin-eof` makes the server
  stop as on SIGTERM when it closes. This covers every way the app can end, SIGKILL included, without `unsafe`
  (`prctl(PR_SET_PDEATHSIG)` would need `pre_exec`) and without a new dependency; a normal close uses the same path, then
  waits 5 s and kills. The firmware's simulator already ends when its command pipe closes (kthx criterion 35), the same
  pattern.
- **Readiness by connecting.** The app tries the socket every 50 ms while the child lives (15 s at most) instead of
  parsing a "listening" line: no new contract on the server's output.
- **Logs in a file, the tail in the app.** The child's stdout and stderr go to a log file under `$XDG_STATE_HOME`
  (20 kept) and through the app, which keeps 500 lines for the drawer. Firmware output stays at null (out of scope).
- **Binary lookup.** `--server-bin`, else `machsim-server` next to the app's executable (`std::env::current_exe`), so a
  `cargo build` of the workspace and an installed pair both work; a missing binary is a visible state, never a panic.
  The firmware lookup is unchanged (from a checkout); `Hello.controllers` reports what it finds, so the picker never
  offers a controller that would fail at `Start`.
- **Paths from the client.** `Open` carries a name in `programs/` or an absolute path; the socket is the user's own
  (mode 0600, private folder), so the server reads only what the user may read anyway. A network transport later must
  restrict this to names.
- **Recent setups are the app's file**, `$XDG_STATE_HOME/machsim/recent.toml`, not the server's: they are a convenience
  of this UI, not configuration, and a web client would keep its own. Unreadable means empty, never an error.
- **Stream format 8** (2026-12-14: was 7; `Catalog` is 95sn's format 7 message). `Hello.source` `none`, `Hello.run`,
  `Hello.controllers`, `Hello.programs`, `Open` and
  `Error open` are fields and messages a format 6 client would misread, so the version is bumped as every earlier
  change did. The catalog is its own message after `Hello` so that `Hello` stays small when the catalog grows.

Cross-spec note (architect, 2026-12-15): spec [2vw2](../2vw2-sender-mode-and-server-file/adrs.md) adds the sender source.
"Tell the server by messages" holds for it: `Open { sender }` replaces the run in-process like a program or a recording; the
sender port (`Ports` in `machsim-firmware-io`) is bound per `Open` and kept while later `Open`s ask for the same address. The
stream format of this part B moves to 9 now that 2vw2 part A has taken 8 (issue #75, branch `issue-75a-sender-source`; the number is the next free one when it merges, `specs/README.md`).

## Lead proposals, 2026-12-15 (part A, tester and review findings)

- **SIGTERM needs `signal-hook` (Proposal; spec criterion 12 is amended).** Scope "Shutdown" says SIGINT or SIGTERM to the
  app stops the server and removes the private folder; criterion 12 says the app has no dependency besides `bevy`,
  `bevy_egui` and `machsim-core`. With `std` alone a signal cannot be caught, and Bevy's handler (`ctrlc` without its
  `termination` feature) covers SIGINT only, so the two sentences cannot both hold. Decision: the app also depends on
  `signal-hook` (already in the tree through `machsim-server`, MIT OR Apache-2.0, flag only, no `unsafe`); a thread
  watches the flag, shuts the host down and exits 143. The test of criterion 12 lists it. SIGKILL still relies on the
  stdin lifeline and the next start's `remove_stale`.
- **The private folder is trusted only when it is ours.** It is created with mode 0700; an existing one is accepted only
  when `symlink_metadata` shows a real folder of the user with mode 0700, and the host removes only a folder it created or
  checked itself. The `/tmp` name is predictable.
- **No shared `/tmp` log folder.** Without `XDG_STATE_HOME` and `HOME` the log goes to `<private folder>/logs` (removed
  with the folder at shutdown); log files are created new (`O_EXCL`) with mode 0600, log folders with 0700.
- **The 15 s readiness limit stops the child.** "At most 15 s" of connecting now also means the server is stopped then, so
  the Server stopped card is true and Restart starts a fresh one. A server that answers with another format version has
  answered (the app shows the format message and the server binary, not the Starting card).
- **A missing binary is noted when a start is asked for** (`--serve`, or Start server on the No server card), not when the
  app starts without flags: a server started by hand on the default socket keeps its normal chip and No server card. In
  that case the card still offers Start server and the chip then shows "machsim-server not found" (ux-notes: "no card
  button" holds for `--serve`, where there is no card).
- **The server binary is named only for a server the app started** (format message, drawer, log path).
- **The format message also goes to stderr, once (2026-12-15, implementer, Proposal).** Criterion 11 names the server
  binary in the message; a script or terminal user does not see the window, so the same text is written to stderr when
  the connection becomes unsupported. This makes the criterion testable black-box.
- **Left open on purpose (2026-12-15, implementer):** a server that is Running with an unsupported format shows the
  message but no card and no Restart (a card needs a UX decision; the fix is a matching binary and a new app start); the
  stop after the 15 s limit waits up to 1 s inside one frame, only for a server that never answered.

## Lead proposals, 2026-12-16 (part B, tester and review findings)

- **One start for flags and `Open` (Proposal).** The sender start (network warning, `starting`, controller on, announce), the
  recorded load, the TCP default and the speed a pace comes to are one function each in the server, used by the flags and by
  `Open`; the sender-less texts, the listen-address rule and the pace of a controller are in `machsim-core` and used by the
  app too (the app links core only, ADR 0nvx). An `Open` with a blank `tcp` still means "default address"; `--tcp ''` stays a
  bad address (a flag has no "not given" spelling).
- **Taking an address over (Proposal; amends the dated note "takes the ports over").** With the same pty choice the bound ports
  stay and the new firmware starts while the old one runs; only then does the replace power the old one off. A firmware that
  cannot start leaves the old run and its port as they were. With another pty choice the old listener must be closed to bind
  the address again, so there the old firmware is powered off first; a refusal after that point (the firmware does not start)
  leaves the old run without its port. This is the one case where "a refused `Open` changes nothing" does not hold; the
  checks that can refuse (setup, rules, firmware file, address) all come before it.
- **A path from a started server (Proposal).** A server started with `--events` or `--gcode` names the file as typed (spec
  s9ke part A); `Open` takes an absolute path or a name in `programs/`. The app makes such a path absolute against its own
  folder when it fills the screen (the server it started runs there); for another server the refusal says what is wrong.
- **The Open an app restarts a server with (Proposal).** The app keeps the last `Open` it sent; Restart server on an idle
  server sends it again once the new server answers. Unsaved job edits are not part of an `Open` and are not restored.
- **A minimum window size (Proposal).** The sheet's columns have fixed parts and no horizontal scroll; the window cannot be
  made smaller than 1100 x 640.

## Lead proposals, 2026-12-23 (part C, tester and review findings)

- **Open on the unchanged setup is one `Open` (Proposal).** Criterion 37 says only that Esc sends nothing; the Open button of a
  screen opened over a run sends what the form says, so an unchanged form reopens the setup in use (a recorded run restarts at 0). It is
  never a `Configure`: that is for a changed machine alone (criterion 38).
- **A machine switch on a sender run disconnects the connected sender (Proposal; amends the dated note "the outside sender stays
  connected").** The switch restarts the firmware and its power-off closes the TCP senders (2vw2 criterion 14); the port stays bound
  and `Hello.sender.tcp` is the same, so the sender reconnects to the same address. The firmware's answer is recorded in
  `acceptance_s9ke_c_tester`; the text "stays connected" in part C's note means the address, not the connection.
- **The start screen's base is the run the screen was opened over, only while the server has one (Proposal).** `base` and
  `tcp_kept` are cleared when the screen closes and when the server's `Hello` names no run; `switch_message` and the summary also
  ask for a run, so an idle server is never sent a `Configure`.
- **The Tools drop-down names what the `Open` will use (Proposal).** For the machine in use that is the library in use; another
  combination of one catalog entry is a machine change for the server and shows the entry's memory. Picking the library the `Open` uses
  anyway asks for nothing, any other pick (the remembered one included) is sent as `tools`.
