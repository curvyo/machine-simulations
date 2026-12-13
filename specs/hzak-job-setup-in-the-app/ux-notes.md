# UX notes: Set up the job in the app

Spec: [specification.md](specification.md). Author: ux-engineer, 2026-12-13. Everything here is a **(Proposal)**, vetoable at the demo.
Reference points: LightBurn (material placement, job origin picker), Fusion 360 setup (stock box, WCS at a stock corner), CAMotics
(workpiece box with automatic margins), Figma (select, drag, handles, nudge, scrub fields). Seen from the current screenshots
(`screens38/play-30s.png`, `screens34/plate-t1-contact.png`, 2026-12-12/13).

## What "easier" changes, concretely

| Task | Today | After |
|---|---|---|
| Make the block 160 x 90 x 18 and put it at X 50 Y 40 | open `pine.toml` in an editor, compute `x1 = x0 + length`, edit 5 keys, save, back to the app, Reload (6 steps, arithmetic) | type 5 fields, or drag the block and two handles (1 to 5 actions, no arithmetic) |
| Put the touch plate elsewhere | edit the machine file (shared by every job), Reload | select the plate, drag it on the block |
| Keep the setup | it is the files; another block size means another material file | Save (Ctrl+S) as a job; the job list switches setups |
| Use another tool | only through `M6` in the program, never asked | "In spindle" picker before the start; a Hold card at each manual change |
| Try the live run again | restart the server | Stop, change, Start |
| Read the panels | Setup and G-code stacked in 45/55 % of the height, tool table cut off at "Gauge", readout values cut off ("00:54.9" clipped), an empty "Warnings" heading, buttons that change their words ("hide trail"/"show trail") | tabs (full height each), a tool list without columns, readout 220 px with right-aligned numbers, empty sections hidden, icon toggles with a pressed state |

## Layout (1280 x 800)

```text
+--------------------------------------------------------------------------------------------------------------+
| [Job] [G-code]          |  (Live · Setup)  pine-sign •                                    | READOUT            |
|-------------------------|                                                                 | X        50.000 mm |
| JOB                     |                                                                 | Y        40.000 mm |
| [pine-sign •      v] [+]|                                                                 | Z        -2.000 mm |
| [Save] [Save as]        |                 . . . . . . . travel box (dim) . . . .          | Spindle   off      |
|  Discard changes? [Discard] [Cancel]   (only when asked)                                  | Coolant   off      |
| > FILES                 |              +---o-----------o---+  <- selected stock:          | Tool      T2       |
|   Machine [hobby-router]|              o     ghost while   o     accent outline, 8 handles| Time 00:00.0/01:12 |
|   Tools   [hobby-tools] |              |     dragging      |                              | Stock  0.0 mm3 cut |
|   Material[pine       ] |              +---o-----------o---+                              | Line   -           |
|   [Reload R]            |              |<-- snap guide (dashed accent) at X 0                | Probe  open        |
| v STOCK                 |      [plate]                                                     |                    |
|   X  [  50 mm] Y [ 40 mm]                     work-zero tripod at the anchor               |                    |
|   L  [ 160 mm] W [ 90 mm]                                                                  |                    |
|   T  [  18 mm]          |                                                                 |                    |
|   Top Z -2   Cell 0.15 mm                                                                 |                    |
| v WORK ZERO             |                                                                 |                    |
|   o---o   [machine]     |                                                                 |                    |
|   | * |  anchor picker  |        +-----------------------------------------------+         |                    |
|   o---o                 |        | TOOL CHANGE                                    |  Hold   |                    |
| v PROBES                |        | Program asks for  [/\] T2  flat 3 mm           |  card   |                    |
|   Plate  X [80] Y [40]  |        | Mount  [ T3  ball 3 mm               v]        |         |                    |
|   Setter X[250] Y[150]  |        |                              [ Continue  Enter]|         |                    |
| v TOOL                  |        +-----------------------------------------------+         |                    |
|   In spindle [T2 flat 3 v] C                                                              |                    |
|   [x] Stop at tool changes                                                                |                    |
|   [|] T1  6 flat  Flat end mill 6 mm                                                      |                    |
|   [|] T2  3 flat  Flat end mill 3 mm   <- current: accent bar, bold                       |                    |
|   [U] T3  3 ball  Ball end mill 3 mm                                                      |                    |
|   [V] T4  10 V60  V-bit 60 degrees                                                        |                    |
| > WARNINGS (2)  (only with warnings)                                                      |                    |
|--------------------------------------------------------------------------------------------------------------|
| [> Start] [|<] ====o================================ 00:00.0 / 01:12.4 | [-] [1x v] [+] | [trail][stock][frame][iso][readout] |
+--------------------------------------------------------------------------------------------------------------+
```

- **Left column**, 300 px default, resizable 260 to 480, two tabs: **Job** (`P`) and **G-code** (`G`); a key shows its tab, or hides the
  column when that tab is already shown. Tabs replace the 45/55 stacking of 8s5x: before a run the customer works in Job, during it
  they read G-code; the current tool and a running change are in the readout for the G-code tab.
- **Job tab** sections, in task order: Job (choice, New `+`, Save, Save as), Files (collapsed by default once a job is loaded: the ed3f
  drop-downs and Reload), Stock, Work zero, Probes (only when the machine has a plate or a setter), Tool, Warnings (only with warnings,
  count in the header). Collapsed state of each section is remembered for the session.
- **Chip** top left of the view: source and state, job name and the unsaved dot: "Recorded · pine-sign •", "Live · Setup · probe-demo".
- **Hold card**: centred above the bar, 400 px wide, over the view (not a modal window: the camera still works); it is the only place
  where the run asks something.
- **Readout** right, 220 px (from 190), labels left in secondary colour, numbers right-aligned monospace.

## Interaction per task

**Size and place the block (Part A).**
1. Fields: X, Y (corner with the lowest X and Y), L (length along X), W (width along Y), T (thickness). Each is a scrub field: drag
   sideways changes it by 1 mm per 4 px (Shift 10 mm, Alt 0.1 mm), click or Tab to type; Enter or leaving the field commits, Esc
   reverts. Unit "mm" inside the field, right, secondary colour. An invalid entry keeps the field open with an error border and the range
   below it in error colour ("1 to 100 000 mm"); nothing is sent.
2. 3D: click the block's top to select it (accent outline 2 px, 8 square handles 10 px, white fill with accent border, drawn on top).
   Press on the selected block and drag: a translucent ghost (40 % opacity, accent edges) follows on the table plane, the real block
   stays until the server answers; release commits one `SetJob`. Edge handles change one size with the opposite edge fixed; corner
   handles change both. Cursor: move cursor over the selected block, resize cursors over handles, grabbing while dragging.
3. Snapping, on by default, Alt held turns it off for that drag: 1 mm grid; within 8 screen px of the travel limits, X 0 / Y 0, the
   travel's centre lines; a dashed accent guide line shows each active snap. While dragging, the footprint stays inside the XY travel.
4. A small dimension label rides along the dragged edge or the block's corner ("X 73  Y 40" or "L 200") in the chip style; it is a
   readout of the value being changed, not a hint.
5. Nudge with the arrow keys while the block is selected (1 mm, Shift 10 mm); bursts within 300 ms are one `SetJob`.
6. A recorded run restarts at 0 after each committed change; the timeline shows it. In a live run before Start the stock is replaced.

**Plate and setter (Part B).** The same select/drag model. The plate moves on the block's top and cannot leave it (clamped), snaps to
the block's edges, corners and centre lines; when the block moves, a plate on it moves with it (one `SetJob`). The setter moves on
the table, inside the travel. Fields Plate X/Y and Setter X/Y (centres). Hover over a pad lightens its top by 10 %.

**Work zero (Part B).** A 5-point picker (four corners and the centre of a small square that stands for the block) plus a "machine"
option; the chosen point is filled with the accent colour. In the view a small tripod (20 mm, axis colours at 60 %) marks the work zero;
it follows the block when the block moves. With "machine" no tripod is drawn (the machine axes gizmo is the zero).

**Start tool and manual change (Part C).**
- "In spindle" picker (`C` opens it, focus inside; Up/Down, typing a number jumps, Enter chooses, Esc closes). Before the start (recorded
  run paused at 0, live Setup or Ended) it sets the start tool. At a hold it chooses what Continue mounts. Otherwise it is disabled with
  the tooltip "the tool changes at a hold or before the start".
- "Stop at tool changes" checkbox (`confirm`); only shown for a manual changer.
- Hold card: title "Tool change" (M6) or "Program paused, line 41" (M0); a line "Program asks for" with the tool silhouette, number, size
  and name (M6 only); "Mount" picker preset to the suggested tool (the mount table's choice, else the programmed tool; for M0 the current
  tool); a primary "Continue" button with "Enter" in the button's right side in secondary colour. Enter continues with the picker's tool,
  Space with the preset. Choosing a tool other than the programmed one shows the picker in the active (orange) colour, because the run
  will now differ from the program; the readout then shows "Tool T3 (program T2)".
- Recorded run: the timeline thumb stops at the change; seeking away clears the card.

**Live Start/Stop (Part B).** The transport's first button is Start (accent filled, Space) in Setup and Ended, Stop (plain, no key) while
running or held. Stop does not ask: Start runs the program again. Play, restart, the slider and speed stay disabled for live runs
("live run: not available", as today).

**Jobs.** The job choice lists `available.jobs`; the current one bold, a dot "•" after its name while unsaved. New (`+`) makes an unsaved
job from the current files. Save (Ctrl+S) writes under the current name, Save as (Ctrl+Shift+S) opens an inline name field (Enter saves,
Esc cancels; the name rule is shown below the field only when the name breaks it). When a name exists, an inline row "Replace
`my-sign`?" [Replace] [Cancel]. Switching job, New or Reload with unsaved changes asks "Discard changes?" inline. Undo/redo work on job
values only (not camera, not playback).

## Keyboard (additions; the b9zd, m585, ed3f, n030 and 8s5x keys keep their meaning)

| Key | Action | When |
|---|---|---|
| `P` / `G` | Job tab / G-code tab (hide the column when already shown) | always |
| Click, Esc | select / clear selection, cancel a drag (restores) | editable |
| Arrows (Shift) | nudge selection 1 mm (10 mm) | a selection exists; else seek as today |
| Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y | undo, redo job edits | editable |
| Ctrl+S, Ctrl+Shift+S | save job, save as | connected |
| `C` | open the In-spindle picker | when the tool can change |
| Enter / Space | Continue with the chosen / preset tool | a hold |
| Space | Start | live Setup or Ended |
| Alt (held) | no snapping; 0.1 mm scrub | dragging |

A key test lists the whole map for duplicates (8s5x criterion 23). Keys act only when no text field has focus (today's rule).

## States: what is editable

| | Job values, handles, job choice | In spindle | Continue |
|---|---|---|---|
| Recorded, at 0 | yes; a change restarts at 0 | sets start tool | - |
| Recorded, playing or paused after 0 | yes; a change restarts at 0 | disabled | - |
| Recorded, held | yes (restart) | chooses the mount | yes |
| Live Setup / Ended | yes | sets start tool | - |
| Live Running | disabled: "live run running: stop it to change the job" | disabled | - |
| Live Held | disabled (as Running) | chooses the mount | yes |
| Disconnected | read-only, "(Disconnected)" in the tab | disabled | - |

Disabled controls keep their value visible and explain themselves only by the tooltip (today's `LIVE_ONLY` pattern; no hint labels).

## Empty and error states

- No job loaded: the job choice shows "untitled" in secondary colour; Save behaves as Save as.
- No probes in the machine: no Probes section. No tool library: one row "Any number: flat 6 mm" (the built-in rule) in secondary colour.
- No warnings: no Warnings section. With warnings: header "Warnings (2)" in the warning colour, newest first, each with its time.
- `Error job`: the field that caused it gets the error border and the server's text below it until the next valid edit; the scene
  is unchanged. `Error save`: the text below the Save row until the next save or edit. `Error running`, `not_held`: not reachable from
  the UI (controls are disabled); if they come anyway, the status line of the Job section shows them for 3 s.
- `Error config` (ed3f): stays in the Files section's status line as today.
- Server gone: last content kept, "(Disconnected)", every control disabled.

## Visual design direction (Part D; becomes `docs/design-system.md`)

Dark theme only (the 3D view is dark; a light theme is not asked for). Tokens, one theme module, nothing hard-coded in `ui/`:

| Token | Value | Use |
|---|---|---|
| `bg.view` | `#171A1F` | 3D clear colour (today's 0.09, 0.10, 0.12) |
| `bg.panel` | `#1D2026` | panels, bar |
| `bg.raised` | `#262A31` | fields, buttons, cards, chip |
| `bg.hover` / `bg.pressed` | `#2E333B` / `#363C46` | hover, toggled-on buttons |
| `line` | `#323843` | section separators, field borders |
| `text` | `#E6E8EB` | values, names |
| `text.secondary` | `#A3AAB5` | labels, units, section headers |
| `text.disabled` | `#626A76` | disabled |
| `accent` | `#4C8DFF` | selection outline, focus ring, handles, snap guides (lines, never behind text) |
| `accent.fill` | `#2F6FE0` with text `#FFFFFF` | primary button (Start, Continue), the G-code highlight row (4.7:1) |
| `active` | `#FF8C1A` | the current tool, a running change, a mounted tool that differs; trail stays its own orange |
| `ok` / `warn` / `error` | `#4CC38A` / `#E5B341` / `#F2666A` | status lines, probe triggered (ok), field errors |

Contrast on `bg.panel`, computed with the WCAG formula: `text` 13.3:1, `text.secondary` 7.0:1, `active` 7.0:1, `ok` 7.4:1, `warn`
8.4:1, `error` 5.3:1, `text.disabled` 3.0:1 (exempt); `text.secondary` on `bg.raised` 6.2:1.

- **Spacing** 4-px scale: 4 (inside controls), 8 (between rows), 12 (panel padding), 16 (between sections), 24 (between groups in the
  bar). Form rows 24 px high; G-code rows 18 px (8s5x). Label column 72 px; two fields per row where they pair (X/Y, L/W).
- **Type** (egui default fonts): panel title none (the tab is the title); section header 11 px, upper case, letter-spaced 0.5 px,
  `text.secondary`; body 13 px; numbers 13 px monospace, right-aligned; small (units, captions) 11 px. No bold except the current entry.
- **Radius** 4 px on fields, buttons, the chip and the card; 0 on panels.
- **Icons**: a monochrome line icon set at 16 px for the bar (play, pause, start, stop, restart, trail, stock, frame, iso, readout) and
  section chevrons; `egui-phosphor` (MIT) if a release matches the pinned egui and passes `cargo deny`, else the same shapes drawn with
  egui's painter (no other new dependency). Tool silhouettes (flat, ball, V) are drawn by the painter at 12 x 16 px from `ToolShape`.
  Every icon button has a tooltip with its name and key ("Trail (T)").
- **Grouping**: sections instead of boxes; a hairline `line` between sections only; the bar in three groups (transport, speed, view)
  separated by 24 px and a hairline.
- **3D**: travel box at 35 % opacity (today full white, the loudest thing on screen); selection outline and handles in `accent`; the
  ghost at 40 %; guides dashed `accent`; work-zero tripod at 60 %; plate hover +10 % lightness; probe triggered `ok` (n030's green).
- **Motion**: none beyond egui's defaults; the Hold card appears without animation.

## Review checklist (tester and ux-engineer, Part D)

Keyboard reaches every control of the Job tab in visual order (Tab moves focus only inside the panel when a field has focus); focus ring
`accent` 2 px; hit targets at least 24 px; contrast per criterion 41; nothing clipped at 1280 x 800; disabled controls have tooltips;
undo covers every job edit; no text in the UI explains how to operate it.
