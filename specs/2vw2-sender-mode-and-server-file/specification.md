# Sender mode in the server: an outside sender drives the firmware the app shows; the server's setup from one file

Status: Done (part A: PR #77, the lead accepted the amended criteria 9 and 11; part B: PR #79, inside spec s9ke part B; part C: PR #80, the `[[fault]]` clause of criterion 35 waits for issue #53); Frage mea6 built with default A
Priority: Must
Origin: Customer (issue #75, "needed now to test laser cutters and CNC machines with the connector and Curvyo"). Proposals:
the controller is on as soon as the setup is opened, a job change before the first sender byte restarts the firmware, the
`Mount` message, the rolling log instead of line numbering, the `Sender*` messages, the scenario keys beyond kthx's, the
`scenarios/` folder, the layout in [ux-notes.md](ux-notes.md)

Issue: https://github.com/curvyo/machine-simulations/issues/75. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on (Done): [yq50](../yq50-front-ends-run-alone/specification.md) (broker, TCP and pty front ends, `machsim-ctl run`),
[hzak](../hzak-job-setup-in-the-app/specification.md) (jobs, live Setup/Start/Stop, holds, the Hold card),
[kthx](../kthx-test-harness-scenario-dump-faults/specification.md) part A (scenario file),
[95sn](../95sn-machine-catalog-from-the-open-database/specification.md) parts A and B (`db:` machines),
[8s5x](../8s5x-gcode-panel/specification.md) (G-code panel).
Builds with: [s9ke](../s9ke-one-start-and-machine-picker/specification.md) (part A of s9ke is on its branch; part B here is
built inside s9ke part B). Later: [qrdr](../qrdr-laser-cutter-support/specification.md) (laser machines).
Decisions: [adrs.md](adrs.md). UX: [ux-notes.md](ux-notes.md).

## Goal

The customer tests a G-code sender (Curvyo's connector, ioSender, UGS, `nc`) against a simulated machine and watches what
the sender makes the machine do in the app's 3D view: the tool moving, the stock being cut, tool changes and probing. Today
only `machsim-ctl run` lets a sender in, and it has no view; `machsim-server --live` needs `--gcode` and sends the program
itself. After this spec the server has a third source next to a recording and a program: **sender** (the controller runs,
nothing is played, a sender connects over TCP or a serial device). The customer gets it in two ways:

1. `target/release/machsim-app`, Start server, choose the machine, the controller and "Nothing: a sender connects", set the
   listening address if needed, Open; the app shows where to connect and whether a sender is connected.
2. `machsim-server` alone, with every value on the command line or in one TOML file (`--scenario <file>`), the same file
   format `machsim-ctl run` reads.

## Users

- The Curvyo developer who runs the connector against a simulated grblHAL and wants to see the machine move.
- A maker who tries a sender on their own machine model before using it on the real machine.
- CI: a headless server from one file, the connector's tests against it.

## What exists today (read from the code on `main`, fe3a92f; nothing run)

- `machsim-firmware-io` already owns the front ends: `Simulator::listen_tcp(port)` binds `127.0.0.1:<port>` (`broker.rs`,
  `Ipv4Addr::LOCALHOST`), `Simulator::listen_pty()` opens a pty bridged to the same broker, one sender at a time,
  `[MSG:busy: ...]` for the second (yq50 criterion 13). The broker is made per `Simulator`, so the listeners end with the
  firmware process.
- `machsim-ctl run` (`main.rs`, `open_front_ends`) calls both and prints `tcp <addr>` and `pty <path>`; without `--gcode` it
  waits for a sender until SIGINT/SIGTERM or `--exit-when-idle`. `--tcp` takes a port only.
- `machsim-server --live` (`args.rs`) refuses a run without `--gcode`; `live.rs` calls `listen_tcp(0)` only for its own
  program sender (`send_program_held`), which presses `~` itself when the `HoldGate` lets go (hzak part C). A live run waits in
  `setup` until the client's `Start`; no firmware runs before it.
- The scenario (`machsim-core::config::scenario`) has `job` and `settings`; `machsim-ctl run --scenario` reads it,
  `machsim-server` has no `--scenario` (kthx Out).
- The stream is format 7 (`FORMAT_VERSION` in `machsim-core/src/stream/mod.rs`).

## Parts (each is a demo; build in this order: A, then B inside s9ke part B, C any time after A)

- **Part A: sender source in the server.** `machsim-server --live` without `--gcode` (or `--sender`, `--tcp`, `--pty`)
  starts the controller and lets a sender in through the same front ends as `machsim-ctl run`; the app (connected as today)
  shows the address, the connected sender, the lines it sends, and what the machine does; holds belong to the sender.
  Demo: `machsim-server --live --machine probe-router --job probe-demo --tcp 127.0.0.1:5000`, `machsim-app`, then `nc
  127.0.0.1 5000` (or the connector) sends `plate-at-job.nc` line by line: the plate probe, the tool change hold answered
  with `~` from the sender, the cut in the stock, the received lines in the panel.
- **Part B: "Nothing: a sender connects" on the start screen** (inside s9ke part B). The third choice next to a program and
  a recording, the address fields, and after Open a "Connect your sender to ..." strip with Copy buttons and the connected
  indicator. Demo: `target/release/machsim-app`, Start server, "longmill 30", grblHAL, "Nothing: a sender connects", Open,
  Copy, the connector connects, the indicator turns to Connected.
- **Part C: the server's setup from a file.** `machsim-server --scenario <file.toml>` with kthx's format grown by the
  machine, the controller, the source and the sender's ports; flags win over the file; `--print-scenario` writes the
  effective setup; the app's "Save setup as file". Demo: save the setup of part B's demo from the app, close the app,
  `machsim-server --scenario config/scenarios/longmill-sender.toml`, connect the connector, then `machsim-app` shows it.

## Scope

In:
- **Sender source** (Part A). `machsim-server --live` without `--gcode` is the sender source; `--sender` says it explicitly
  (and implies `--live`); `--tcp` and `--pty` imply `--sender`. `--tcp <addr:port>` or `--tcp <port>` (address
  `127.0.0.1`); port 0 picks a free port; IP literals and `localhost` only. Without `--tcp` and `--pty`: TCP on
  `127.0.0.1:0`; with `--pty` alone: no TCP (the rule of `machsim-ctl run`). `--sender` with `--gcode` or `--events`, and
  `--tcp`/`--pty` with them, exit 2 naming the conflict.
- **Network** (Frage mea6, default A): a TCP address that is not loopback (`127.0.0.0/8`, `::1`) is refused unless
  `--open-to-network` is given (in the app: the checkbox "Reachable from the network"); then the server prints on stderr and
  the app shows: "The sender port <addr> is open to the network: anyone who can reach this computer can move the simulated
  machine. GRBL's protocol has no password." Default and every example: loopback. The firmware's own port stays loopback
  (ADR aafb, tap patch).
- **Shared front ends** (ADR note in [adrs.md](adrs.md)): parsing a listen address, the loopback rule, binding, the
  `tcp <addr>` and `pty <path>` lines and the "controller is off" answer live once in `machsim-firmware-io` (a `Ports` value
  that outlives one firmware process and is attached to the broker of the current one); `machsim-ctl run` and
  `machsim-server` both use it; neither binds a sender socket itself.
- **Power** (Proposal): with the sender source the controller is on as soon as the setup is opened (server start, `Open`):
  the firmware starts, gets the setup lines of a live run (the `db:` machine's lines, the job's start lines, `$341=0`, the
  rule file), then the ports are announced and senders are let in. `LiveState` means, for this source: `setup` = on, no
  sender has written since power-on; `running` = a sender has written since power-on (connected or not); `held` = the
  firmware holds (below); `ended` = off. `Stop` = soft reset, then power off (TCP senders disconnected, the ports stay
  bound); `Start` in `ended` = power on with a fresh stock. Headless (no client), the controller is on from start to SIGTERM.
- **Job before the sender** (Proposal): in `setup`, `SetJob`, `Configure`, `Reload` and `NewJob` work as in a live
  `setup` and restart the firmware with the new setup lines (power cycle, fresh stock); the address and the pty path stay.
  In `running` and `held` they answer `Error running` ("stop the run to change the job"), as today.
- **Holds belong to the sender.** The server never sends `~` (cycle start), `!` or 0x18 on its own with this source, except
  0x18 at `Stop`. It reads the firmware's state from status reports (the sender's `?`; when the sender has not asked for
  500 ms, the broker asks itself without the sender seeing the reply, as kthx's queries do) and reports a hold when the
  firmware enters `Tool` (`tool_change`, `to` = the `T` word of the last `M6` line the sender sent), `Hold` after a line with
  `M0` or `M1` (`program_pause`) or `Hold` after the sender's `!` (`feed_hold`, new). The hold ends when the firmware leaves
  that state (the sender's `~`). The app may only choose the tool that is mounted: `Mount { tool }` (new client message),
  during a hold, does what `Continue { tool }` does for a program run (job mount at an `M6`, a tool put in by hand at an
  `M0`, the rule file rewritten at once so the next cycle start uses it) and sends nothing to the firmware; `Continue`
  answers `Error unsupported` ("cycle start belongs to the sender"). A hold the sender ends before any `Mount` keeps the
  job's mount.
- **What the stream shows**: positions, stock, spindle, coolant, tools, tool changes and probes from the event file as for a
  program run; `Hello.program` null; `Hello.sender` `{ tcp, pty, network, connected }` (bound address or null, pty path or
  null, whether the port is open to the network, null or `{ via: tcp | pty, peer }`); `Sender { connected }` at every change;
  `SenderLine { n, text }` for every line the sender sends (n from 1 per power-on, across reconnects; `?`, status bytes and
  the broker's own queries not logged; `~`, `!`, 0x18 and other realtime bytes as entries `~`, `!`, `0x18`, `0xNN`);
  `SenderAnswer { n, answer }` for an answer that is not `ok`. The server keeps the last 1000 entries and sends them after
  `Hello` to a client that connects. Lines are forwarded unchanged (no `N` numbering, yq50 criterion 2).
- **The sender leaves**: the firmware goes on with what it has buffered (positions keep coming), the stock stays, the state
  stays `running` (or `held`), `Sender { connected: null }`; the next sender is let in and the log goes on.
- **Controllers**: grblHAL first (everything above). FluidNC: the same broker; motion, stock, log, ports and the connected
  indicator work, `pace` fast only, no job start lines and no setter or plate (as `Hello.controllers` `setup` false in s9ke),
  M6 does not hold. LinuxCNC and g2core: the sender source is refused (below, Out).
- **App, part A**: the "Connect your sender" strip (address, pty, Copy, the indicator, the network warning), the G-code panel
  as the rolling log "Received" when `Hello.sender` is set, the Hold card without Continue, Start and Stop for this source;
  see [ux-notes.md](ux-notes.md).
- **Start screen, part B** (inside s9ke part B): `Open` gains `sender: { tcp, pty, open_to_network }` (exactly one of
  `program`, `recording`, `sender`); `Hello.run.sender` (the request as given; `program` and `recording` null);
  `Hello.controllers[].sender` (true for grblhal and fluidnc); the "Nothing: a sender connects" row, the address fields and
  the strip after Open; recent setups keep the request.
- **Setup file, part C**: the scenario (kthx, `format_version = 1`, additive keys) for both binaries:

  ```toml
  format_version = 1
  config = ".."                          # the config folder, relative to this file; default: `--config` or "config"
  machine = "db:sienci-longmill-mk2-30x30" # a file stem of machines/ or db:<id>
  tools = "probe-tools"
  material = "pine"
  job = "probe-demo"
  controller = "grblhal"                 # grblhal | fluidnc | linuxcnc | g2core
  speed = 1.0                            # as --speed: 1 real time, 0 as fast as possible
  settings = ["$110=5000"]               # as --setup, sent first

  # exactly one of: program = "<name in programs/ or path>", recording = "<...>", or the table
  [sender]
  tcp = "127.0.0.1:5000"                 # as --tcp
  pty = true                             # as --pty
  open_to_network = false                # as --open-to-network
  ```

  Every key has a flag (`--config`, `--machine`, `--tools`, `--material`, `--job`, `--controller`, `--speed`, `--setup`,
  `--gcode`, `--events`, `--sender`, `--tcp`, `--pty`, `--open-to-network`); `machsim-server` gains `--setup` and
  `--scenario`. Precedence: flags, then the file, then the job's names, then the built-ins (kthx); a source flag replaces
  the file's source. A bare name (no `/`) in `program`/`recording` is a name in `<config>/programs/` (s9ke); any other path
  is relative to the scenario file. `--print-scenario` (both binaries) writes the effective setup as TOML to stdout, paths
  absolute, and exits 0 without starting anything. "Save setup as file" in the app (Should): `SaveSetup { name }` writes
  `<config>/scenarios/<name>.toml`, answered by `SetupSaved { path }`.
- Docs: `docs/config-formats.md` ("Scenario": the new keys; "Programs"), `README.md` (sender mode, the two ways to start),
  the "Testing a sender" guide of kthx gains the server commands.
- Laser machines: once qrdr part B is built, a laser machine runs in sender mode the same way (its power events come from the
  firmware's tap); nothing laser-specific is added here.

Out:
- LinuxCNC as a sender target in the server: its sender port is `linuxcncrsh` (`machsim-ctl run --controller linuxcnc`
  prints it today). What differs: not GRBL's protocol (text commands, `hello EMC`, `set mode auto`), so no broker, no pty, no
  rolling log, no connected indicator and no hold detection without a second, linuxcncrsh-aware bridge; real time only; no
  setter or plate. `machsim-server --live --controller linuxcnc` without `--gcode` exits 2 with "the sender source works with
  grblhal and fluidnc; LinuxCNC's linuxcncrsh port: machsim-ctl run --controller linuxcnc". A later spec if asked.
- g2core (batch only, spec avqf): refused with "g2core runs a G-code file to its end; no sender can connect".
- Highlighting the executing line of a sender's program (needs `N` words the sender may not send), saving the log, sending
  lines from the app (the app is no sender), a fault script, `--dump` or `--control` in the server (kthx stays with
  `machsim-ctl`), authentication on the sender port, several senders at once, a server on another machine (the app's socket
  stays local).
- Stock, cell and tool flags (`--stock`, `--cell`, `--no-stock`, `--tool`) get no scenario key (a job holds stock and
  tools); `--print-scenario` names them on stderr as not printed.

## Acceptance criteria

Expected values come from this spec, yq50, hzak and the example files, not from the code. Server tests use the grblHAL
stand-in of yq50 and hzak (a test binary that answers like the simulator) and connect as a sender over TCP; tests that need a
built firmware are `#[ignore]` (nightly). App tests run headless as in b9zd. Waits are at most the times named here.

Part A: sender source in the server

1. Given `machsim-server --live --machine hobby-router` (stand-in), then stdout has `tcp 127.0.0.1:<port>` after the setup
   lines were answered `ok`, the firmware process runs before any client connected, and a client gets `Hello` with `source`
   `live`, `program` null, `live` `setup`, `sender` `{ tcp: "127.0.0.1:<port>", pty: null, network: false, connected: null
   }` and `controls` `[start, stop, mount]`.
2. Given `--sender --tcp 5000`, then it binds `127.0.0.1:5000`; `--tcp 127.0.0.1:0` a free port; `--pty` alone prints only
   `pty /dev/pts/<n>`; `--tcp 0 --pty` prints both, TCP first; each of `--sender --gcode x.nc`, `--sender --events x`,
   `--tcp 0 --gcode x.nc`, `--tcp nonsense` exits 2 with one line naming the flag; a taken port exits 1 with `the sender port
   127.0.0.1:5000 is taken` and leaves no firmware process.
3. Given `--tcp 0.0.0.0:0` without `--open-to-network`, then the server exits 2 with "--tcp 0.0.0.0:0 is not a loopback
   address; add --open-to-network to let other computers connect"; with it, the port is bound, stderr has the warning text of
   the Scope once, and `Hello.sender.network` is true; `--tcp [::1]:0` and `--tcp localhost:0` need no flag. The same holds
   for `machsim-ctl run --tcp`, which also takes `<addr:port>` now.
4. Given the workspace, then neither `machsim-ctl/src` nor `machsim-server/src` contains `TcpListener::bind` or opens a pty,
   the `tcp`/`pty` lines of both binaries come from one function of `machsim-firmware-io`, and yq50 criteria 1, 2, 7, 8, 12 and
   13 pass unchanged against `machsim-ctl run`.
5. Given the server's port, then yq50 criteria 1, 2 and 13 hold against it (`$I` gets `[VER:` and `ok`, `?` an unchanged status
   line, a second sender `[MSG:busy: another sender is connected]`).
6. Given a TCP sender that connects, then `Sender { connected: { via: tcp, peer: "127.0.0.1:<its port>" } }` follows within
   200 ms; when it closes, `Sender { connected: null }`; a pty sender counts as connected from its first byte until it closes
   the device; a client that connects later gets the current value in `Hello.sender.connected`.
    (2026-12-24, lead-proposal: the 200 ms bound is the worker's 10 ms poll plus one send; the test asserts the message order, the announcement before the sender's first line and the departure after its last, not wall time, which would measure the host.)
7. Given a sender that sends `G21`, `$$`, `?`, `G0 X10`, `~`, `G1 X5` (no feed: `error:22`), then the client gets `SenderLine`
   1 `G21`, 2 `$$`, 3 `G0 X10`, 4 `~`, 5 `G1 X5` in this order and `SenderAnswer { n: 5, answer: "error:22" }`; nothing for
   `?` or the `$$` reply lines; after the sender reconnects the next line is 6; after a power cycle it is 1. A client that
   connects after 1200 entries gets entries 201 to 1200 after `Hello`.
8. Given a sender that sends `tests/fixtures/grblhal-3axis.nc` line by line with an `ok` handshake and `~` at `Tool` (nightly,
   built grblHAL, `--speed 0`), then the client's `Position` messages end at X 0 Y 0 Z 5 (yq50 criterion 3) and the stock at
   the end equals, cell by cell within 0.001 mm, the stock of `machsim-server --live --gcode` with the same program and job.
9. Given probe-router with job probe-demo (manual changer, `confirm` true) and a sender that sends `T2 M6` (stand-in reports
   `<Tool|...>`), then the client gets `Hold { reason: tool_change, to: 2, suggested: 2, line: <the SenderLine n of T2 M6> }`
   and `LiveState held` within 1 s, also when the sender never sends `?`; the stand-in receives no `~` for 3 s; after the
   sender's `~` and the stand-in's `<Idle|...>`, `LiveState running` follows and the `Tool` message of hzak criterion 35
   (probe-router has `change_time_s = 0`: no `ToolChange`; with a changer of `change_time_s` above 0 the `ToolChange` comes too,
   as in hzak criterion 36).
10. Given that hold, when the client sends `Mount { tool: 3 }`, then the job gets the mount `program 2 -> tool 3` (dirty), the
    rule file is rewritten within 100 ms, no byte reaches the stand-in, and after the sender's `~` the cuts are those of tool 3
    (hzak criterion 33); `Continue {}` answers `Error unsupported` "cycle start belongs to the sender"; `Mount` without a hold
    answers `Error not_held`; `Mount { tool: 7 }` with a library without T7 answers `Error bad_message` and the hold stays.
    (2026-12-24, lead-proposal: "within 100 ms" is tested as: the rule file is already new when the client has the answer, as the server writes it before it answers; the cut of tool 1 against tool 2 is compared on the built firmware, nightly: the same move cuts 10 mm deep with tool 1 and 2.5 mm with tool 2, as their gauge lengths say.)
11. Given a sender line with `M0` and the stand-in's `<Hold:0|...>`, then `Hold { reason: program_pause, line: <n> }`; given
    the sender's `!` and `<Hold:0|...>` without an `M0` line before it, then `Hold { reason: feed_hold, line: null }`; both end
    at the sender's `~`; `Mount { tool: 2 }` at the `M0` gives `Tool` 2, and with a changer of `change_time_s` above 0 a `ToolChange` to 2 with
    `programmed` null (hzak criterion 36).
12. Given probe-router, job probe-demo and a sender sending `tests/fixtures/plate-at-job.nc` (nightly, built grblHAL), then the
    sender receives the same `[PRB:...]` lines as `machsim-ctl run --gcode` with that job gives, and the client gets the same
    `Probe` messages as for `machsim-server --live --gcode` with it.
    (2026-12-24, lead-proposal: `machsim-ctl run --gcode` prints no `[PRB:...]` line, so the test compares with a sender on `machsim-ctl run` with the same job and program; the `Probe` messages are equal in count and `triggered`, but not in `at_ns`: the server's own run counts the program sender's pauses in the firmware clock, 265 s against 43 s.)
13. Given `setup` (no sender has written), when the client sends `SetJob` with another work zero, then within 5 s a new
    firmware process runs with the new start lines, `Hello` (same `sender.tcp`, same `pty`) and `LiveState setup` follow, and a
    sender that then sends `$#` gets the new `G54`; given `running`, then `SetJob` answers `Error running`.
    (2026-12-24, lead-proposal: the test changes the work zero to the front left and compares the `[G54:x,y,z]` line with the one a server started on a job file with that anchor gives.)
14. Given `running`, when the client sends `Stop`, then the stand-in receives 0x18, the firmware process is gone within 5 s,
    the TCP sender's connection is closed, `LiveState ended` follows, and a sender that connects while `ended` gets
    `[MSG:machsim: the controller is off; press Start in the app]` and is closed (a pty sender gets the same line on the
    device); `Start` then powers on with a fresh stock (`Reset`, the whole grid, `LiveState setup`) on the same address and
    pty path; `Start` in `setup` or `running` answers `Error running` ("the controller is on").
15. Given a sender that closes its connection while the stand-in still moves, then `Position` messages go on until the
    stand-in reports `Idle`, `LiveState` stays `running`, the stock is kept, and a second sender is let in and gets the
    firmware's replies.
16. Given the headless server with the sender source, when it gets SIGTERM, then the firmware is shut down, the socket is
    removed and it exits 0 within 6 s; when the firmware exits early, it exits 1 with "firmware exited early (...)" as a
    `--live --gcode` server does (b9zd); started idle and opened by `Open` (part B), it stays up (s9ke criterion 21).
17. Given `--controller fluidnc --sender` (nightly, built FluidNC), then `$I` gets FluidNC's reply over the port, a sent
    `G0 X10` gives `Position` X 10, `M6` makes no hold, and probe-router is refused with "a machine with a tool setter or a
    touch plate needs --controller grblhal".
18. Given `--live --controller linuxcnc` without `--gcode`, or `--controller g2core --sender`, then the server exits 2 with the
    text of Out for that controller.
19. Given every new message and field (`Hello.sender`, `Sender`, `SenderLine`, `SenderAnswer`, `Hold` with `feed_hold`,
    `Mount`, `Control::Mount`), when encoded and decoded, then the result equals the original, one line each; a `Hello` of the
    previous format fails naming both numbers; the `Position`, `StockDelta`, `Tool` and `ToolChange` messages of
    `3axis-fast-a` and `3axis-lines` are byte-identical to the previous format (planned 8 after 95sn's 7; next free at merge,
    [specs/README.md](../README.md)).
20. Given the app connected to a server whose `Hello.sender` is set, then the Connect strip shows "Connect your sender to
    127.0.0.1:<port>" (and "or /dev/pts/<n>" with a pty), each with a Copy button that puts exactly the address or path on
    the clipboard (model state in the test), and the indicator "Waiting for a sender", "Connected · TCP 127.0.0.1:<peer
    port>" or "Controller off" per `Sender` and `LiveState`; with `network` true, the warning text of the Scope in `warn`.
21. Given `Hello.sender` set and `program` null, then the G-code panel is titled "Received" and lists the `SenderLine`
    entries in order (n right-aligned, text monospace, realtime entries in `text.secondary` as "~ cycle start", "! feed
    hold", "0x18 reset"), an entry with a `SenderAnswer` has the error colour and its answer right-aligned, it follows the
    newest entry unless scrolled up (8s5x criterion 20's follow toggle), keeps at most 1000 rows and is emptied at a power-on.
22. Given a hold with the sender source, then the Hold card shows its title, the programmed tool, the tool picker preset to
    `suggested` with the label "Mounted tool" and the line "Continue with cycle start in your sender", no Continue button;
    Enter or a picked tool sends one `Mount`; the card goes away at `LiveState running`.
23. Given the sender source, then the bar's Stop is enabled in `setup`, `running` and `held` with the tooltip "Turns the
    controller off; the sender is disconnected", Start only in `ended`; the chip reads "Live · Waiting for a sender ·
    hobby-router · grblHAL · 127.0.0.1:<port>", "Live · Sender connected · ...", "Live · Held · ..." or "Live · Off · ...".
24. Given the nightly screenshot run at 1280 x 800, then PNGs exist of the Connect strip waiting and connected (network
    warning shown), the Received panel with an error row, and the Hold card with the sender source; the tester views them
    against [ux-notes.md](ux-notes.md); no label is clipped.

Part B: on the start screen (inside s9ke part B)

25. Given `Hello.controllers`, then each entry has `sender`: true for grblhal and fluidnc, false for linuxcnc and g2core.
26. Given an idle server and `Open { machine: "probe-router", controller: "grblhal", sender: { tcp: "127.0.0.1:0", pty:
    false }, job: "probe-demo" }`, then the firmware starts, `Hello` has `run.sender` as given, `run.program` and
    `run.recording` null, `sender.tcp` the bound address, and `LiveState setup` follows without `Start`.
27. Given each of: `sender` with `program` or `recording`, `sender` with `linuxcnc` or `g2core`, `sender` without
    `controller`, a non-loopback `tcp` without `open_to_network`, an address that does not parse, a taken port, then one
    `Error open` naming the field and the reason, and the run before is unchanged (s9ke criterion 19).
28. Given the start screen with a controller chosen, then the Play section lists "Nothing: a sender connects" first, then the
    G-code files and the Path field; with Recording it is not listed; for a controller with `sender` false it is disabled
    with the tooltip of Out; choosing it shows the fields TCP (empty means `127.0.0.1`, free port), Serial device (pty) and
    "Reachable from the network"; a non-loopback address without that checkbox marks the field with "not a loopback address:
    tick Reachable from the network" and disables Open; ticking it shows the warning text in `warn`.
29. Given "Nothing: a sender connects" chosen, then the footer summary reads "<machine> · grblHAL · sender on 127.0.0.1"
    ("· pty" when ticked), Open sends exactly one `Open` with `sender`, and after the `Hello` the start screen closes and the
    Connect strip shows the bound address.
30. Given a successful sender Open, then `recent.toml` keeps `sender = { tcp, pty, open_to_network }` as requested; the Recent
    column shows "grblHAL · sender · <date>"; reopening it with port 0 gets a free port again, with a fixed port the same
    address.
31. Given the start screen, then Tab reaches the sender fields after the Play list and before Open; the key test lists the
    whole map without duplicates (s9ke criterion 35).
32. Given a sender setup in `running` or `held`, then Ctrl+O, the chip and the machine button do not open the start screen
    (s9ke criterion 41: "stop the run to change the setup"); in `setup` and `ended` they do, and a changed source sends one
    `Open` (s9ke criterion 39).

Part C: the server's setup from a file

33. Given the example file of the Scope in `tests/fixtures/scenarios/sender.toml`, then it parses; each of an unknown key, a
    wrong type, `program` and `[sender]` together, `tcp` outside `[sender]`, an unknown controller and a `speed` below 0 is
    an error `<file>:<line>:<column>: <message>`; kthx's existing scenario fixtures parse and fail as before.
34. Given `machsim-server --scenario tests/fixtures/scenarios/sender.toml` (with `tcp` 127.0.0.1:0, stand-in), then a client
    gets the same `Hello` (except the port) as from `machsim-server --config config --machine <same> --tools <same> --material
    <same> --job probe-demo --controller grblhal --setup '$110=5000' --tcp 127.0.0.1:0`.
35. Given that file and `--machine hobby-router --tcp 127.0.0.1:0 --pty`, then the flags win (machine hobby-router, both
    ports); given `--gcode tests/fixtures/grblhal-3axis.nc`, then the source is that program and the file's `[sender]` is
    ignored; a `[[fault]]` table is refused by `machsim-server` with "faults are for machsim-ctl run".
    (2026-12-16, lead: the `[[fault]]` clause waits for spec kthx part B, issue #53; until then `[[fault]]` is an unknown
    key for both binaries.) (2026-12-25, lead proposal: the clause is built, `parse_server_scenario` refuses the table with
    "faults are for machsim-ctl run" and `machsim-ctl run` reads it since kthx part B; the unknown-key sentence above is history.)
36. Given `machsim-server <flags> --print-scenario`, then stdout is a valid scenario with every effective key (defaults
    `controller` and `speed` included, `config` and file paths absolute), no firmware starts and no socket is bound, exit 0;
    starting the server from that output gives the same `Hello` as the flags; printing from the printed file gives the same
    text byte for byte; `--stock` and the other stock flags are named on stderr as not printed.
    (2026-12-16, lead, Proposal: a bare program or recording name of `<config>/programs/` stays a bare name in the
    printed text and in `Hello.run`, so the file works with another config folder; every other path is absolute.)
37. Given `machsim-ctl run --scenario tests/fixtures/scenarios/sender.toml --events out.txt`, then it runs with the file's
    machine, job, settings and ports; a file with `recording` is refused with "machsim-ctl runs a firmware; a recording is
    for machsim-server"; `machsim-ctl run ... --print-scenario` prints the same text as the server for the same keys (one
    function in `machsim-core`).
38. Given a scenario `config/scenarios/x.toml` with `config = ".."` and `program = "plate-at-job.nc"`, then the program is
    `config/programs/plate-at-job.nc`; `program = "../../tests/fixtures/m0-change.nc"` is relative to the file.
39. (Should) Given a run opened from the app, when "Save setup as file" is used with the name `longmill-sender`, then the app
    sends `SaveSetup { name }`, the server writes `<config>/scenarios/longmill-sender.toml` with the text `--print-scenario`
    gives for this setup and answers `SetupSaved { path }`; the app shows the path and `machsim-server --scenario <path>` with
    Copy buttons; an existing name asks "Replace?" inline first; a name with `/` answers `Error save`.
40. Given the docs, then `docs/config-formats.md` describes every key of the example with its flag, and `README.md` names both
    ways to start a sender setup; `python3 -I scripts/check_docs.py` reports 0 findings.

## UX notes

In [ux-notes.md](ux-notes.md) (what the app adds; the start screen itself is s9ke's).

## Fragen

**Frage mea6 (NETWORK)**: May the sender port listen on a network address, and how is it asked for? A: only with a second,
explicit switch (`--open-to-network`, the scenario's `open_to_network`, the app's checkbox "Reachable from the network") and
the warning text; an address alone is refused (recommended: a typo or a copied `0.0.0.0` never opens the machine to the
network, and a test on another computer is still one flag away). B: the address alone is enough; the warning is shown (one
step less; an address copied from an example opens the port without a decision). C: loopback only, no network at all (safest;
a sender on another computer, a tablet or a VM cannot be tested). Default: A. Changing it is one check in
`machsim-firmware-io` and one checkbox.

Decided as **(Proposal)**, vetoable at the demo: the controller is on as soon as the setup is opened; a job change in
`setup` restarts the firmware; `Stop` turns the controller off and disconnects TCP senders; the server never presses cycle
start for an outside sender; `Mount` instead of `Continue`; `feed_hold`; the broker's own status poll after 500 ms of
silence; 1000 log entries; no line numbering; `--tcp`/`--pty` implying `--sender`; `localhost` as loopback; the scenario
keys, `config` relative to the file, bare names in `programs/`, `scenarios/` for saved setups; the layout of
[ux-notes.md](ux-notes.md).

## Links

Requirements: epic [mw9q](../mw9q-machine-simulator/specification.md). ADRs: [adrs.md](adrs.md). UX: [ux-notes.md](ux-notes.md).
Issues: #75 (this), #69 (s9ke), #53 (kthx), #71 (qrdr). PR: (set when opened)
