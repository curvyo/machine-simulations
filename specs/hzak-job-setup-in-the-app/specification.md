# Set up the job in the app: stock, touch plate, tool setter, manual tool change

Status: Done (PR #60, PR #62, PR #67, PR #72); Fragen pke1 and 3bke built with default A
Priority: Should
Origin: Customer (issue #51, 2026-12-13); the job file, drag with snapping, the live Setup state and tool substitution are Proposals

Issue: https://github.com/curvyo/machine-simulations/issues/51. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on (all Done): [b9zd](../b9zd-server-and-3d-view/specification.md) (stream, app, playback),
[m585](../m585-stock-removal-3axis/specification.md) (stock grid), [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md)
(config files, Setup panel, `Configure`/`Reload`, changer), [n030](../n030-tool-length-sensor/specification.md) (setter, plate, gauge
lengths, rule file), [8s5x](../8s5x-gcode-panel/specification.md) (program lines, stream 5).
UX: [ux-notes.md](ux-notes.md). Decisions: [adrs.md](adrs.md).

## Goal

The customer sets up a job in the app instead of in TOML files: puts a block of material on the table, gives it a length, width and
thickness, moves it to where it is comfortable (drag in the 3D view or type numbers), puts the touch plate and the tool setter where
they belong, picks the tool that is in the spindle, and keeps all of this as a job. On a machine without a tool changer the
simulation stops at a tool change like the machine does, asks which tool goes in, and continues when the customer says so. The
panels get a calmer, clearer look and fewer steps for every task.

## Users

- A maker with a hobby router (manual tool changes, touch plate) who wants to try a program on the block they will actually clamp.
- A developer who wants a reproducible setup (one job file) next to a recorded run in CI.

## What happens today with a manual changer (read from the code and fixtures on `main`, 77f6b98; not run)

- **`M6` in a live grblHAL run** (`machsim-server --live`, `machsim-ctl run --gcode`): the setup sends `$341=0`; after a line with `M6`
  the built-in sender (`machsim-firmware-io/src/sender.rs`, `wait_for_tool_change`) polls `?` until `<Tool`, then sends `~` itself.
  So the change happens, but nobody is asked: the firmware's `T` event swaps the simulated cutter after the machine's `change_time_s`
  (0 for a manual changer unless the file sets one). The app shows "Tool change T1 -> T2" for that time and a new tool.
- **`M6` in a recorded run**: the same from the recorded `T` event; the playback never stops.
- **No `M6`**: nothing changes the cutter. A lone `T2` gives no event (ed3f: not verified). Before the first `M6` the cutter is the
  default flat 6 mm with gauge 0, and the app has no control to pick another tool.
- **`M0` (program pause, the usual manual-change point of GRBL post-processors)**: grblHAL holds (`<Hold:0|...>`, the state the
  `probe-and-hold` transcript shows) and nobody sends `~`; the sender waits for `ok` and gives up after 300 s (`REPLY_WAIT`), the
  live run fails. FluidNC does not hold for `M6` (fixtures README); LinuxCNC handles `M6` itself.
- **An external sender** (ioSender through `machsim-ctl run --tcp`, yq50) shows its own tool-change dialog and sends `~`; that works and
  is not changed here.

## Parts (each is a demo; build in this order)

- **Part A: job file, stock size and position.** `jobs/<name>.toml`, `--job`, stream format 6 with the job in `Hello`, `SetJob`,
  `SaveJob`, `NewJob`; in the app the Job tab with the Stock section, numeric fields, selecting, dragging, edge and corner handles,
  snapping, nudging, undo, saving. Demo: a recorded run (`3axis-lines`), the block made 160 x 90 x 18 mm, dragged to X 50 Y 40,
  saved as a job, the server restarted with `--job`, the same block is there.
- **Part B: live Setup state, work zero, touch plate and tool setter.** A live run waits in Setup until Start (Frage pke1), Stop and
  Start again without restarting the server, the work zero anchored to the stock and sent as `G10 L2 P1`, plate and setter placement
  (drag and fields), the rule file written from the job. Demo: live grblHAL with `probe-router`, plate dragged to X 80 Y 40, Start, the
  program probes the plate at its new place.
- **Part C: manual tool change.** The tool in the spindle at the start (`M61` to grblHAL), holds at manual `M6` changes (recorded and
  live) and at `M0` (live), the Continue action with a tool picker (mount another tool than the program asks for), the `Continue`
  message that makes the server send `~`. Demo: recorded `3axis-lines` stops at `T2 M6`, the customer mounts T3 instead, continues and
  sees the ball end mill cut; then live grblHAL stops at `M0`, the customer picks T2 and presses Continue.
- **Part D: visual polish pass.** Tokens in one theme module and `docs/design-system.md`, tabs instead of stacked panels, sections,
  icon toggles, no truncated text at 1280 x 800, hidden empty sections. Demo: before/after screenshots of the same three states.

## Scope

In:
- **Job file** (Proposal, ADR note in [adrs.md](adrs.md)): `config/jobs/<name>.toml`, `format_version = 1`, ed3f validation rules
  (unknown keys, types, ranges are errors with `<file>:<line>:<column>`). Keys, all optional except `format_version`:
  - `machine`, `tools`, `material`: names as in `Hello.available`; missing: the server's current choice (flags, then built-in).
  - `[stock]`: `x`, `y` (the corner with the lowest X and Y, machine mm, -100 000 to 100 000), `length` (along X), `width` (along Y)
    (each above 0, at most 100 000 mm), `thickness` (above 0, at most 1 000 mm), `top_z` (optional; default: the stock lies where the
    material's blank lies, its bottom at material `top_z - thickness`, and the job's `thickness` moves only the top). Without `[stock]`:
    the material's blank. The cell size is the material's `cell`, enlarged to the next multiple of 0.05 mm that keeps the grid at
    4 000 000 cells or fewer (Proposal: a large block never fails, it gets coarser; the effective cell is in `Hello.job`).
  - `[origin]`: `anchor` = `"machine"` (default: work zero is the machine origin, nothing is sent, today's behaviour), `"front-left"`,
    `"front-right"`, `"back-left"`, `"back-right"`, `"centre"` (front = lowest Y, left = lowest X; Z is the stock top).
  - `[touch_plate]`: `x`, `y` (centre, machine mm); overrides the machine file's plate position; size and thickness stay the machine's.
    A job plate on a machine without a plate is an error naming the key.
  - `[tool_setter]`: `x`, `y` (centre); overrides the machine file's setter position; diameter and `top_z` stay the machine's. Same
    error without a setter in the machine file.
  - `[tool_change]`: `start_tool` (1 to 99, the tool in the spindle at time 0; missing: none, today's default tool), `confirm` (bool,
    default `false`: stop at a manual tool change and wait for Continue), `[[tool_change.mount]]` with `program` and `tool` (1 to 99
    each, `program` unique: when the program asks for `program`, `tool` is mounted instead).
- Precedence: flags (`--stock`, `--tool`, `--machine`, ...), then the job, then the files, then the built-ins. `--job <name>` on
  `machsim-server`; `Hello.config.job` names it.
- **Stream format 6** (the next free number; whichever spec is built second renumbers):
  - `Hello.job`: `name` (or null), `dirty` (unsaved changes), the job values as above with defaults filled in, the effective `cell`,
    the computed work zero (`origin_point`: x, y, z or null for `machine`); `Hello.available.jobs`; `Hello.live` (`setup`, `running`,
    `held`, `ended`, or null for a recorded run); `Hello.controls` gains `Start`, `Stop` (live), `Continue` (both).
  - Client messages: `SetJob { job }` (the whole job values; name and dirty are the server's), `SaveJob { name }`, `NewJob`,
    `Configure` gains `job` (load that file), `Start`, `Stop`, `Continue { tool }` (tool optional).
  - Server messages: `Job { job }` (job info changed without a restart: save, name, `confirm`), `LiveState { at_ns, state }`,
    `Hold { at_ns, reason, from, to, suggested, line }` (`reason` `tool_change` or `program_pause`; `to` the programmed tool or null;
    `suggested` the tool the mount table maps it to; `line` the program line of the `M6`/`M0` when the server sent it, else null);
    `Tool` and `ToolChange` gain `programmed` (set only when a different tool is mounted).
  - Error codes: `job` (invalid values or file), `save` (name or write failed), `running` (job change during a live run), `not_held`.
- **Server, recorded run**: `SetJob` that changes stock, plate, setter, origin, start tool or mounts restarts the run as `Configure`
  does (ed3f criterion 18: `Hello`, `Reset`, whole grid, `State` paused at 0); one that changes only `confirm` sends `Job`. The
  recorded path never changes: a moved block is cut wherever the recorded path runs (Proposal). With `confirm` and a manual changer
  the clock stops at every `ToolChange` it reaches while playing (`Hold`, `State` paused); `Play` or `Continue` goes on.
- **Server, live run** (Part B on; Part A refuses `SetJob` in live runs with `unsupported`): states `setup` (no firmware process, job
  editable), `running` (job locked), `held` (inside `running`: waiting for Continue), `ended` (job editable; an edit goes back to
  `setup` with fresh stock). `Start` creates a fresh run directory, writes the rule file from the job, starts the firmware, sends the
  setup lines (`$341=0`; `M61 Q<start_tool>` when set; `G10 L2 P1 X.. Y.. Z..` when the anchor is not `machine`, 3 decimals), then
  the program. `Stop` sends soft reset (0x18), stops the firmware and ends the run; the cut stays.
- **Holds, live grblHAL** (Part C): after a line with `M6` on a manual changer with `confirm`, the sender does not send `~` when the
  firmware reports `<Tool`; the server sends `Hold` and waits for `Continue`. After a line with `M0` the sender polls `?` and on
  `<Hold:0` the server sends `Hold program_pause` (whatever `confirm` says: the program asked for the pause). `Continue { tool }`
  with a tool other than the programmed one adds a mount (`M6`) or inserts a manual change at the hold time (`M0`); before `~` the
  server rewrites the rule file for the mounted tool and the patched simulator re-reads it at cycle start (ADR note; fallback there).
  Magazine changers, `confirm = false` and `machsim-ctl run` keep today's automatic `~`.
- **App**: Job tab (job choice, Files, Stock, Work zero, Probes, Tool), direct manipulation in the 3D view, Hold card, Start/Stop,
  undo/redo, saving, the theme (see [ux-notes.md](ux-notes.md)).
- Examples: `config/jobs/pine-sign.toml` (hobby-router, hobby-tools, pine; stock x 50, y 40, length 160, width 90, thickness 18;
  anchor `front-left`; `start_tool = 2`; `confirm = true`) and `config/jobs/probe-demo.toml` (probe-router, probe-tools, pine-probe;
  plate at x 80, y 40; setter at x 250, y 150; anchor `machine`; `start_tool = 1`); `tests/fixtures/plate-at-job.nc` (`T1 M6`, then
  `G53 G0` to machine X 80 Y 40 at Z 0 and `G91 G38.2 Z-60 F200`); `tests/fixtures/m0-change.nc` (`T1 M6`, a cut, `M5`, `M0`, a second cut); a "Job" section in
  `docs/config-formats.md`.

Out:
- Changing the tool at any moment of a paused recorded playback (Frage 3bke, default: not now); holds at `M0` in recorded runs (the tap
  writes no event for a hold; a later tap event `H` could add it); `M1` (grblHAL skips it unless its optional-stop input is on).
- Holds and the work zero for FluidNC, LinuxCNC and g2core (grblHAL only; the others keep today's behaviour and the Hold controls are
  not listed in their `Hello.controls`).
- Choosing or changing the program in the app (the server's `--gcode`/`--events` stay fixed), several programs in one job, a program
  path in the job file.
- Rotated stock, non-rectangular stock, fixtures and clamps, stock that is not a full block (pre-cut), a plate lying on the table.
- Editing machine, tool library or material files from the app (only jobs are written; 2026-12-22: tool libraries are written from the app since spec [a9j7](../a9j7-tool-library-editor/specification.md), machine and material files still are not); plate and setter sizes, setter `top_z`.
- Pausing, seeking or changing speed of a live run (Frage f7vs of b9zd stays); jogging; probing from the app.
- Any data leaving the machine (job files are local files in the config folder).

## Acceptance criteria

Expected values come from this spec and the example files, not from the code. Core and server tests use the stand-in, recorded
fixtures and a socket client as in b9zd; the app tests run headless (Bevy `MinimalPlugins`, no window); tests that need the real
simulator are `#[ignore]` (nightly).

Part A: job file and stock

1. Given `config/jobs/pine-sign.toml`, then it loads as: machine `hobby-router`, tools `hobby-tools`, material `pine`, stock X 50..210,
   Y 40..130, thickness 18, bottom Z -20 (pine's blank is 20 mm thick with its top at 0), top Z -2, cell 0.15 mm, anchor `front-left`
   with work zero (50, 40, -2), start tool 2, `confirm` true, no mounts; `probe-demo.toml` loads with the plate centre (80, 40) and
   the setter centre (250, 150), the other plate and setter values from `probe-router`.
2. Given a job file with an unknown key, a wrong type, `length = 0`, `thickness = 1001`, `anchor = "middle"`, `start_tool = 100`,
   a mount with `program = 0`, two mounts with the same `program`, `format_version = 2`, a `machine` name that does not exist, or a
   `[touch_plate]` on a machine without a plate, then loading returns exactly one error `<file>:<line>:<column>: <message>` naming the
   key and the limit (the missing name as ed3f criterion 6), nothing partly applied; one fixture per case, line numbers by hand.
3. Given a job with a stock of 600 x 400 mm on `atc-router` with `acrylic`, then the effective cell is 0.25 mm and the grid is 2400 x
   1600 cells; given a stock of 100 x 60 mm, then the cell stays the material's 0.15 mm.
4. Given `--job pine-sign --stock 0,0,50,50,10`, then `Hello.stock` is the flag's; given `--job pine-sign --machine atc-router`, then
   the machine is `atc-router` and the rest comes from the job; `Hello.config.job` is `pine-sign`.
5. Given no `--job`, then `Hello.job.name` is null, `dirty` false, the values are those of the files (stock = material blank, anchor
   `machine`, plate and setter of the machine file, no start tool, `confirm` false), and the `Position`, `StockDelta`, `Tool` and
   `ToolChange` messages of `3axis-fast-a` and `3axis-lines` are byte-identical to format 5 apart from `format_version`.
6. Given every format 6 message (including `Hello` with `job`, `live`, `available.jobs`, and `SetJob`, `SaveJob`, `NewJob`, `Start`,
   `Stop`, `Continue`, `Job`, `LiveState`, `Hold`, `Tool` with `programmed`), when encoded and decoded, then the result equals the
   original, one line each; a format 5 `Hello` fails naming 6 and 5.
7. Given a recorded run and `SetJob` with the stock moved to x 73, then the server sends `Hello` (job `dirty` true, stock X 73..233),
   `Reset`, the whole grid and `State` paused at 0; played to the end, the `Position` messages equal those before the move. Given
   `SetJob` with `length = 0` or `x = 200000`, then `Error job` naming the field and its range, and the old job stays (the next `Play`
   gives the old stream).
8. Given `SetJob` that differs only in `confirm`, then the server sends one `Job` message and no `Reset`.
9. Given `SaveJob { name: "my-sign" }`, then `config/jobs/my-sign.toml` exists, starts with `format_version = 1`, loads (criterion 1
   rules) to the same job values, the server sends `Job` with name `my-sign` and `dirty` false, and `available.jobs` lists it in sorted
   order. Given the names `../x`, `My Sign`, an empty name or 65 characters, then `Error save` naming the rule (`a-z`, `0-9`, `-`, `_`,
   1 to 64, starting with a letter or digit) and no file is written; given an unwritable folder, then `Error save` with the system's
   reason and the job stays dirty. A save replaces an existing file through a temporary file and a rename.
10. Given `Configure { job: "pine-sign" }`, then the job's machine, tools and material are used and the run restarts as criterion 7;
    given `NewJob`, then the job is the one of criterion 5 for the current files except `confirm` true, name null, `dirty` true
    (it exists only until saved).
11. Given a live run (Part A only) with `--job pine-sign`, then the stock is the job's from the start, `SetJob` answers `Error
    unsupported` ("a live run keeps the job it started with"), and `SaveJob` works.
12. Given `Hello` with `pine-sign`, then the Job tab shows the job choice (`pine-sign`, the entries of `available.jobs`, a dot after the
    name while `dirty`), New, Save and Save as, and the Stock section with X 50, Y 40, Length 160, Width 90, Thickness 18 (shortest
    form up to 3 decimals) and the read-only lines "Top Z -2", "Cell 0.15 mm".
13. Given the Length field, when the user types `120` and presses Enter, then exactly one `SetJob` is sent with length 120 and every
    other value unchanged; Esc restores 160 and sends nothing; `0`, `-5`, `abc` and `100001` send nothing, mark the field invalid and
    show the range under it; leaving a field with a valid value sends it like Enter.
14. Given the top view (`7`) of `pine-sign` (picking as pure functions of camera, viewport and stock), when the user clicks the stock
    top, then the stock is selected and nothing is sent; when the user then presses on it and moves by the screen distance of +23.4
    mm in X and releases, then a ghost follows at X 73 (1 mm snap) during the drag and exactly one `SetJob` with x 73 is sent at the
    release; with Alt held, x 73.4. A press that starts outside the selected stock orbits the camera and sends nothing; a press on an
    unselected stock orbits too.
15. Given a drag that brings a stock edge within 8 px of the travel's X or Y limits, the machine origin's X 0 or Y 0 lines, or the
    travel's centre lines, then the edge snaps to it and a guide line is drawn along it; with Alt held nothing snaps.
16. Given the selected stock, then 8 handles are shown (corners, edge middles); dragging the right edge handle by +40 mm gives length
    200 with x unchanged, the left edge by -10 mm gives x 40 and length 170, a corner changes both axes; length and width never go
    below 1 mm; during a drag the footprint is kept inside the XY travel.
17. Given a stock typed outside the travel (x = -50), then it is accepted, drawn, and `Hello.warnings` has one `stock_outside_travel`
    line naming the axis.
18. Given the selected stock, when Left/Right/Up/Down is pressed, then it moves by 1 mm (Shift: 10 mm) along X/Y, and presses less
    than 300 ms apart send one `SetJob`; with nothing selected the arrows seek as b9zd says; Esc clears the selection.
19. Given a drag and a field edit, when Ctrl+Z is pressed twice, then two `SetJob` messages restore the earlier values in turn;
    Ctrl+Shift+Z (or Ctrl+Y) redoes; a new edit clears the redo steps; at most 50 steps; loading another job or `NewJob` clears the
    history.
20. Given a `dirty` job, when the user chooses another job, New, or Reload, then an inline row "Discard changes?" with Discard and
    Cancel appears and nothing is sent until Discard; Esc cancels. Ctrl+S saves under the current name (Save as when it has none).
21. Given a live run (Part A only), then the Stock fields and handles are disabled with the tooltip "live run: the job is fixed while
    it runs"; given the server goes away, then the tab is read-only and marked "Disconnected" (ed3f criterion 28).

Part B: live Setup state, work zero, plate and setter

22. Given `machsim-server --live --gcode grblhal-3axis.nc --job pine-sign` (stand-in), then no firmware process is started, `Hello.live`
    is `setup`, `controls` lists `Start` and `Stop`, the scene has the job's stock, and `SetJob` in `setup` answers as criterion 7 does
    for a recorded run (without `State`).
23. Given `Start`, then the stand-in receives `$341=0`, `M61 Q2`, `G10 L2 P1 X50.000 Y40.000 Z-2.000` in this order before `N1`, the run
    directory is new, and `LiveState running` follows; with anchor `machine` and no start tool only `$341=0` precedes `N1`. While
    running, `SetJob` answers `Error running` ("stop the run to change the job") and `Start` answers `Error running`.
24. Given `Stop` while running, then the stand-in receives 0x18, the firmware process is gone within 5 s, `LiveState ended` and `Ended`
    follow and the stock keeps its cuts; a following `SetJob` sends `Hello` with fresh stock and `LiveState setup`; a following `Start`
    sends `Reset` and the program again from `N1`. A run that ends by itself ends in `ended` the same way.
25. Given the anchors `front-left`, `front-right`, `back-left`, `back-right`, `centre` with `pine-sign`'s stock, then the work zero is
    (50, 40), (210, 40), (50, 130), (210, 130), (130, 85), Z -2 in each, in `Hello.job.origin_point` and in the `G10` line.
26. Given `probe-demo` and `Start`, then the rule file has `box 1 16250 6250 23750 13750 -2500` (plate 30 x 30 at (80, 40), top Z -50,
    T1 gauge 40, 250 steps/mm) and `disc 1 62500 37500 1250 1250 -7500` (setter at (250, 150)), and the core's contact function and the
    rule lines agree on 100 000 fixed-seed random positions per tool (as n030 criterion 6).
27. (Nightly, real grblHAL) Given `probe-demo` and `plate-at-job.nc`, then the plate probe reports `[PRB:80.000,40.000,-10.000:1]`;
    with the plate moved back to (20, 20) by `SetJob` before `Start`, the same program ends in `ALARM:5`.
28. Given the selected plate, then it is dragged on the stock top and stays wholly on the stock, snaps (8 px) to the stock's edges,
    corners and centre lines; Plate X and Y fields set it as criterion 13; moving the stock moves a plate that lies on it by the same
    amount in the same `SetJob`. The setter is dragged on the table top, kept inside the XY travel, with Setter X and Y fields.
29. Given a live run, then the transport shows Start (Space) in `setup` and `ended` and Stop while `running` or `held` (no key); the
    chip shows "Live · Setup", "Live · Running", "Live · Held" or "Live · Ended"; Job fields, handles and the job choice are disabled
    while running with the tooltip "live run running: stop it to change the job".
30. Given an anchor other than `machine`, then the scene shows a work-zero marker (three 20 mm axis lines in the axis colours at 60 %
    opacity) at `origin_point`, and the Work zero section shows a five-point anchor picker with the current point filled.

Part C: manual tool change

31. Given a recorded run of `3axis-lines` with a job with `start_tool = 3` and the built-in machine, then cuts before the first `T`
    event use tool 3 of the library and the readout shows "Tool T3"; given no start tool, then today's default (flat 6 mm, gauge 0).
32. Given that run with `confirm = true` and `Speed max`, `Play`, then the clock stops at the time of the first `ToolChange` (to T1):
    `Hold { reason: tool_change, to: 1, suggested: 1, line: null }` and `State` paused, and no `Position` after that time; `Play` or
    `Continue {}` goes on, the run stops again at T2 and reaches `Ended` after the second Continue. A `Seek` to before a change and
    `Play` stops there again; a `Seek` past it does not. `confirm = false` or a magazine machine never stops (the format 5 stream).
33. Given the hold at T2 and `Continue { tool: 3 }`, then the job gets the mount `program 2 -> tool 3` (`dirty`), `Tool { tool: 3,
    programmed: 2 }` follows, cuts after the change are those of the ball 3 mm, and the stock at `Ended` equals that of a run started
    with this mount (the server re-simulates from 0 to the hold time when a mount changes); the next hold for T2 has `suggested` 3.
34. Given `Continue` without a hold, then `Error not_held`; given `Continue { tool: 7 }` with a library without T7, then `Error
    bad_message` naming the tool, and the hold stays.
35. Given live grblHAL (stand-in) with a manual changer and `confirm = true`, when the stand-in reports `<Tool|...>` after `N4 T1 M6`,
    then the server sends `Hold { line: 4 }` and `LiveState held` and no `~` reaches the stand-in for 2 s; after `Continue {}` exactly
    one `~` arrives and `LiveState running` follows. With `confirm = false`, a magazine changer or `machsim-ctl run`, the `~` is sent
    automatically as today (yq50 and ed3f criteria unchanged).
36. Given live grblHAL with `m0-change.nc`, when the stand-in reports `<Hold:0|...>` after the `M0` line, then the server sends `Hold (Lead note 2026-12-15, Proposal: where this criterion names a `ToolChange`, it applies when the changer takes time (`change_time_s` above 0); the shipped hobby router has 0 and sends only `Tool`, as ed3f criterion 1 says. The test uses a copy of the machine with 2 s.)
    { reason: program_pause, line: <the M0 line>, to: null }`; `Continue { tool: 2 }` makes a `ToolChange` to 2 with `programmed`
    null at the hold time, then the `~`; the second cut uses T2; `Continue {}` only sends `~`.
37. Given a mount or manual change on a machine with probes, then the rule file is rewritten before the `~` so that the firmware's
    current tool number carries the mounted tool's thresholds; (nightly, real grblHAL) after an `M0` hold with T1 (gauge 40) mounted
    while the firmware holds T2, a setter probe reports Z -30.000, not -37.500.
38. Given a hold, then the Hold card shows the title ("Tool change" or "Program paused, line n"), the programmed tool with its
    silhouette, a tool picker preset to `suggested`, and Continue (Enter; Space continues with the preset); Up/Down and digits choose a
    tool; the card goes away at the next `State` playing or `LiveState running`, or at a `Reset`.
39. Given the Tool section, then "In spindle" shows the current tool with a picker (`C` opens it); it sets the start tool (one
    `SetJob`) in a recorded run paused at 0 and in live `setup`/`ended`, chooses the tool for Continue during a hold, and is disabled
    otherwise with the tooltip "the tool changes at a hold or before the start"; the readout shows "Tool T3 (program T2)" while a mount
    applies.

Part D: visual polish

40. Given the app, then every colour, spacing and text size of the panels comes from one theme module whose tokens are the table in
    `docs/design-system.md` (a test greps `machsim-app/src/ui/` for colour literals and egui colour constants outside it: none).
41. Given the tokens, then each text colour on its background has a contrast ratio of at least 4.5:1 (secondary text 4.5:1, disabled
    text exempt), computed by a test from the token values; every clickable control is at least 24 x 24 px.
42. Given 1280 x 800 and the shipped examples (`probe-router` live in `setup`, `3axis-lines` recorded at line 22, the hold at T2), then
    no label in the Job tab, the readout or the bar is clipped (a headless test lays out each text and compares its width with its
    column).
43. Given the left column, then Job and G-code are tabs (`P` shows the Job tab or hides the column when it is shown, `G` the same for
    G-code); the Warnings section exists only with warnings; the tool list shows one row per tool (silhouette, number, size, name) with
    gauge, flutes and length in its hover card; the bar's toggles show their state by a pressed background, not by a changed word.
44. Given the nightly screenshot run, then PNGs of the three states of criterion 42 exist and the tester views them against the layout
    sketch in [ux-notes.md](ux-notes.md).

## UX notes

In [ux-notes.md](ux-notes.md) (ux-engineer, 2026-12-13).

## Fragen

**Frage pke1 (LIVE START)**: A live run starts today as soon as the server starts. To place the block and the plate before the firmware
moves, should a live run wait for Start in the app? A: yes, it waits in Setup until Start (Space or the Start button); Stop and Start
again run the program anew without restarting the server (recommended: a setup that the firmware already ran past is useless, and a
second run no longer needs a server restart). B: it starts at once as today; job changes apply only after Stop and Start. C: it waits
only when the server is started with `--job`. Default: A. Changing it is one branch in the live source's start.

**Frage 3bke (CHANGE ANYWHERE)**: In a recorded run, may the customer change the tool at any moment while the playback is paused (a change
the recording does not have, kept in the job by program line)? A: not now; the tool changes before the start and at the holds (`M6` on a
manual machine, `M0` live) (recommended: covers the manual-change programs and keeps a recording reproducible). B: yes, in this spec (needs
line markers, a list of inserted changes in the job, and re-simulation at every insert). Default: A.

Decided as **(Proposal)**, vetoable at the demo: the job as its own file in `config/jobs/` (no writing into machine or material files),
the stock's corner plus length and width, the thickness moving only the top, the automatic coarser cell, the anchor names and default
`machine`, `M61` for the start tool, `confirm` default `false` without a job and `true` in jobs the app creates, holds always at live
`M0`, mounting another tool than the program asks for, re-simulation when a mount changes, the rule file re-read at cycle start, select
before drag, 1 mm snap with Alt to turn it off, 8 px snap distance, the stock kept inside the travel while dragging, tabs instead of
stacked panels, Stop without a key, stream format 6.

## Links

Requirements: epic [mw9q](../mw9q-machine-simulator/specification.md). ADRs: [adrs.md](adrs.md). UX: [ux-notes.md](ux-notes.md).
Issue: #51. PR: (set when opened)
