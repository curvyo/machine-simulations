# ADRs for "Sender mode in the server and the server's setup from a file"

- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): **no new crate, no new dependency.** The front ends stay in
  `machsim-firmware-io` and now serve both binaries; the server runs them in-process as it already runs the broker for its
  own program sender; the app still talks to the server only over the stream and depends on `machsim-core` only. Proposed.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md) and
  [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): the firmware stays a child process; the outside sender talks
  to it through the broker exactly as through `machsim-ctl run` (yq50); the firmware's own port stays loopback (tap patch).
  Proposed / Accepted.
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): **extended.** Option A (a scenario references a job and
  adds what a job lacks) holds; the scenario now also names the machine, tools, material, controller, speed, config folder
  and the source, and `machsim-server` reads it too. Faults, the dump and the control socket stay `machsim-ctl run`'s. The
  file keeps `format_version = 1`: every new key is optional, so every existing scenario stays valid. Proposed.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): `scenarios/` is a further folder of the config folder,
  written only by `SaveSetup`, as `jobs/` is by `SaveJob`. Proposed.
- [neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md): the rule file is rewritten at `Mount` and read by
  the patched simulator at the next cycle start, the same path as hzak's `Continue`. Proposed.
- Specs: [yq50](../yq50-front-ends-run-alone/adrs.md) (its note "TCP binds to 127.0.0.1 only" becomes the default, opened
  only by Frage mea6's switch), [hzak](../hzak-job-setup-in-the-app/adrs.md) (live states, holds, mounts),
  [s9ke](../s9ke-one-start-and-machine-picker/adrs.md) (`Open`, idle server, start screen), [95sn](../95sn-machine-catalog-from-the-open-database/adrs.md)
  (`db:` machines and their setup lines), [qrdr](../qrdr-laser-cutter-support/adrs.md) (lasers later, nothing here).

No new ADR file: no new crate, platform, licence, simulation model or firmware reuse. The stream change is a
`format_version` bump per part that changes it (planned: part A 8, s9ke part B with this spec's part B 9, part C 10; each
"next free at merge", [specs/README.md](../README.md)). The scenario format change is additive.

## Dated notes (2026-12-15, architect, Proposal; each reversible in one PR)

- **Where the sender source lives.** Options: (A) the server runs the broker's front ends in-process, as `machsim-ctl run`
  does, and reads the activity the broker sees; (B) the server starts `machsim-ctl run` as a child and follows its event
  file; (C) a separate proxy process between sender and firmware. B gives the server no view of the sender (lines,
  connection, holds) and duplicates the firmware lifecycle in two processes; C adds a process and a socket hop for what the
  broker already does (kjrm option F lost for the same reason). A wins: the server already holds a `Simulator` per live run.
- **What moves into `machsim-firmware-io`** (so that `machsim-ctl` and `machsim-server` share it, nothing duplicated):
  1. `listen_address(text) -> SocketAddr` (`<port>`, `<ip>:<port>`, `[<ipv6>]:<port>`, `localhost:<port>`) and the
     loopback rule (`Error::NotLoopback` unless the caller says `open_to_network`); today `Broker::listen_tcp` hard-codes
     `Ipv4Addr::LOCALHOST`, and `machsim-ctl`'s `--tcp` parses a port only.
  2. `Ports`: binds the TCP listener and opens the pty once, keeps them across firmware processes (`attach(&Simulator)`,
     `detach()`), answers a sender that comes while nothing is attached with the "controller is off" line, and writes the
     `tcp <addr>` / `pty <path>` lines. `Simulator::listen_tcp`/`listen_pty` become `Ports` methods; `machsim-ctl run`'s
     `open_front_ends` keeps only the control socket. kthx part C (reset keeps the listeners and the senders) builds on
     `Ports`; whether `detach` keeps senders connected is that part's choice, here it closes TCP senders (power off).
  3. Sender activity: the broker records, per power-on, `Connected { via, peer }`, `Left`, `Line { n, text }`,
     `Realtime { byte }`, `Answer { n, answer }` (non-`ok` only) and the firmware's state word, readable with an index as
     the server reads its event list; at most 1000 entries kept. Its silent status poll reuses kthx's capture (`query.rs`).
  4. Hold detection for an outside sender: from the state word and the lines seen, a `HoldInfo` with `HoldKind::ToolChange`,
     `ProgramPause` or the new `FeedHold`; `HoldGate` stays the program sender's. This is GRBL protocol knowledge, so it is
     in the io crate, not in the server.
  The server keeps the run's lifecycle (power on, the job, `Stop`/`Start`, the stream); `machsim-ctl` keeps its loop
  (signals, `--exit-when-idle`, dump). Module size: the server's sender loop is its own module (`live_sender.rs`), since
  `live.rs` (487 lines) and `live_source.rs` (340) are near the limit.
- **Holds belong to the sender.** Options: (A) the sender presses cycle start, the app only chooses the mounted tool; (B) the
  app may also press it. B gives two owners of one button: a `~` from the app can release a hold the sender has not asked
  the user about, and the sender's own state machine (Curvyo's connector) is what is under test. A wins; `Mount` is a new
  client message rather than a changed meaning of `Continue`, so a client never presses cycle start by accident.
- **Power on at Open, not at Start.** Options: (A) the controller is on as soon as the setup is opened; a job change before
  the first sender byte restarts it; (B) hzak's model: `setup` is off until `Start`. A is what the customer described
  ("start, configure, connect the sender") and what a headless server needs (no client presses `Start`); a restart of the
  grblHAL simulator takes under a second, and nobody is connected to notice. B would answer a sender connecting before
  `Start` with "off", a step the customer did not ask for.
- **No line numbering for an outside sender.** The program sender writes `N<line>` (8s5x) so the panel can highlight the
  executing line; doing that to an outside sender's lines would change its protocol (yq50 criterion 2: unchanged), break
  senders that use `N` themselves and the 256-byte line limit. The panel becomes a log of received lines instead.
- **One scenario format, one writer.** The scenario's types, the overlay of flags over the file and the TOML writer
  (`scenario_toml`, like `job_toml`) are in `machsim-core::config::scenario` (pure, no files); each binary reads the files
  the names point to as today (`machsim-ctl/src/plan.rs`, `machsim-server/src/setup.rs`). Printing is byte-stable (keys in
  the order of the example, one per line) so that criterion 36's fixed point holds.
- **Network.** The loopback rule is checked in one place (`listen_address` plus `Ports::bind`) for the CLI, the scenario and
  `Open`; the warning text is one constant there. The stream socket stays a Unix socket (s9ke: paths from the client are the
  user's own); a network-reachable sender port does not make the stream reachable.
- **Lead note 2026-12-15 (Proposal): `ToolChange` in criteria 9 and 11.** The criteria named a `ToolChange` for the shipped
  `probe-router`, whose `change_time_s` is 0. The playback emits `ToolChange` only when the change takes time (a change
  without a wait is a `Tool` message; `machsim-core/src/playback/run.rs`), the same for the sender source as for
  `--gcode`. The criteria are amended in `specification.md`: the shipped machine gives `Tool`, a changer with
  `change_time_s` above 0 also `ToolChange`. The tests run both (`two_second_changer` is the copy with 2 s). No other
  criterion changes; vetoable at the demo.
- **Lead note 2026-12-15 (Proposal): power belongs to the app.** A Ctrl-F (0x06) from a sender is dropped by the broker with
  the sender source (the firmware keeps running); `machsim-ctl run` still ends a run with it. A sender that wants the
  controller off uses the app's Stop.
- **Lead note 2026-12-15 (Proposal): a refused setup change.** When the firmware rejects a line of the new setup in `setup`
  (`SetJob`, `Configure`, `Reload`, `NewJob`), the old setup is restored and the controller is on again with it; the client
  gets `Hello` of the old setup, the fresh grid, then `Error config` naming the line. Nothing is left off.
- **Lead note 2026-12-15 (Proposal): the sender port while the firmware starts.** A TCP sender that connects while a firmware
  starts (server start, `Start`, a job change) waits for it and gets the firmware's own first reply; it is told "the controller
  is off" only when no firmware starts. At most 32 TCP senders are kept; a newer one takes the place of the oldest that has
  written nothing, and a sender that cannot be written to for 5 s is disconnected.

- **Lead note 2026-12-16 (Proposal): a bare name stays a name when printed (criteria 36 and 38).** Criterion 36 makes "file
  paths" absolute; a bare `program` or `recording` is a name in `<config>/programs/` (s9ke), not a path, so
  `--print-scenario` and `SaveSetup` keep it bare and the server resolves it when the setup starts (criterion 38). The
  printed file stays valid when the config folder moves, and an app-opened program (`Open` gives names) is saved as the name
  the user picked. A path given by a flag is made absolute against the current folder, and `Hello.run.program` and
  `.recording` say that absolute path, so flags and their printed file give the same `Hello` (criterion 36). Test
  `c38_a_bare_program_name_resolves_to_config_programs` checks the name and the resolved program instead of an absolute path.
- **Lead note 2026-12-16 (Proposal): "Replace?" is the app's question.** `SaveSetup { name }` has no replace flag, as `SaveJob`
  (hzak) has none: the server writes what it is asked to write, and the app asks before sending for a name its list holds.
  A file that appeared after the app's last `Hello` is replaced without a question; a flag would be a wire change nobody
  asked for, and the same window exists for jobs. If it matters later, `SaveSetup { name, replace }` with the answer
  `Error save` for an existing file without `replace` is one stream-format change.
- **Lead note 2026-12-16 (Proposal): faults and the server.** `machsim-server` refuses a `[[fault]]` table with "faults are
  for machsim-ctl run" (`parse_server_scenario`); the core reader and `machsim-ctl` keep the unknown-key error until kthx part B. (2026-12-25: kthx part B reads the table in `machsim-ctl`; the server's refusal is unchanged.)

- **Lead note 2026-12-16 (review of C): "Replace?" for a file that appeared after the last `Hello`, closed.**
  `SaveSetup { name, replace }` (format 10, no further bump; `replace` defaults to false on decode). The server creates the
  file with create-new semantics when `replace` is false and answers `Error save` with a text ending in "the file exists"
  (`SETUP_EXISTS`) when it is there, the file untouched; with `replace: true` it overwrites. The app sends `replace: false`
  first, asks the same inline "Replace?" on that answer and sends `replace: true` on yes; the check against the cached
  `Available.scenarios` stays as a shortcut that asks at once. Criterion 39 now holds for every file.
