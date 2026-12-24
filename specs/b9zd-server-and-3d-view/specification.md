# Simulation server and 3D view of a 3-axis machine

Status: Done (PR #16); criterion 27 (screenshot) not verified on a GPU
Priority: Must
Origin: Customer (epic mw9q, slice 3)

Issue: https://github.com/curvyo/machine-simulations/issues/4. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on: [w51j](../w51j-core-step-events-position/specification.md) (Done: units, `FirmwareEvent`, parser, `Machine`, `position_at`); for the live source only, [yq50](../yq50-front-ends-run-alone/specification.md) part A (`machsim-firmware-io`).

## Goal

The customer starts `machsim-server` on a recorded event file (or a live grblHAL run), starts
`machsim-app`, and sees a generic 3-axis gantry machine whose tool moves along the recorded
or live path, with a trail, play/pause, speed from 0.1x to as fast as possible, and seeking in a
recorded file. Machine and UI are separate processes (ADR 0nvx): the server serves a state stream
over a local socket, the app is a client.

## Users

- A maker who wants to watch what a G-code job does; a developer who replays a transcript.
- Later slices (stock, config, ctl) as further clients or extensions of the same stream.

## Parts (build A first)

- **Part A**: the stream (message types and `format_version` in `machsim-core`, playback clock in
  `machsim-core`), `machsim-server` (recorded file, then live). Tested headless with a socket client; no GPU.
- **Part B**: `machsim-app` (Bevy + `bevy_egui`): scene, tool, trail, controls, camera, connection handling.
  Scene logic is tested headless (no window); pictures are checked by `--screenshot` outside the gate.

## Scope

In:
- Module `machsim_core::stream`: `format_version` (starts at 1), message types, line encoding and decoding (pure functions, no I/O).
- Module `machsim_core::playback`: play, pause, speed, seek over a recorded run with time passed in (no clock inside core).
- Crate `machsim-server` (binary, `anyhow`): `--events <file>` (a spec w51j event file, plain or `.gz`) or `--live --gcode <file.nc>` (yq50 part A), `--socket <path>`, `--machine` fixed to `generic-3axis`.
- Crate `machsim-app` (binary): depends on `machsim-core` only, `--socket <path>`, `--screenshot <png>`.
- Local socket: Unix domain socket (Linux, macOS), default `$XDG_RUNTIME_DIR/machsim.sock`, else `/tmp/machsim-<uid>.sock`, mode 0600 (Frage 8k64).
- One client at a time; the server owns the playback clock.
- Generic gantry from primitives: base and table, bridge moving in Y, carriage moving in X on the bridge, spindle head moving in Z, tool as a cylinder. glTF models are slice 5 (machine config, ADR whf1). **(Proposal)**
- Travel box (wireframe from the machine's travel), toolpath trail, position readout, orbit camera.

Out:
- Stock, material, cutting (slice 4); machine and tool config files, tool changer visuals (slice 5; `ToolChanged` only updates the tool number readout).
- Feed rate and acceleration shown in the view; work coordinates (readout is machine position); G-code display.
- Windows, remote or multi-client access, authentication, web client.
- Pausing, seeking or changing the speed of a live run (Frage f7vs); the live speed is the firmware's `--speed`.
- Starting the server from the app, file dialogs, saving settings.

## Stream (format_version 1) **(Proposal)**

One JSON object per line (`serde`, `serde_json`; permissive; debuggable with `nc -U`, and a web client can read it later).
Every message has `"t"` (type). The first server message is always `Hello`.

| Direction | Message | Fields |
|---|---|---|
| server to client | `Hello` | `format_version`, `source` (`recorded` or `live`), `machine` (name, per axis travel min and max in mm), `duration_ns` (recorded only), `controls` (the control messages the source accepts) |
| | `Position` | `at_ns`, `x`, `y`, `z` (mm) |
| | `Reset` | `at_ns`: the client clears its trail; Positions of the path up to `at_ns` follow |
| | `Spindle`, `Coolant`, `Tool` | `at_ns` and the values of `FirmwareEvent` |
| | `OutOfTravel` | `at_ns`, `axis`, `position` |
| | `State` | `playing`, `speed`, `at_ns` after every control message |
| | `Ended` | `at_ns` |
| | `Error` | `code` (`busy`, `unsupported`, `bad_message`, `failed`: the source failed, e.g. the firmware exited), `text` |
| client to server | `Play`, `Pause`, `Speed` (`factor` > 0 or `"max"`), `Seek` (`at_ns`) | |

The server starts a recorded run paused at 0 and sends `Position` for the start. Messages in
one `Position` run are in non-decreasing `at_ns` except directly after `Reset`.

*Lead note (2026-12-24, lead-proposal; issue 107): **a live run never waits for a stream client.** The firmware run and the
sender's replies do not depend on how fast, or whether, a client reads; each client has an outbox written by a thread of
its own (`machsim-server/src/outbox.rs`). What a client has not taken is bounded: from 256 KiB held on, a `Position` that
directly follows a `Position` replaces it (latest wins); every other message (stock deltas, lines, tool changes, warnings,
switches, alarms, state changes) stays, in order, up to 8 MiB held (a batch the run makes at once is taken whole; the bound is checked against what is already held); past that the client gets one `Error failed` ("reads
the stream too slowly ... reconnect") and the connection is closed. Reconnecting gives a fresh snapshot (`attach`, the same
late join every new client gets), which is why a disconnect and not an in-stream resync snapshot was chosen: no new message,
no change to `format_version`, nothing new for the client to handle. A client that reads keeps getting the whole stream
unchanged, because nothing is coalesced while it keeps up. Before this note a session blocked in the socket write and
dropped the client silently after 5 s without reading; the run itself was not slowed (measured: `$H` on the built simulator
takes 29.5 s of wall time and 30.5 s of machine time with a reading client, a client that never reads, and none).

## Acceptance criteria

Part A (`machsim-core`, `machsim-server`; tests use a socket client in `machsim-server/tests/`, a fake clock, the w51j fixtures):
1. Given every message type, when encoded and decoded, then the result equals the original, and an encoded message is one line without a line break inside.
2. Given a line that is not JSON, has an unknown `t`, a missing field, or a `Hello` with `format_version` other than the supported one, then decoding returns an error that names the line number or the version (and the supported one) and does not panic; blank lines are ignored.
3. Given `machsim-server --events stdin-min --socket <s>`, when a client connects, then the first message is `Hello` with `format_version` 1, source `recorded`, machine `generic-3axis` with travel 0..300, 0..200, -100..0 mm, `duration_ns` equal to the time of the last event, and `controls` listing Play, Pause, Speed, Seek; followed by `State` (paused, speed 1, `at_ns` 0) and `Position` 0, 0, 0.
4. Given a connected client that sends `Speed max` and `Play` on `3axis-fast-a`, then it receives a `Position` stream that ends with `Position` 0, 0, 5.000 mm (within 0.004 mm) followed by `Ended`, `Tool` 1 then `Tool` 2 at their event times, and every `Position` equals the core's `position_at(at_ns)` within 0.001 mm.
5. Given speed `max`, then no two `Position` messages are less than 10 ms simulated time apart (except the final one), `at_ns` is non-decreasing, and the number of `Position` messages is smaller than the number of step events.
6. Given a fake clock and speed 1, then each 1/60 s wall tick advances simulated time by 1/60 s and the same holds for speed 0.1 (1/600 s) and speed 10; given a run with motion, then every tick that advances time during motion yields a `Position` (30 or more per wall second at 0.1x, 1x and 10x), so slow motion stays smooth.
7. Given `Pause` while playing, then no `Position` with a later `at_ns` is sent until `Play`, and `Play` continues from the same `at_ns`; `State` is sent after each control message.
8. Given `Seek` to a time `t` in `3axis-fast-a`, then the server sends `Reset` with `at_ns = t`, then `Position` messages that trace the path from 0 to `t` (at most one per 10 ms simulated), the last with `at_ns = t` equal to `position_at(t)`; a `Seek` beyond the end clamps to `duration_ns`, a negative or missing `at_ns` is `Error bad_message`.
9. Given the playback reached the end, then `Ended` is sent once, `Play` does nothing more, and `Seek` back to 0 followed by `Play` runs it again with an identical message sequence (same fixture, same commands, same speed, same fake clock: identical bytes).
10. Given a fixture run that leaves the machine travel, then the stream carries `OutOfTravel` once per step that does so, and `Position` still shows the unclamped position.
11. Given a client is connected, when a second connects, then it receives `Error busy` and is closed, and the first is not disturbed; after the first disconnects, a new client gets `Hello` and a run restarted paused at 0.
12. Given a missing event file, an event file with a parse error (message names the line), an invalid `--socket` path, or a socket path another live server holds, then `machsim-server` exits non-zero with a one-line message naming the cause and leaves no socket file behind; given SIGINT or SIGTERM, it removes its socket file and exits 0.
13. Given speed `max`, then streaming `3axis-fast-a` to a client that reads everything takes at most 2 s of server thread CPU time (measured with thread CPU time, ADR 0nvx rules; guards against a syscall or allocation per event).
14. Given `machsim-core` and `machsim-server`, then neither depends on Bevy, egui or a windowing crate (`cargo tree` test); `machsim-core` still has no I/O, clock, thread or random dependency and builds for `wasm32-unknown-unknown`.
Live (needs yq50 part A; gate uses its stand-in process, the real simulator test is `#[ignore]`, nightly):
15. Given `machsim-server --live --gcode <fixture program>`, when a client connects, then `Hello` has source `live` and no `duration_ns`, the server starts the firmware, sends the program line by line with the `ok` handshake and `~` at the tool-change wait, and the client receives `Position` messages while the job runs, the first within 1 s of the first step, ending with 0, 0, 5.000 mm and `Ended`.
16. Given a live source, when a client sends `Pause`, `Speed` or `Seek`, then it receives `Error unsupported` and the run is not disturbed.
17. Given a live run and a client that connects late, then it gets `Hello`, `Reset` and the path so far, then live positions; a client that disconnects does not stop the run, a firmware that exits early produces `Error` with the cause and the server exits non-zero.

Part B (`machsim-app`; scene logic tested with Bevy `MinimalPlugins` and an in-process stream, no window, no GPU):
18. Given `Hello` of `generic-3axis`, then the travel box is a wireframe of 300 x 200 x 100 mm at the machine's travel (tolerance 0.001 mm), and the camera frames it (all 8 corners inside the view). *Lead note (2026-12-12, issue 21): the default camera frames the work (stock and trail; the travel box when there is neither) and follows it until the camera is moved; `F` frames the whole machine, which holds the travel box; see adrs.md.* *Lead note (2026-12-12, issue 32, (Proposal)): the framed work has room for the cutter assembly over it (tool stick-out, collet, nut and spindle nose), so the cutter stays in the picture; the travel box stays a thin wireframe.*
19. Given `Position` X = 10, Y = 20, Z = -5, then the tool tip is at the machine point (10, 20, -5) mm in the scene (Z up in the machine; one scene unit is 1 mm), within 0.001 mm.
20. Given Positions that change Y, then the bridge moves with Y by the same amount, the carriage with X, the head with Z, and the base stays; the tool is attached to the head. *Lead note (2026-12-12, issue 32, (Proposal)): bridge, carriage, Z plate and spindle body are the machine frame and are hidden by default; `M` shows them again. The scene logic moves them as before.*
21. Given a `Position` sequence, then the trail gets one point per `Position` that moved the tool, `Reset` clears it and the following Positions refill it, it keeps at most 100 000 points (oldest dropped), and toggling it hides or shows it without losing points.
22. Given control events (button click, key press), then the app sends the messages of the UX section, a speed step list of 0.1, 0.25, 0.5, 1, 2, 5, 10, 50, 100, max with `[` and `]` stopping at both ends, and for a live source the unsupported controls (not listed in `controls`) are disabled and send nothing.
23. Given `State` and `Position` messages, then the readout shows X, Y, Z in mm with 3 decimals, spindle (off or rpm and direction), coolant, tool number, and time as `mm:ss.s / mm:ss.s` (live: elapsed only); the timeline handle follows `at_ns / duration_ns`.
24. Given mouse drags of dx, dy pixels in the viewport, then yaw changes by 0.4 degrees per px, pitch by 0.4 degrees per px and is clamped to -89..89 degrees, right or middle drag pans, wheel zooms between 50 mm and 5 000 mm distance; drags that start over an egui panel move nothing; `F` re-frames (criterion 18; since issue 21 the whole machine; since issue 32 without the frame while it is hidden).
25. Given no server at the socket, then the app shows "No server at <path>" and retries once per second without blocking the frame; given the server appears, then it connects; given the server goes away or `Error` closes the stream, then it shows "Disconnected" with the last scene kept, and reconnecting clears the trail; given `Hello` with another `format_version`, then it shows "stream format <n> not supported, this app speaks <m>" and does not interpret further messages.
26. Given `machsim-app` and `machsim-core`, `cargo nextest run --workspace` runs criteria 18 to 25 in the gate without a display, GPU or network; `cargo build -p machsim-app` and clippy are part of the gate.
27. Given a machine with a display (or software Vulkan, e.g. lavapipe) and `machsim-server --events 3axis-fast-a`, when the test (`#[ignore]`, nightly or by hand) starts `machsim-app --socket <s> --screenshot out.png`, sends `Speed max` and `Play` through the stream, then after the run the PNG shows a non-empty image (not a single colour, at least 1 000 pixels in the trail colour) and the process exits 0. The tester or lead views the PNG for the visual check.

## UX notes **(Proposal; no UX engineer runs before this slice)**

Layout (one window, default 1280 x 800, resizable, dark theme per egui default):
- The 3D viewport fills the window. Ground grid 10 mm cells under the base, travel box in light grey, trail in orange, tool in steel grey, machine parts in muted blue-grey; axes gizmo at the box origin (X red, Y green, Z blue). *Lead note (2026-12-12, issue 32, (Proposal)): by default the view shows the table (dark grey spoilboard), the stock lying on it, the rack if any and the cutter assembly: spindle nose (short dark cylinder), hexagonal collet nut, collet and the tool; `M` toggles the machine frame (gantry, carriage, Z plate, spindle body).*
- Top left: a small status chip: connection state and source (`recorded: 3axis-fast-a.txt` or `live`).
- Right: a narrow readout panel (collapsible, `Tab`): X, Y, Z in mm (3 decimals), spindle, coolant, tool, time.
- Bottom bar (one row): play/pause button, restart, a timeline slider with the time (disabled for live), speed selector (the step list as a drop-down plus `-`/`+`), trail toggle, frame-view button.

Controls:
- Mouse: left drag orbits around the travel box centre, right or middle drag pans, wheel zooms (towards the centre).
- Keyboard (when no text field has focus): `Space` play/pause, `Home` restart (seek 0), `Left`/`Right` seek -1 s / +1 s (shift: 10 s, recorded only), `[`/`]` speed down/up, `F` frame the whole machine, `M` machine frame on/off (issue 32, off by default), `T` trail on/off, `Tab` readout panel, `1` front, `3` side (from +X), `7` top, `0` default isometric (yaw 45 degrees, pitch 30 degrees; since issue 21 also framing and following the work again).
- Tooltips on every button name its key. Disabled controls stay visible, greyed, with a tooltip "live run: not available".
- At the end of a recorded run the play button shows "replay" (seeks to 0 and plays).

## Fragen

**Frage 8k64 (SOCKET)**: Transport of the state stream. A: Unix domain socket in the user's runtime dir, mode 0600, Linux and macOS (recommended: local only by construction, nothing reachable from the network). B: loopback TCP on 127.0.0.1 (works on Windows, reachable by every local process and, by mistake, a bound wildcard). Default: A. Switching is one function in the server and the app.

**Frage f7vs (LIVE)**: May the customer pause, slow or seek a live firmware run? A: no, the live source is watched as it runs at the firmware's own `--speed`; pause, speed and seek exist for recorded files (recommended: pausing a firmware process needs a patch or SIGSTOP and breaks its timing). B: pause by stopping the sender (no new lines) and speed by restarting with another `--speed`. Default: A.

Decided as **(Proposal)**, vetoable at the demo: the JSON-lines encoding, the control messages, the 10 ms simulated sampling grid at high speed, primitives instead of glTF, one client at a time, paused at 0 on start, the key map, a `--screenshot` option (the factory has no eyes; used by criterion 27), machine position (not work position) in the readout.
