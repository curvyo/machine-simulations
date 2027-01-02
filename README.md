# Machine Simulations

Run CNC controller firmware and software without a machine, tap its stepper outputs, and watch the
machine, tools and cut material in 3D. Rust. A sibling of [Curvyo](https://github.com/curvyo/curvyo).

**Status:** GRBL family (grblHAL) works end to end: run a G-code job on the real firmware, watch the
machine cut the stock in 3D, configure machines, tools, materials and a tool changer. grblHAL,
LinuxCNC, FluidNC and g2core run today; more controllers are next ([issues](https://github.com/curvyo/machine-simulations/issues)).

## Idea

- Reuse the real firmware: GRBL, grblHAL, LinuxCNC, FluidNC and g2core already build and run on a PC. We run them
  as separate processes and read their step pulses (ADR [aafb](docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md)).
- Everything after the step pulses is ours and the same for every controller: machine model,
  tools and tool changer, material removal, a 3D view.
- Serial and TCP front ends, so existing G-code senders connect as to a real machine.

Existing projects and what we take from them: [`docs/research/existing-solutions.md`](docs/research/existing-solutions.md).

## User guide

### What you need

- Linux (the simulator talks over Unix sockets and ptys), Rust (the version in `rust-toolchain.toml`,
  installed by `rustup` automatically), `git`, `gcc`, `make`, `python3`.
- For the 3D view: any Vulkan driver. A real GPU is fine; without one, Mesa's software driver works
  (Arch: `sudo pacman -S vulkan-swrast`, Debian/Ubuntu: `sudo apt install mesa-vulkan-drivers`).

### 1. Build

```bash
git clone https://github.com/curvyo/machine-simulations.git && cd machine-simulations
scripts/build_grblhal.sh
cargo build --release
```

`build_grblhal.sh` fetches grblHAL's PC simulator at a pinned commit, applies our step tap
(`firmware-patches/`) and builds it into `firmware/` (not part of the repo; GPL, run as a separate
program). The binaries land in `target/release/`.

### 1a. Start with the app alone

```bash
target/release/machsim-app
```

With no server running the app shows **No server** and **Start server** (`Enter`); that starts an idle `machsim-server` of its
own (found next to the app) and the **start screen** follows. Nothing else has to be started or typed:

1. **Machine**: type part of a name (`longmill 30`; every word has to be in the name, the vendor or the id), narrow the list
   by kind (CNC, Laser), vendor, controller or work area, and pick a row. The list holds your files in `config/machines/`
   (vendor "Local file") and the machines of the open machine database (a copy lives inside the program, no network): one row
   per entry, with a selector per interchangeable part (module, extension) in the details, and greyed rows for machines the
   database knows but has not described yet (hover for why). A machine whose controller has no simulator of ours (Redline,
   Buildbotics, Carbide 3D) runs on grblHAL, and the details say so. The
   right column shows every value of the chosen machine and where it comes from: the vendor's document (its source id; hover
   for the title and the place), `assumed` (the simulator's default, not the vendor's) or `file`. A laser is listed but cannot
   be chosen until laser support is built.
2. **Controller**: grblHAL (also for a GRBL machine, marked "for GRBL"), LinuxCNC, FluidNC, g2core, or **Recording**. A
   controller that is not built is disabled with the build script in its tooltip. grblHAL runs in real time or fast.
3. **Play**: a G-code file of `config/programs/` or any absolute path (**Path**), or **Nothing: a sender connects**: the
   controller runs and your sender (Curvyo's connector, ioSender, UGS, `nc`) drives it. Then set the address (empty is
   `127.0.0.1` with a free port), a serial device if you want one, and, only if the sender is on another computer, tick
   **Reachable from the network** (anyone who can reach the computer can then move the simulated machine).
   For a recording the list is the recordings of `config/programs/`.
4. **Open** (`Enter`). The server is told by a message and replaces its run; a refused setup shows the server's reason above
   the button and marks the field. With a sender the **Connect your sender to** strip shows the address with Copy buttons and
   whether a sender is connected. The last eight setups are on the left under **Recent**; the first one is selected, so
   `Enter` opens yesterday's setup (`$XDG_STATE_HOME/machsim/recent.toml`). `/` focuses the search, `Tab` goes through the
   sections, `Up`/`Down` move in a list.

**Switch machine, controller or file later (no restart of the app or the server).** The chip above the 3D view names the setup:
`Live · Setup · hobby-router · grblHAL · plate-at-job.nc · probe-demo •` (source and state, machine, controller, file, job; a
recording has no controller word: `Recorded · atc-router · 3axis-lines.events.txt.gz`; a sender run shows its address instead of a
file). Click the chip or press `Ctrl+O` and the start screen opens over the run with the setup chosen (the machine in the list, in
bold, with its variants; the controller, pace and file; the sender's serial device and network box; the library in the Tools
drop-down), the search ready to type in. Change what you want and press **Open**:

- only the **machine** changed: the app sends one `Configure`; the run restarts with the new machine and your job values stay
  (the job shows its dot when they differ from the file);
- the **controller**, the **pace**, the **file**, a **sender** setting or a **library** picked on the screen changed: one `Open`
  replaces the run (the job values stay as well). A sender run keeps its port: the empty address field stands for the address the
  run holds (shown in grey), so a new controller on the same port leaves your sender connected; type `0` for a new free port;
- unsaved changes of the tool library, its magazine slots, or of a job that a recent setup would load ask **Discard changes?** in
  the screen's footer first (**Discard** sends, **Cancel** or `Esc` goes back);
- a machine that needs grblHAL (tool setter, touch plate, limit switches) on another controller is refused with the reason, and
  the run stays as it was.

While a live run is **running or held** nothing opens: the chip, `Ctrl+O` and the Files section's machine button answer "stop the
run to change the setup" (stop it, or let it end, then switch). In the Job tab's Files section the machine is a button (name and tag
`file` or `catalog`); it opens the same screen with the machine list focused. Tools and Material stay drop-downs there.
For example, to test a laser cutter and a CNC mill with a connector one after the other: `Ctrl+O`, pick the other machine
(and **Nothing: a sender connects**), `Enter`; the **Connect your sender to** strip shows the new address.

`config/programs/` holds the example programs and recordings; put your own files there (only the top folder is read:
`*.nc`, `*.ngc`, `*.gcode`, `*.tap`, and `*.events.txt`, `*.events.txt.gz`). `machsim-app --serve` (no flags after it) starts the
idle server at once; `machsim-server` with no `--events` or `--live` is that idle server, and any client can send it `Open`.

### 1b. One command (app and server together)

```bash
target/release/machsim-app --serve -- --live --gcode tests/fixtures/grblhal-3axis.nc --job pine-sign
```

`--serve` starts `machsim-server` as the app's child, on a private socket, and everything after `--` goes to the server
unchanged (any flag of the sections below: `--events <file>`, `--live --gcode <file>`, `--machine`, `--config`, ...). The
server is found next to `machsim-app` (`--server-bin <path>` names another). It stops when the window is closed and also
when the app is killed (it watches its stdin, `--exit-on-stdin-eof`). Without flags, `machsim-app` looks for a server at the
default socket and, if there is none, shows a No server card with Start server (`Enter`).

The server's output goes to `$XDG_STATE_HOME/machsim/logs/server-<date>-<time>-<pid>.log` (`~/.local/state/machsim/logs/`;
the last 20 files are kept, the time is UTC); `Shift+L` shows the last 500 lines in the app. If the server stops, the app says
how (exit code or signal) and offers Restart server (`Enter`). `--socket <path>` instead watches a server you started by hand
(the two flags exclude each other).

The sections below start the server by hand in a second terminal; `--serve` does the same for you.

### 2. Watch a recorded run

A recorded run is a list of step events from the firmware. One ships with the repo:

```bash
target/release/machsim-server --events tests/fixtures/3axis-fast-a.events.txt.gz
target/release/machsim-app            # in a second terminal
```

The server starts paused at 0 s. Press `Space` in the app to play.

### 3. Run your own G-code on the real firmware

```bash
target/release/machsim-server --live --gcode my-job.nc --config config \
  --machine hobby-router --tools hobby-tools --material pine
target/release/machsim-app
```

The run waits in Setup: move the block, the touch plate and the tool setter, pick the work zero, then press
`Start` (`Space`) in the app. `Stop` ends the run (the cut stays); change the job and `Start` again, no restart of
the server needed. `--speed 1` runs in real time, `--speed 0` (default) as fast as the firmware can. A live run
cannot be paused or seeked; record it first if you want that (see 5).

### 4. Use it like a real machine (G-code senders)

```bash
target/release/machsim-ctl run --events run.events.txt --tcp 23000 --pty --rebased run.rebased.txt
```

This starts grblHAL alone and offers it as a network machine on `127.0.0.1:23000` and as a serial
port (the pty path is printed). Connect any GRBL sender (ioSender, UGS, CNCjs, Curvyo's connector)
and run a job as on a real machine. As on the real grblHAL, a tool change (`M6`) waits for
Cycle Start: press it in your sender (or send `~`); with `$341=3` (grblHAL's automatic touch-off at a tool setter with a `touch_off_z`, spec zr2q) send 0xA3 and then `~`, see [Testing a sender](docs/guides/testing-a-sender.md#tool-changes-spec-zr2q); a scenario can make the setter fail at a moment it names (`pin = "probe"`: the firmware's own `ALARM:4` and `ALARM:5`), see [When the setter fails](docs/guides/testing-a-sender.md#when-the-setter-fails-spec-zr2q-part-a-ii). While `$341` is 1 to 3 the firmware's own `[MSG:...]` lines are written to the event file as `W` lines and listed in the dump's `messages` (see [The firmware's messages](docs/guides/testing-a-sender.md#the-firmwares-messages-spec-zr2q-part-a-iii)); `$341=1` and `2` (manual touch-off with `$TPW`) are driven by a test sender over TCP, step by step in [Modes 1 and 2](docs/guides/testing-a-sender.md#modes-1-and-2-step-by-step-spec-zr2q-part-a-iii), and refused for a program. `atc-router` changes tools with a macro the firmware runs (`[changer] macro`, `config/macros/atc-router/tc.macro`, spec zr2q part B): `machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-macro.toml --gcode tests/fixtures/tool-change-macro.nc --speed 0 --exit-when-idle --events raw.txt --rebased run.txt --dump end.json` shows `T2 M6` (drop, pick, measure, return), see [A macro changer](docs/guides/testing-a-sender.md#a-macro-changer-t2-m6-on-the-atc-router-spec-zr2q-part-b). Everything the motors would do is written to `run.events.txt`;
`run.rebased.txt` is the same with the waiting times of the sender removed, so it is identical for
identical jobs. Ctrl-C stops it. Open the result later with `machsim-server --events run.rebased.txt`.

A test of a sender (a connector) starts the same machine from a scenario file and reads its state as JSON, see
[Testing a sender](docs/guides/testing-a-sender.md): `machsim-ctl run --scenario s.toml --dump end.json --control m.sock
--tcp 0`, then `machsim-ctl dump --control m.sock` at any moment.

**Test a sender with faults.** The same run can break the wire on purpose and start over between tests. Put `[[fault]]`
tables in the scenario (a failing reply at a line, a dropped cable, a garbled `ok`, a buffer that stops answering, a soft
reset before a line), read what fired in the dump, and run many tests in a row against one `machsim-ctl`:

```bash
machsim-ctl run --scenario tests/fixtures/scenarios/fault-all-kinds.toml --events run.events.txt \
    --dump end.json --control m.sock --tcp 49714
machsim-ctl dump  --control m.sock                      # the state, with every fault and whether it fired
machsim-ctl reset --control m.sock                      # the next test: fresh firmware, same scenario, same connection
```

A fault can also fire at an exact simulated time (`time = 2.0`) or machine position (`position = { x = [50, 300] }`), or hold a
reply back (kind `delay`): the real firmware's clock stops at the fault point, so a soft reset at X 50 gives `ALARM:3` on the same
step in every run, also under load, and an `ok` that is 1.5 simulated seconds late costs a fraction of a second of wall time at `--speed 0`.

The faults change only what crosses the wire; the firmware is the real one and is never faked. Details and the cases to
know (an injected error against the firmware's own repeated one, reconnecting after a drop, faults on the simulated clock):
[Testing a sender](docs/guides/testing-a-sender.md#provoking-the-hard-cases-faults-at-a-line-spec-kthx-part-b).

A real machine instead of a machine file: `--machine db:sienci-altmill-4x8` (any entry of the open machine database, see
[Machine database](docs/config-formats.md#machine-database-spec-95sn)); `machsim-ctl machines` lists the 64 machines and placeholders (53 entries; a machine with interchangeable parts such as the Ortur Laser Master 3 is one entry with a choice per part, named `db:<entry>--<variant>--<variant>`). The
simulator takes the machine's work area and speeds from the vendor's documents, marks every value it had to assume, and
sets the `$` settings of grblHAL to match.

### 4b. Test a sender against the app (the server as a machine)

```bash
target/release/machsim-server --live --machine probe-router --job probe-demo --tcp 127.0.0.1:5000 --pty
tcp 127.0.0.1:5000
pty /dev/pts/7
target/release/machsim-app            # in a second terminal
nc 127.0.0.1 5000                     # or Curvyo's connector, ioSender, UGS: any GRBL sender
```

`--live` without `--gcode` is the sender source: the controller (grblHAL; `--controller fluidnc` works too) is on as soon
as the server is, and the sender, not the server, drives it. The app shows the **Connect your sender to** strip (the
address and the serial device with Copy buttons, and whether a sender is connected), the lines the sender sends in the
**Received** tab (`G`; a line the firmware refused is red with its answer), the tool moving and the stock being cut. `--tcp`
takes a port or `addr:port` (`0` picks a free port, the default is `127.0.0.1`), `--pty` a serial device; `--tcp` and `--pty`
alone already mean `--sender`.

Holds belong to the sender: at an `M6` (a manual changer), an `M0` or the sender's `!` the app shows the Hold card, and the
sender presses cycle start (`~`) itself. The card only asks which tool you put in (**Mounted tool**; Enter or a click in the
list), which changes the cut like `Continue` does for a program run. `Stop` turns the controller off and disconnects the
sender (a sender that connects then reads `the controller is off`); `Start` turns it on again with a fresh stock on the same
address. Change the job (stock, work zero, plate) before the first line arrives: the controller restarts with the new setup.

A TCP address that is not loopback (`0.0.0.0:5000`, the address of your network card) is refused unless you add
`--open-to-network`: anyone who can reach the computer can then move the simulated machine, GRBL's protocol has no password.
`machsim-ctl run --tcp` follows the same rule. The step-by-step guide for connector tests:
[Testing a sender](docs/guides/testing-a-sender.md#watching-the-sender-in-the-app).

### 4c. Start the server alone (every flag, or one file)

You do not need the app to start a sender setup. Either give every parameter on the command line:

```bash
target/release/machsim-server --machine db:sienci-longmill-mk2-30x30 --tools probe-tools --material pine \
  --controller grblhal --tcp 127.0.0.1:5000
```

or put the same parameters into one TOML file (`config/scenarios/longmill-sender.toml` is an example) and start from it:

```bash
target/release/machsim-server --scenario config/scenarios/longmill-sender.toml
```

Then connect the Curvyo connector (or `nc 127.0.0.1 5000`, ioSender, UGS) to the address, and optionally start
`target/release/machsim-app` to watch. Flags win over the file (`--scenario x.toml --machine hobby-router`),
`--print-scenario` writes the effective setup as a file and exits (`machsim-server <flags> --print-scenario > my.toml`), and
the app's **Save setup as file** (Job tab, Files; Ctrl+Alt+S) writes the setup of the run it shows to
`config/scenarios/<name>.toml` and prints the command to start it. All keys and flags:
[Scenario](docs/config-formats.md#scenario-specs-kthx-and-2vw2). A file with an error is refused with
`<file>:<line>:<column>: <message>`; a TCP address that is not loopback needs `open_to_network = true` under `[sender]`
(or `--open-to-network`).

### 5. The 3D view

| Input | Does |
|---|---|
| `Space` | play / pause / replay at the end |
| `Home` | back to 0 s |
| `←` `→` (`Shift`: 10 s) | seek 1 s |
| `[` `]` | slower / faster (0.1x up to max) |
| left mouse drag, wheel | orbit, zoom |
| right or middle mouse drag | pan |
| `1` `3` `7` | front, side, top view |
| `0` | default view: isometric, framing the stock and the path (until the camera is moved) |
| `F` | frame the whole machine |
| `M` | machine frame (gantry, carriage, spindle body) on or off; off by default, the view shows the cutter |
| `T` / `S` | trail / stock on or off |
| `Tab` | readout panel (position, speed, tool, spindle) |
| `P` | Job panel: the job, its stock, machine, tools, material |
| `R` | reload the configuration files |
| `Shift+L` | the server's log, when the app started the server (`L` alone is the Tools tab) |
| `Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+S` | undo, redo, save the job |
| `Esc` | clear the stock selection; cancel a drag |

`machsim-app --screenshot out.png [--screenshot-at <seconds>] [--screenshot-key f]` plays the run and saves a
picture instead of opening a window; `--screenshot-key` presses a view key (`f`, `m`, `0`, `1`, `3`, `7`) first.

### 6. Machines, tools, material

The files live in `config/` (`machines/`, `tools/`, `materials/`; examples: a hobby router with a
manual tool change, an ATC router with a 6-slot rack, pine and acrylic). Copy one, change it, then
pick it with `--machine`, `--tools`, `--material` or in the Setup panel and press `R`. Every key is
documented in [`docs/config-formats.md`](docs/config-formats.md). An error names the file, line and
column. For a quick test without files: `--stock x0,y0,x1,y1,thickness` (the box lies on the table), `--cell <mm>`,
`--tool 1=flat:6` (also `ball:<d>`, `v:<d>:<angle>`).

**The table and the travel.** The grey table is the machine's clamping surface (the optional `[table]` of a machine file: `top_z`,
`size`, `offset`; catalog machines use `cnc.table` where the database states it, else the travel plus 20 mm on every side). The
white box is the travel, the volume the tool tip can reach, labelled "Travel 560 × 910 × 145 mm"; the part below the table top is
dashed. The stock lies on the table unless its job, material or `--stock` flag says where; a tool that goes below the table top
raises the warning `tool_in_table`, a stock sunk into it `stock_in_table`. Details: [`docs/config-formats.md`](docs/config-formats.md), "Table".

A job (`jobs/<name>.toml`, `--job <name>`) keeps one setup: the three files, the block of material on the table (its
position and size, typed in the Job panel or dragged and resized in the view), the work zero and the positions of the
touch plate and the tool setter; see [`docs/config-formats.md`](docs/config-formats.md).

A tool change (`M6 T2`) in the program swaps the tool after the machine's change time; on an ATC
machine the view shows the rack and the slot in use.

**Editing the tool library (Tools tab, `L`).** The tab lists the tools of the library and edits them: click a row, then change
the number, name, kind (flat, ball, V), diameter, V angle, flutes, flute length (the cutting length, shown only) and gauge
length (from the spindle's gauge line to the tip: the number that moves the tip in the simulation), and the library's own name
above the list. `Enter` or leaving a field sends the value, `Esc` takes it back; a value outside the file format's limits stays
in the field in red with its limit under it. `+`, the copy button and `x` add, copy and remove a tool (`Insert`, `Ctrl+D`,
`Delete`); `Ctrl+Z` and `Ctrl+Shift+Z` undo and redo (50 steps). While the run stands still, the selected tool is drawn in the
3D view as the spindle's tool, marked "Preview T2", and follows each keystroke: a longer gauge length reaches lower.

The changes live in the server first: the run restarts with them (the recorded path stays, so a wider tool cuts wider). The file
changes only on **Save** (`Ctrl+S`; the library has a dot while it differs from its file) or **Save as** (`Ctrl+Shift+S`, a name
of `a-z`, `0-9`, `-`, `_`): the server writes `<config>/tools/<name>.toml`, the app writes no file. Save keeps the comments, blank
lines and key order of the file it replaces. A name that exists asks "Replace?"; switching library, New, `R` or another machine
while the library has unsaved changes asks "Discard changes?". While a live run runs or holds the tab is read-only (stop the
run); Save as still copies the library. Save job and Save setup wait for an unsaved library ("Save library" does both).
Try it: `machsim-server --events tests/fixtures/3axis-lines.events.txt.gz --machine hobby-router --tools hobby-tools`,
`machsim-app`, Tools tab, select T2, change the diameter 3 to 4, Save as `my-tools`; then `--tools my-tools` loads it.

**The machine remembers its library and its magazine (Tools tab, MACHINE and MAGAZINE).** The line under the form says which
library the machine uses ("Uncle Phil Volksfräse VF1: `my-tools` (remembered)" or "not remembered"). **Use for this machine**
(the library has to be saved and unchanged) makes the server write `<config>/machine-tools/<machine>.toml`
(`machine-tools/db/<id>.toml` for a machine of the database, `machine-tools/generic-3axis.toml` for the built-in one);
**Forget** deletes that file. The check box "Use for this machine" of Save as is ticked, so one Save as does both. From then on
the machine brings its library: `--machine <name>`, `Configure`, and choosing the machine on the start screen (the row "Tools
my-tools saved" in its details; the Tools drop-down picks another library for that Open only). A `--tools` flag, a job's `tools`
and a scenario that name a library are never replaced by a memory. A memory file that is broken, or names a library that is gone,
is only a warning in the Job tab. On a machine with a magazine each slot has a drop-down of the library's tools (dot while it is
not what the machine remembers); the changed slots are remembered with the library. File format and precedence:
[`docs/config-formats.md`](docs/config-formats.md), "Machine tools". Try it: `machsim-server --events
tests/fixtures/3axis-lines.events.txt.gz --machine atc-router --tools atc-tools`, `machsim-app`, Tools tab, slot 3 gets T5, Use for
this machine; restart with `--machine atc-router`: the rack shows T5 in slot 3.

### 6a. Homing and limit switches

A machine can have limit or home switches (spec [anjs](specs/anjs-limit-home-door-estop-inputs/specification.md) part A1):
`limit_min` and `limit_max` per axis in a machine file ([`docs/config-formats.md`](docs/config-formats.md), "Switches and homing"),
and for every catalog mill with `homing = true` assumed ones at X -1, Y -1, Z +1 mm (the start screen tags them `assumed`; the
Uncle Phil Volksfräse VF1 is one). The switches go into the real grblHAL through the simulator's inputs, so `$H` is the
firmware's own homing cycle and a move into a switch with `$21=1` is its own `ALARM:1`.

1. `machsim-server --scenario config/scenarios/vf1-sender.toml`, then `machsim-app` (or **Start server**, pick the VF1 and
   **Nothing: a sender connects**), and connect your sender to `127.0.0.1:5000`.
2. Jog away from the corner (`$J=G91 X200 Y300 Z-50 F3000`), then send `$H`. The chip says `Homing Z · seek`, the Z switch's
   square beside the travel box lights while it is pressed, then X and Y run to theirs (`Homing X Y · seek`, `pull-off`,
   `locate`); at the end the readout shows `Homed X Y Z` and the machine at 0, 0, 0 as the firmware's `MPos` says.
3. A machine without home switches (the built-in one, a machine file without switch keys, a catalog machine whose `homing`
   is false or unstated) cannot home, as on the real thing: its setup has `$22=0`, the firmware answers `$H` with `error:5`,
   and the app says `The firmware refused $H (error:5): this machine has no home switches, so homing is off ($22=0).`; the
   readout shows `Homing: no home switches`. (2026-12-21, the customer's answer to Frage 8jfp. Only a scenario that sets
   `$22=9` itself gets the firmware's endless seek and `ALARM:9`, with `No switch on Z in this machine's model` on the view.)

The same works from a program (`machsim-ctl run --machine db:unclephil-volksfraese-vf1 --gcode` with `$H` as its first line)
and in a recording. The state dump has `inputs`, `states` and `homed`.

Part A2 of the same spec adds three things:

- **Shut-off switches.** `stop_min` and `stop_max` per axis in a machine file are switches wired into the machine's power, not
  only to a firmware input. `config/machines/volksfraese-vf1.toml` is the customer's Volksfräse VF1 (560 x 910 x 145 mm, table
  800 x 1200 mm): the front switches (X and Y low, Z high) home it, the rear ones (X and Y high, Z low) shut the motors off.
  Run `machsim-server --scenario config/scenarios/vf1-file-sender.toml`, connect your sender and send `G0 Y500` from the
  middle of the table: the machine runs into the Y shut-off switch at Y 911 and stops there. The controller stays on and
  connected, believes it moved on to Y 500, and with the scenario's `$21=1` raises its own `ALARM:1` through the limit input.
  The app lights the switch's outlined marker red, the chip says `Motors off`, and the line under it says what to do: **Stop**,
  then **Start** switches the machine on again at its start position. `machsim-ctl run` ends with
  `Power cut: the shut-off switch Y max at Y 911.000` and a non-zero status; the dump has `power_cut`.
- **Normally closed contacts.** `limit_contact = "nc"` on an axis with a home switch: its input is active while the switch is
  released, so `?` shows `Pn:X` at power-on until the firmware inverts the pin with `$5` (bit 0 for X).
- **Lasers.** A catalog laser with `homing = true` gets X and Y home switches and the cycle lines `$44=3`, `$45=0`, `$46=0`:
  `$H` homes X and Y and never moves Z.

### 6a-2. Door, e-stop, reset, feed hold and cycle start from a script

Part B of the same spec ([anjs](specs/anjs-limit-home-door-estop-inputs/specification.md)) lets a scenario press the firmware's own control
inputs at an exact place, so that your connector can show `Door`, `Hold` and `Alarm`. A `[[fault]]` of `kind = "input"` has
`pin` (`door`, `estop`, `reset`, `hold`, `start`), `level` (`on`, `off`), an optional `duration` in seconds and one trigger: `position`, `time`
or `line` ([`docs/config-formats.md`](docs/config-formats.md), "Control inputs"). The firmware is the real grblHAL and reacts as on a machine; every run
puts the change on the same step, also on a busy host.

```text
machsim-ctl run --scenario tests/fixtures/scenarios/door.toml --events /tmp/e.txt --rebased /tmp/r.txt \
    --dump /tmp/end.json --control /tmp/m.sock --tcp 49715 --speed 1
```

1. The door scenario opens the door at X 50 for 2 s. Connect to `127.0.0.1:49715` and send `G1 X100 F600`: the machine slows down
   with the firmware's own deceleration (`$120`; 4 mm at the default settings) and stops, `?` shows `Door:2` while it slows down, then `Door:1` and `Pn:D` for 2 s of the firmware's clock, then `Door:0` (the door closed, the
   machine waits for the cycle start). `~` finishes the move at X 100.000.
2. `tests/fixtures/scenarios/estop.toml` presses the emergency stop at X 30: the move ends on that step with the firmware's own
   `ALARM:10` and `[MSG:Emergency stop - clear, then reset to continue]`, `?` shows `Pn:E`. Neither `$X` nor a soft reset unlocks it while the input is
   on; with `estop-release.toml` the input goes off before your fourth line and `0x18`, then `$X` (after `[MSG:'$H'|'$X' to unlock]`), bring the firmware back to `Idle`.
3. A reset input in motion is the firmware's `ALARM:3` as after `0x18`; a feed hold input stops the machine in `Hold:0` and a cycle start input
   (a `line` trigger: the line your sender sends next waits until the machine stands) resumes it.

What a sender sees for each, and how it recovers: [`docs/guides/testing-a-sender.md`](docs/guides/testing-a-sender.md), "Door, e-stop and the other
inputs". The state dump has the pressed inputs (`inputs`), the firmware's states (`states`) and each fault's time and position (`faults`);
the app shows the firmware's state in the chip (`Door`, `Hold`, `Alarm 10`) when it plays a recording of such a run.

### 6b. Test a laser cutter

A laser machine is a machine file with `kind = "laser"` and a `[laser]` table (power, `S` of full power, an optional power curve,
air assist), or any laser of the machine database (`db:<id>`, listed on the start screen with the kind Laser). On the real grblHAL
it runs in laser mode: the server sends `$32=1`, `$30=<s max>`, `$31=0` before the job's lines, and the view shows what the
firmware really does with `S`.

1. `target/release/machsim-app`, **Start server**, pick `Diode laser 10 W` (or a laser from the catalog), the controller
   grblHAL and **Nothing: a sender connects**, then **Open**. (From the command line:
   `machsim-server --scenario config/scenarios/laser-sender.toml`.)
2. Connect the Curvyo connector (or any G-code sender) to the address in the Connect strip (`127.0.0.1:5000` in the scenario).
3. The head (a dark box with a nozzle, no tool) moves; the beam is drawn only while the output is on and `S` is above 0, and
   its strength is `S` / `S max`. In `M3` the beam is lit during `G1` moves and off during `G0`; in `M4` the power follows the
   speed, so it rises in the first and last millimetres of a move. `M8` lights a cyan air ring when the machine has air assist.
4. The readout shows `Laser M4 · S500 · 50 % · 5.0 W` (the power of the curve) and `Air assist on`.

To try it from a file: open `laser-square.nc` (a square at `M4 S500`, a diagonal at `M3 S500` and a line at `M3 S1000`) with the machine
`diode-laser-10w`, or `machsim-ctl run --scenario tests/fixtures/scenarios/laser.toml --gcode config/programs/laser-square.nc`.
A tool change (`T2 M6`) on a laser gives one warning (`tool_change_on_laser`) and no tool is drawn; a program that moves Z on a laser
without a Z axis gives one `z_without_axis` warning. The keys of the laser file and of a laser material are in
[`docs/config-formats.md`](docs/config-formats.md).

**What the sheet shows (spec [qrdr](specs/qrdr-laser-cutter-support/specification.md) part C).** A laser run needs a material with a
`[laser]` table (`plywood-3mm`, `acrylic-3mm`, `cardboard-2mm`, `anodised-aluminium` ship). The sheet keeps the energy per area every
cell received from the firmware's real power and the real motion: it darkens from the material's `mark` dose to its `dark` dose, a
material with `ablate` is removed by depth and a cell is cut through when the depth reaches the sheet's thickness (the bed shows through
the hole, outlined in the `CUT` colour). Try `config/programs/laser-engrave-cut.nc` (a raster and a circle cut in two passes) on
`plywood-3mm` and on `acrylic-3mm` (`--material acrylic-3mm`): the second pass opens the hole, and the same program marks the black
acrylic pale. The Job tab's Power table section (under the warnings) lists S, watts and counted time while the run plays; the same meter
is the `laser` key of `machsim-ctl run --dump`. `M3` over-burns the start of a line while the head is slow; `M4` does not.

**Framing and hints (part D).** Beam-off motion is a thin dashed line; beam-on motion is no line, the dose shows it. The Laser
section's **Frame** toggle draws the box of all beam-off travel and the box of the marked cells; a frame at `G0` or at low power
(`M4 S10`) leaves no mark and the travel box encloses the marked box. Three warnings appear in the Job tab and in the dump:
`beam_on_still` (an `S` on a line of its own while `G1` is modal, or a lit move that ends before `M5`: it burns a spot),
`beam_outside_sheet` and `cut_without_air` (a cell cut through while `M8` is off on a machine with air assist).

### Limits today

Four controllers (`--controller grblhal|linuxcnc|fluidnc|g2core`; guides: [LinuxCNC](docs/guides/linuxcnc.md), [FluidNC](docs/guides/fluidnc.md), [g2core](docs/guides/g2core.md); FluidNC and g2core have no `G81` drill cycle, g2core runs a file to its end and has no interactive front end), 3 axes, heightmap stock (no undercuts), no probing with timed
inputs, the laser's dose map is for grblHAL only (LinuxCNC, FluidNC and g2core have no `Q` events yet). See the open
[issues](https://github.com/curvyo/machine-simulations/issues).

### Wishes and bugs

Open an issue. The project is built by an automated "software factory" from the issues
([`docs/factory.md`](docs/factory.md)).

## Working method

Spec-driven, with the same roles and rules as Curvyo: see [`CLAUDE.md`](CLAUDE.md), `specs/`,
`docs/adr/`. Contributing: [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Licence

AGPL-3.0-or-later (proposed, ADR [ad4v](docs/adr/ad4v-licence-and-firmware-boundary.md)); see `LICENSE`.

The folder `machsim-core/data/machine-database/` is not ours: it is a pinned copy of
[curvyo/machine-database](https://github.com/curvyo/machine-database) under CC0-1.0 (see its `LICENSE` and
`SOURCE.toml`), written only by `scripts/sync_machine_database.py`; fixes go to that repository.
