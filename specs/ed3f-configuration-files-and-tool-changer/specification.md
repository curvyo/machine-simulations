# Configuration files, tool table and tool changer

Status: Done (PR #20)
Priority: Must
Origin: Customer (epic mw9q, slice 5)

Issue: https://github.com/curvyo/machine-simulations/issues/6. Epic: [mw9q](../mw9q-machine-simulator/specification.md) (criteria 4 and 5).
Depends on: [m585](../m585-stock-removal-3axis/specification.md) (stream format 2, `Stock`, tool values, the `--stock`/`--tool` flags this slice replaces), [b9zd](../b9zd-server-and-3d-view/specification.md) (server, app), [w51j](../w51j-core-step-events-position/specification.md) (`Machine`, `ToolChanged`); live source needs [yq50](../yq50-front-ends-run-alone/specification.md) part A. Decision record: [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md) option A.

## Goal

The machine, its tools and the material are data, not code. The customer edits a TOML file, presses
"Reload" in the app and sees another machine, other tools or another block of material, without
recompiling or restarting the app. A program with `M6` swaps the tool in the simulation and the view
after the machine's change time, with a tool table and a magazine behind it.

## Users

- A maker who has a hobby router with manual tool changes, or one with an automatic tool changer (ATC), and wants the simulation to look like that machine.
- A Curvyo developer who pins a machine, tool library and material in CI by file name.

## Parts (build A first)

- **Part A**: the three formats and `format_version` 1, parser and validation with file and line, the tool table and changer in `machsim-core` (`machsim_core::config`, `machsim_core::changer`), stream format 3, `machsim-server` flags and the `Configure`/`Reload` messages, shipped example files, `docs/config-formats.md`. Headless, no GPU.
- **Part B**: `machsim-app` panels: setup (pick and reload), tool table, magazine, warnings and errors. Logic tested headless as in b9zd and m585.

## Scope

In:
- Files, TOML, UTF-8, each with `format_version = 1` as first key (Proposal: files are small and versioned like the stream; ADR whf1):
  - `machines/<name>.toml`: name; per axis X, Y, Z `steps_per_mm` and `travel_min`/`travel_max` (mm); `[changer]` with `kind = "manual"` (default) or `"magazine"`, `change_time_s` (simulated seconds, 0 to 600, default 0 for manual), for a magazine `slots` as `[[changer.slot]]` with `slot` (1-based) and `tool` (number), and the rack position for the view (`rack_x`, `rack_y`, `rack_z`, `pitch`, mm).
  - `tools/<name>.toml`: a library name and `[[tool]]` entries: `number` (1 to 99), `name`, `kind` (`flat`, `ball`, `v`), `diameter` (mm, > 0), `angle` (degrees, only for `v`, 10 to 170), `flutes` and `length` (mm; shown in the panel, not simulated, as in m585).
  - `materials/<name>.toml`: `name`, `color` (`#rrggbb`) and the stock blank `[stock]`: `x0`, `y0`, `x1`, `y1`, `thickness`, `cell` (the values of m585 `Stock` and its limits). Material properties such as hardness stay out (ADR whf1: name and colour only). (Proposal: the blank lives in the material file; a separate stock file is not needed yet.)
- Validation: unknown keys, a wrong type, a missing key, a value out of range, duplicate tool numbers or slots, `travel_min >= travel_max`, a `format_version` that is not 1 are errors. Every error is one line `<file>:<line>:<column>: <what is wrong, with the key and the allowed range>`; the first error stops loading that file and nothing is partly applied. A magazine slot whose tool is not in the loaded tool library is a warning (the files are loaded independently), not an error.
- Config directory `--config <dir>` (default `config/` next to the working directory) with the three subfolders; names are file stems. Server flags `--machine <name>`, `--tools <name>`, `--material <name>`; without them the built-in `generic-3axis`, the default stock and the default tools of m585 apply, so every b9zd and m585 test stays valid. The flags `--stock`, `--cell`, `--tool`, `--no-stock` of m585 stay as overrides on top of the files (Frage yjr6); `--no-stock` still wins over a material.
- Stream format 3 (`format_version` 3): `Hello` gets `config` (`machine`, `tools`, `material` names or `null` for built-ins), `available` (names found in the three folders), `changer` (kind, `change_time_ns`, slots with tool numbers, rack) and `warnings`; new messages `ToolChange` (`at_ns`, `from`, `to`, `slot` or `null`, `duration_ns`) at the start of a change, `Warning` (`at_ns`, `code`, `text`), and client messages `Configure` (`machine`, `tools`, `material`, each optional) and `Reload`. `Tool` keeps its meaning: it is sent when the swap is done.
- Tool change (core, `machsim_core::changer`): when the firmware's `ToolChanged` event (the tap's `<tick> T <n>`) arrives at time t, the server sends `ToolChange` at t, the simulated machine stands still (no step events fall in the wait; the position is unchanged) and `Tool` follows at t + `change_time`; the stock cutting uses the new tool from then on. Every later event of the run is shifted by `change_time` (a deterministic rebasing of the timeline in the core, like the idle gaps of yq50), so `duration_ns` and seeks include the waits. A machine with `change_time_s = 0` behaves as m585 does today.
- Unknown tool number: see Frage 330y; default A.
- Reload (recorded source): `Reload` or `Configure` re-reads the files, and if all are valid, the server sends `Hello` (new config), `Reset`, a whole-grid `StockDelta`, and restarts the run paused at 0, as a new client would see it. If a file is invalid, the server sends `Error` with code `config` and the error line, and the old configuration stays active and unchanged.
- Shipped examples in `config/`: `machines/hobby-router.toml` (manual changer, 300 x 180 x 60 mm, 250 steps/mm), `machines/atc-router.toml` (magazine of 6 slots, 8 s change time, 600 x 400 x 120 mm), `tools/hobby-tools.toml` (flat 6, flat 3, ball 3, V 60 degrees 10 mm), `tools/atc-tools.toml` (6 tools), `materials/pine.toml` and `materials/acrylic.toml`; `docs/config-formats.md` documents every key with an example and the valid range.
- `machsim-app` (Part B): setup panel, tool table, magazine, warnings (see UX notes).

Out:
- Live source: it uses the files named at start; `Configure` and `Reload` answer `Error unsupported` (the firmware run is not restartable by the view, Frage f7vs of b9zd). No file watching: reload is a button or a key, never automatic (Proposal).
- Kinematics other than a 3-axis Cartesian gantry, 4/5 axes, a lathe (slice 11); glTF machine models and a drawing of the arm or carousel moving (the view swaps the tool and marks the slot; the firmware moves nothing during a change).
- Material properties, feeds, spindle limits, tool wear, tool length offsets (TLO) and their effect on Z.
- Importing Curvyo's CNC machines and materials (Frage fce1, default A: independent); saving files from the UI; an editor for the files in the app; file dialogs.
- Controller settings (`$100`, `$341`, ...) generated from the machine file: the sender or `--setup` (yq50) still sends them. The machine file's `steps_per_mm` must match the firmware's `$100..$102`; a mismatch is not detected (a known limit, said in `docs/config-formats.md`).
- Probe-based tool length measurement and the automatic touch-off modes of grblHAL (the tap cannot set pins, yq50).

## What grblHAL needs for M6

Source: `spike/README.md`, ADR aafb and the spike transcripts on `origin/spike/firmware-tap` (grblHAL Simulator, core `ed377fe`).
- The tap hooks `grbl.on_tool_changed`: one line `<tick> T <tool>` when the controller has made the tool current. It is sent when the tool change is finished, after the sender's cycle start, not when `M6` is read.
- Tool change mode `$341=0` ("normal"): the controller stops in state `Tool` after `M6` and waits for cycle start (`~`); the spike used exactly this, and a plain stdin stream stops at the first `M6` (`stdin-3axis-stuck-at-M6`). The sender must send `~` when `?` shows `Tool` (yq50 criterion 3, b9zd criterion 15 do this). The modes `$341` 1 to 3 (manual or automatic touch-off) need the probe input, which the tap cannot set yet (yq50 Out); they are not claimed to work. Not verified: any other value.
- `T<n> M6` sets the tool and changes it; the spike's program used `T1 M6` and `T2 M6` with `$341=0`. Whether `M6` without `T` or a repeated `T1 M6` emits an event is not verified: the changer reacts to every `ToolChanged` it gets and never invents one.
- GRBL 1.1 has no `M6`; this slice follows the grblHAL target (yq50, Frage yw06 A). For firmware without a changer the machine file may still say `magazine`; only the events decide.
- The firmware keeps its own tool number (`T:` in `?`); the simulator takes tool numbers from the events and never from `?` (ADR aafb), so a tool number the firmware accepts but the library lacks is possible and is the unknown-tool case.

## Acceptance criteria

Part A (`machsim-core`, `machsim-server`; fixtures in `machsim-core/tests/fixtures/config/` and `machsim-server/tests/`; expected values come from this spec and the files, not from the code).

Formats and validation:
1. Given the shipped `config/` files, then every file parses and validates, and each documented key of `docs/config-formats.md` occurs in at least one shipped file or a fixture (a test lists the keys of the doc and checks this).
2. Given `hobby-router.toml`, then `Machine` has X 0..300, Y 0..180, Z -60..0 mm at 250 steps/mm and changer kind `manual` with change time 0; given `atc-router.toml`, then kind `magazine`, change time 8 s, six slots numbered 1 to 6 with the tool numbers of the file.
3. Given `hobby-tools.toml`, then tool 1 is a flat end mill of 6 mm, tool 2 a flat of 3 mm, tool 3 a ball of 3 mm and tool 4 a V of 60 degrees and 10 mm; `pine.toml` has stock 0..100 x 0..60, thickness 20 mm, cell 0.5 mm (*0.15 mm since issue 33, lead note 2026-12-12, m585 adrs.md*), and a colour that parses as `#rrggbb`.
4. Given a file with a syntax error, an unknown key, a wrong type, a missing key, an out-of-range value (cell 6, angle 5, tool number 100, `change_time_s` 601, `steps_per_mm` 0), a duplicate tool number, a duplicate slot, `travel_min >= travel_max`, or `format_version` 2, then loading returns exactly one error of the form `<file>:<line>:<column>: <message>` whose line is the line of the offending key (for a duplicate, of the second occurrence; for a missing key, of the table header), the message names the key and the limit, nothing panics, and no partly loaded value exists. One fixture per case (at least 14), the expected line numbers written by hand. *Lead note (2026-12-12): an error about a key names the key; a syntax error names file, line and column.*
5. Given a magazine slot with a tool number that the loaded library does not contain, then loading succeeds and the `Hello.warnings` list has one `unknown_slot_tool` line naming the machine file, the slot and the number.
6. Given a missing file name, then the error names the file, the folder searched and the names that exist.
7. Given the same files loaded twice, then the values are equal; `machsim-core` gets at most one new dependency (a TOML parser with spans, permissive licence, ADR note), still has no I/O, clock or thread dependency, builds for `wasm32-unknown-unknown` and keeps `#![forbid(unsafe_code)]`; files are read by `machsim-server`, `machsim-core` takes text.

Tool table and changer (core):
8. Given a machine with change time 0 and the fixture `3axis-fast-a`, then the stream, the `StockRun` result and the final position equal the m585 results (criterion 10 of m585, the library `tests/fixtures/config/equivalent/` makes T1 and T2 flat 6 mm).
9. Given `ToolChanged { tool: 2 }` at 10.000 s, a changer with change time 5 s, and a next step event originally at 12.000 s, then `ToolChange` is sent at 10.000 s with `from` 1, `to` 2 and `duration_ns` 5 000 000 000, `Tool` 2 at 15.000 s, the next step at 17.000 s, the position does not change between 10 s and 15 s, and the run's `duration_ns` is 5 s longer per change; cuts after 15 s use tool 2 and none use it before.
10. Given a magazine machine, then `ToolChange.slot` is the slot of tool `to` (or `null` if not in the magazine, with a `Warning not_in_magazine` once per run and tool number, and the swap still happens); given a manual machine, then `slot` is always `null` and no magazine warning is ever sent.
11. Given a tool number that is not in the library, then the behaviour of Frage 330y's default A holds: one `Warning unknown_tool` naming the number at the time of the change, the tool is the default flat 6 mm of m585, the run continues. With the library of criterion 3 and `T7 M6`, the stock cut afterwards equals that of a flat 6 mm.
12. Given two changes to the same tool number in a row, then both are performed with the full change time (the changer reacts to events, never to a comparison), and given a `ToolChanged` while a change is still running (cannot happen with one firmware; unit test only), then the second waits for the first.
13. Given any seek to a time inside a change wait, then `Position` equals the one before the change, the tool is the old one, and `ToolChange` is repeated at the seek's `Reset` only if t is inside the wait (so a client shows "changing" with the remaining time); given a seek after it, then the stock and tool are those of an uninterrupted run (m585 criterion 15 with changes).

Stream and server:
14. Given every message of format 3 including `Hello` with `config`, `available`, `changer`, `warnings`, `ToolChange`, `Warning`, `Configure` and `Reload`, when encoded and decoded, then the result equals the original, one line each; a `Hello` of format 1 or 2 to this decoder fails naming the supported and the found version (as b9zd criterion 2).
15. Given `machsim-server --config config --machine atc-router --tools atc-tools --material acrylic --events 3axis-fast-a`, then `Hello` names the three, lists `available` as the file stems of the three folders sorted, carries the machine's travel and changer, the material's stock and colour and the library's tools, and playing it at `Speed max` ends at `Ended` with every change delayed by 8 s.
16. Given no config flags, then `Hello.config` is all `null`, the machine is `generic-3axis`, and the stream equals the m585 stream except for `format_version` 3 and the new fields (a test compares the position and stock messages byte for byte).
17. Given invalid flags (unknown machine name, invalid file, `--machine` with a folder missing) or a file with an error, then `machsim-server` exits non-zero with the one-line error of criterion 4 or 6, leaves no socket file and starts nothing.
18. Given a connected client and `Configure { machine: "atc-router" }` on a recorded run, then the server sends `Hello` with the new config, `Reset`, a whole-grid `StockDelta`, `State` paused at 0, and the same run played again shows the new travel and changer; `Configure` with a name that does not exist or an invalid file gives `Error config` with the criterion 4 or 6 text and the old config keeps working unchanged (the next `Play` produces the old stream).
19. Given a file changed on disk (a test rewrites `pine.toml` with another thickness) and `Reload`, then the next `Hello` shows the new stock without restarting the server; given the changed file is invalid, then `Error config` with its file and line and the old stock stays. No file is watched: without `Reload` nothing changes (epic criterion 4).
20. Given a live source, then `Configure` and `Reload` answer `Error unsupported`, and a late client still gets `Hello`, `Reset`, the whole grid and, if a change is running, `ToolChange` with the remaining duration.
21. Given the m585 flags together with files (`--machine`, `--stock 0,0,50,50,10`), then the flag wins for the stock, the rest comes from the files, and `--no-stock` gives `Hello.stock` null; `--tool 2=ball:3` overrides tool 2 of the library; the order of precedence is flags, then files, then built-ins (Frage yjr6).
22. Given `Speed max` on `3axis-fast-a` with the ATC example, then streaming takes at most the thread CPU time ceiling of m585 criterion 14 plus 10 percent (the changer adds no per-event cost beyond a lookup; measured as there, ceiling five times above the first measurement).

Part B (`machsim-app`; Bevy `MinimalPlugins`, no window, no GPU):
23. Given `Hello` format 3, then the setup panel lists three drop-downs filled from `available`, the current choice marked, and a Reload button; choosing another entry sends exactly one `Configure` with that name and nothing else; `R` sends `Reload`; for a live source the drop-downs and button are disabled with the tooltip "live run: not available".
24. Given `Error config`, then the panel shows the text (file, line, column) in the error colour until the next `Hello` or a successful `Configure`, and the scene is unchanged.
25. Given `Hello.changer` of kind `magazine` with 6 slots, then the scene has 6 slot markers at the rack position and pitch (within 0.001 mm), each showing the tool shape and diameter of its tool; given kind `manual`, then no rack is drawn.
26. Given `ToolChange` with slot 3, then the slot marker is highlighted and the panel shows "Tool change T1 -> T3, 8.0 s" counting down by `at_ns`; at `Tool 3` the tool in the scene has the shape of tool 3 (m585 criterion 23), the highlight goes out and the readout shows tool 3; a `Reset` during a change clears the highlight unless the repeated `ToolChange` (criterion 13) arrives.
27. Given `Hello.tools`, then the tool table panel lists number, name, kind, diameter (and angle for V), flutes and length of each tool, the current one marked, in the order of the number; `Warning` lines are shown in a list (newest first, at most 50) with their time; a warning does not stop playback.
28. Given a `Hello` with another `format_version`, then b9zd criterion 25's message applies; given the server goes away, then the panels keep their last content marked "Disconnected" and the next `Hello` replaces them.
29. Given `cargo nextest run --workspace`, then criteria 23 to 28 run in the gate without a display; a screenshot test (`#[ignore]`, nightly) with the ATC example at a tool change shows the rack and the highlighted slot, and the tester views the PNG.

## UX notes **(Proposal; no UX engineer runs before this slice)**

- One collapsible left panel "Setup" (key `P`): the three drop-downs Machine, Tools, Material (current entry bold; a trailing "(built-in)" for the defaults), a Reload button ("R"), a status line (green "loaded", red error with file and line, yellow warnings count). Below it the tool table (compact, 4 columns: T, name, kind and size, flutes) and the magazine as a list of slots "1: T1 6 mm flat" with the active slot highlighted. The right readout panel of b9zd gets the line "Tool change: T1 -> T3, 3.2 s left" while one runs.
- In the 3D view the rack is a row of small tool silhouettes (the tool shapes of m585) on a bar at the configured rack position; the highlighted slot is orange (the trail colour is the only other orange in the scene, and the trail is thin). No arm or carousel animation. *Lead note (2026-12-12, issue 32, (Proposal)): the rack shows the detailed tools of issue 32 (flutes, end shape), not turning; the example `atc-router.toml` has `rack_z = 0`, so that the rack stands on the table, whose top is now the stock's bottom.*
- A reload keeps the camera and the speed, puts the run back at 0 and says so in the status line.

## Fragen

**Frage 330y (TOOL)**: What happens when the program changes to a tool number that is not in the tool library (the firmware accepts any number)? A: warn once per number, continue with a flat 6 mm end mill (the m585 default), cutting goes on (recommended: the simulation never stops where the machine would not stop; the warning is visible in the panel and in the stream). B: warn and cut nothing with that tool until a known tool is chosen (shows a missing library entry as an uncut block). C: stop the run with `Error` (strict; useless for a long recorded run). Default: A. Changing it is one branch in `changer.rs`.

**Frage yjr6 (FLAGS)**: Keep the m585 flags `--stock`, `--cell`, `--tool`, `--no-stock` next to the files? A: keep them as overrides, flags before files before built-ins (recommended: CI and quick experiments need no file; nothing accepted is removed). B: remove them; files only (one way to do it; m585 said slice 5 "replaces" them). Default: A.

**Frage bm1h (SWAP)**: When does the view swap the tool during a change? A: at the end of the change time (recommended: the tool is in the spindle when the machine continues; the wait shows the old tool and a countdown). B: at the start (the new tool is shown at once; the wait is only a pause). Default: A.

Decided as **(Proposal)**, vetoable at the demo: TOML, `format_version` 1 per file, names as file stems, the config folder layout, the blank stock inside the material file, tool numbers 1 to 99, change time 0 to 600 s, unknown keys are errors, a missing library tool in a slot is a warning, no file watching, no arm animation, the rack drawn as silhouettes, `Configure` and `Reload` unsupported for live runs.

## Links

Requirements: epic [mw9q](../mw9q-machine-simulator/specification.md) slice 5. ADRs: [adrs.md](adrs.md). Issue: #6. PR: (set when opened)
