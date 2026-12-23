# UX notes: One start and the machine picker

Spec: [specification.md](specification.md). Author: ux-engineer, 2026-12-14. Cross-spec note (architect, 2026-12-14): these notes
are also the picker of spec [95sn](../95sn-machine-catalog-from-the-open-database/specification.md) part C (its own UX notes are
superseded); the tag "default" is `assumed` (95sn's origin word); a disabled row's tooltip is the entry's `why_not`; there is
no "catalog not loaded" state (the snapshot is compiled in); the sketch's LongMill values are the snapshot's. Everything here is a **(Proposal)**, vetoable at
the demo. Tokens, type, spacing and the tab layout are those of hzak part D ([hzak ux-notes](../hzak-job-setup-in-the-app/ux-notes.md),
"Visual design direction"); nothing new is added to the token table.
Cross-spec note (architect, 2026-12-15): spec [2vw2](../2vw2-sender-mode-and-server-file/ux-notes.md) ("Start screen
additions") turns the Program section into "Play" with "Nothing: a sender connects" first and a "Sender port" block, and adds
the Connect strip shown after a sender Open.
Reference points: LightBurn's device wizard (find a device by vendor and model, the work area shown before it is
created), Fusion 360's machine library (search, filters by kind and vendor, a details pane), VS Code's and Blender's
start screens (recent first, one key to reopen), Figma's quick search (type at once, Up/Down, Enter).

## What "relaxed" changes, concretely

| Task | Today | After |
|---|---|---|
| Start a simulation | two terminals: `machsim-server --live --gcode ... --machine ... --job ...`, then `machsim-app` | `machsim-app`, Start server (Enter), pick, Open (Enter); or `machsim-app --serve -- <flags>` |
| Run the setup of yesterday | find the command in the shell history | `machsim-app`, Enter on the first recent setup |
| Use another machine | write or copy a TOML file with travel and steps, Reload | type part of its name, pick it from the catalog |
| Try the same program on another controller | stop the server, edit the command line, start both again | Ctrl+O, choose LinuxCNC, Enter |
| Find out why it failed | scroll the server's terminal | the Server stopped card names the exit, `L` shows the log |

## Flow

```text
machsim-app ──► server at the default socket? ──yes──► connect (as today) ──► run shown
                     │ no
                     ▼
               No server card ──Start server (Enter)──► idle owned server ──► start screen
                                                                          │
machsim-app --serve ────────────────────────────────► idle owned server ──┘
machsim-app --serve -- <flags> ──► owned server with a run ──► run shown

start screen ──Open (Enter)──► Open sent ──Hello with a run──► start screen closes, view framed
                                    └──Error open──► text above Open, the field marked, screen stays

run shown ──Ctrl+O / chip / Files' machine button──► start screen, prefilled
           (disabled while a live run is running or held)
owned server exits ──► Server stopped card ──Restart (Enter)──► same flags, last Open again
```

## Start screen (1280 x 800)

A sheet over the dimmed 3D view (view at 40 % brightness behind it, no blur), 1200 x 680, centred, `bg.panel`, radius 4.
It is not a window: the chip stays visible above it. Three columns: Recent 240, Machine 560, Setup 400.

```text
+-----------------------------------------------------------------------------------------------------------------+
| OPEN A SETUP                                                                                              [Esc] |
|-----------------------------------------------------------------------------------------------------------------|
| RECENT                 | MACHINE                                 6 machines | SIENCI LABS · CNC · catalog       |
|                        | [/ Search                                        ] | LongMill MK2 30x30                |
| > LongMill MK2 30x30   | [All 6] [CNC 5] [Laser 1]   Vendor [Any     v]     | Work area  810 x 855 mm   eeprom  |
|   grblHAL · plate-at-  | Controller [Any v]   Area >= X [    ] Y [    ]     | Z travel   120 mm         eeprom  |
|   job.nc · 12-14 16:02 | -------------------------------------------------- | Max X/Y    4000 mm/min    eeprom  |
|                        | NAME              VENDOR       KIND  CTRL    AREA  | Homing     no             eeprom  |
|   atc-router           |   atc-router      Local file   CNC   -       600x  | Steps/mm   250            assumed |
|   Recording · 3axis-   |   hobby-router    Local file   CNC   -       300x  | Changer    manual         assumed |
|   lines.events.txt.gz  |   probe-router    Local file   CNC   -       300x  | --------------------------------- |
|   12-13 09:40          |   Falcon2 22W     Creality     Laser grbl    400x  | CONTROLLER                        |
|                        | > LongMill MK2 3  Sienci Labs  CNC   grbl    810x  | (o) grblHAL (for GRBL)  machine's |
|                        |   AltMill 4x8     Sienci Labs  CNC   grblHAL 1265  | ( ) LinuxCNC                      |
|                        |                                                    | ( ) FluidNC             not built |
|                        |                                                    | ( ) g2core              not built |
|                        |                                                    | ( ) Recording                     |
|                        |                                                    | Pace  [Real time][Fast]           |
|                        |                                                    | --------------------------------- |
|                        |                                                    | PROGRAM                           |
|                        |                                                    |     grblhal-3axis.nc              |
|                        |                                                    |     m0-change.nc                  |
|                        |                                                    |   > plate-at-job.nc               |
|                        |                                                    | Path [                         ]  |
|-----------------------------------------------------------------------------------------------------------------|
| controller fluidnc is not available (only after an Error open)                                                  |
|                                               LongMill MK2 30x30 · grblHAL · plate-at-job.nc   [ Open   Enter ] |
+-----------------------------------------------------------------------------------------------------------------+
```

(The sketch shortens columns; the real list has the full area "810 x 855 x 120".)

- **Header**: "OPEN A SETUP" as a section header (11 px, upper case, `text.secondary`) and an Esc button (icon x with
  "Esc" in its tooltip) only when a run exists to go back to.
- **Recent** (left): one entry per setup, two lines: the machine's name in `text`, then "controller · file · date" in
  `text.secondary`, the file shortened in the middle when long. The first is selected when the screen opens without a
  run, so Enter reopens yesterday's setup. A setup that cannot be opened (its machine or file is gone) is drawn in
  `text.disabled`, its tooltip names what is missing. Empty: the column shows nothing but its header (no "no recent
  setups" text; the header with nothing under it says it).
- **Machine** (middle): the search field (placeholder "Search" in `text.disabled`; the field shows a magnifier icon, `/`
  in its tooltip), the filters, the count right in the header ("6 machines", "1 of 6 machines"), the list.
  - Kind: a segmented control All / CNC / Laser with counts of the rows the other filters leave.
  - Vendor: a drop-down with a checkbox per vendor and its count, "Any" when none is ticked; "Local file" is a vendor
    entry too.
  - Controller: Any / grbl / grblHAL (the values the catalog has; a local file matches any).
  - Area at least: two numeric fields X and Y in mm (scrub fields of hzak), empty means no limit.
  - The list: rows of 24 px, columns Name (bold for the current machine when opened from a run), Vendor, Kind, Controller
    ("-" for a file), Area "X x Y x Z" mm (right-aligned, monospace). The selected row has the `accent` 2 px bar at the left
    and `bg.hover`. A row whose entry has `runnable` false (a laser before qrdr part B): every cell in `text.disabled`, not
    selectable by keys or mouse, tooltip: the entry's `why_not`. No match: "No machine matches" centred in `text.secondary` and a Clear filters
    button under it.
  - Order: local files A to Z, then the catalog by vendor, then by name. No sorting by column header (one order, stable;
    the filters do the narrowing).
- **Setup** (right): three sections.
  - Machine details: vendor, kind and source ("catalog" or "file") as a caption line, the name in 15 px, then one row per
    value: label (72 px, `text.secondary`), value (monospace, right-aligned in its column), provenance tag (11 px).
  - Controller: one radio row each for grblHAL, LinuxCNC, FluidNC, g2core, then Recording. Right of a row, in 11 px
    `text.secondary`, its state: "machine's" for the machine's own controller, "not built" for one that is not available
    (row disabled, tooltip: the server's `reason`). For a catalog entry with controller `grbl` the grblHAL row reads
    "grblHAL (for GRBL)": the grblHAL simulator stands in for GRBL (issue #70). Pace: a two-button segmented control for
    grblHAL; for the others the fixed pace as plain text ("Real time" for LinuxCNC, "Fast" for FluidNC and g2core).
    When the machine has a setter or a plate, controllers without `setup` are disabled with the tooltip "this machine's
    setter and plate need grblHAL".
  - Program: the files of `programs/` for the chosen kind (G-code for a controller, recordings for Recording), rows of
    24 px, then Path: a text field for an absolute path; typing in it deselects the list row, choosing a row empties it.
- **Footer**: the error line (only after an `Error open`, `error` colour, the server's text), then right-aligned the
  summary of what Open will do ("LongMill MK2 30x30 · grblHAL · plate-at-job.nc", `text.secondary`) and the primary button
  Open (`accent.fill`) with "Enter" in its right side in the button's secondary colour (the Continue pattern of hzak).
  Disabled until machine, controller or Recording, and file are chosen; while the answer is awaited it reads "Opening".

## Defaults and sourced values

The customer must see which numbers come from the vendor and which ones the simulator made up, without a legend:

| Where the value comes from | Value | Tag (right, 11 px) | Hover on the tag |
|---|---|---|---|
| A vendor source of the catalog entry (origin `vendor` or `own`) | `text`, monospace | the source's id (`manual`, `specs`, `support`, `own`) in `text.secondary` | the source's title, `at` and URL (URL as selectable text) |
| Filled in by the simulator (95sn's origin `assumed`: steps/mm, changer, Z travel of a laser, ...) | `text.secondary`, italic | `assumed` in `warn` | "not in the vendor's documents; the simulator's default" |
| A local machine file | `text`, monospace | `file` in `text.secondary` | the file's path in the config folder |
| Not given and not needed | "-" in `text.disabled` | none | none |

The same tags appear nowhere else: the list shows only values, the details show where each comes from. A machine made
from a catalog entry keeps these tags after Open: the Job tab's Files section shows the tag `catalog` next to the machine
name, and the readout's travel is not tagged (one place for provenance is enough).

## No server, Server stopped, Server log

```text
                 +------------------------------------------+
                 | NO SERVER                                |
                 | No server at /run/user/1000/machsim.sock |
                 |                                          |
                 |                  [ Start server  Enter ] |
                 +------------------------------------------+

                 +----------------------------------------------+
                 | SERVER STOPPED                               |
                 | Exit code 1                                  |
                 | machsim-server: firmware exited early        |  <- the log's last line, `error` colour
                 |                                              |
                 |   [ Show log  L ]  [ Restart server  Enter ] |
                 +----------------------------------------------+

+-------------------------------------------------------------------------------------------------------- Server log --+
| ~/.local/state/machsim/logs/server-20261214-160233-41822.log                                      [Copy path] [x] |
| machsim-server: listening on /run/user/1000/machsim-app-41820/server.sock                                            |
| machsim-server: firmware exited early (status 1)                                                                     |
+----------------------------------------------------------------------------------------------------------------------+
```

- The cards are 400 px wide, centred over the view, `bg.raised`, radius 4, the hzak Hold card's style; the view behind
  them is dimmed as for the start screen. Start server and Restart server are the primary buttons.
- With `--socket <path>` the No server card has no button: the customer named a server to wait for.
- The Server log drawer is docked at the bottom above the bar, 12 lines high (resizable 6 to 30 lines), monospace 12 px,
  newest at the bottom; it follows new lines unless scrolled up; the path is selectable text. For a server the app did
  not start it shows one line "Server started outside the app" in `text.secondary`.

## Chip and switching (Part C)

The chip of hzak gets the setup in the middle: "Live · Setup · hobby-router · grblHAL · plate-at-job.nc · probe-demo •".
Order: source and state, machine, controller ("Recording" for a recording), file (shortened in the middle above 32
characters), job with its unsaved dot. The chip becomes a button: hover `bg.hover`, click opens the start screen
prefilled (current machine selected and scrolled into view, controller, pace and file chosen, focus in the search). The
Files section's Machine drop-down becomes a button with the same look as the hzak tool picker head: the machine's name and
its tag (`file` or `catalog`), a chevron; it opens the start screen with the machine list focused. The summary line of the
footer shows what changes ("machine: hobby-router -> AltMill 4x8"); a machine-only change keeps the job (one `Configure`).

## Keyboard (additions; the keys of b9zd, ed3f, 8s5x and hzak keep their meaning)

| Key | Action | When |
|---|---|---|
| Ctrl+O | open the start screen | connected; not while a live run runs or holds |
| Enter | Start server / Restart server / Open (the primary button of the card or screen) | a card or the start screen is shown |
| Esc | empty the search; close the start screen when the search is empty and a run exists | start screen |
| `/` | focus the search | start screen |
| Tab, Shift+Tab | Recent, Search, filters, machine list, Controller, Program, Open | start screen |
| Up, Down | move in the focused list (Recent, machines, controllers, programs) | start screen |
| a letter or digit | goes into the search | machine list focused |
| `L` | show or hide the Server log | always (no text field focused) |

While the start screen or a card is shown, no view key acts (the hzak rule "keys act only when no text field has focus"
is extended to "and no sheet or card is shown"). A key test lists the whole map for duplicates.

## States

| | Start screen | Chip | Ctrl+O, machine button |
|---|---|---|---|
| No server, default socket | not shown; No server card | "No server at <path>" | disabled |
| Owned server starting | not shown; card "Starting server" without a button | "Starting server" | disabled |
| Connected, no run | shown, no Esc | "No setup" | (screen already open) |
| Recorded run, live Setup or Ended | on Ctrl+O | setup | enabled |
| Live Running or Held | never | setup | disabled: "stop the run to change the setup" |
| Opening | shown, Open reads "Opening", every control disabled | unchanged | - |
| Owned server stopped | hidden; Server stopped card | "Server stopped (exit code n)" in `error` | disabled |
| Disconnected from a server the app did not start | hidden; b9zd's "Disconnected" | as today | disabled |

## Empty and error states

- No files in `programs/`: the Program section shows only the Path field.
- Every controller unavailable: all four rows disabled with "not built"; Recording stays.
- `Error open`: the footer's error line shows the server's text; the field it names gets the error border (the machine
  row, the controller row, the program row or the Path field) until the next change.
- The server binary is missing: the chip "machsim-server not found: <path>" in `error`, no card button (nothing to start).
- An owned server that does not listen within 15 s: the Server stopped card with "did not start within 15 s" and the
  log's last line; Restart tries again.
- Recent setups file unreadable: the column is empty; no message (the file is the app's convenience, not data).

## Review checklist (ux-engineer, part B and C)

The start screen is fully usable without a mouse in the Tab order above; focus ring `accent` 2 px; every row and button at
least 24 px high; the disabled laser rows and controllers have tooltips; no text explains how to operate the screen (the
tags, states and button labels name things only); nothing clipped at 1280 x 800 with the longest catalog name (shortened
with an ellipsis in the list, full in the details); contrast per hzak criterion 41, `assumed` in `warn` on `bg.panel` 8.4:1.

## Responsive layout (2026-12-16, lead proposal)

Decision: the start screen is specified for 1280 x 800 and up (design-system.md). Below that there is no adaptive layout:
the columns keep fixed parts and the filter rows do not wrap. The window itself cannot be made smaller than 1100 wide
(`machsim-app/src/lib.rs`, `min_width`, adrs.md "A minimum window size"); the 1100-1280 range is not a reviewed target.
Accepted scope, not a defect.

## Part C as built (2026-12-23, implementer, Proposal; each reversible in one PR)

- **The chip** is `<source and state> · <machine> · <controller> · <file> · <job •>`; a recording has no controller word, a file above
  32 characters is cut in the middle; the chip is a button (`bg.hover` while the pointer is on it) in every state in which the server
  answers, and shows the tooltip "stop the run to change the setup" while a live run runs or holds.
- **Discard changes?** is one row in the footer, left of the summary and the Open button (the sheet covers the left column, where the
  other two questions live): the label, Discard, Cancel; Esc answers it before it closes anything; Enter and Open leave it open.
- **The machine button** of the Files section is 24 px high like the drop-downs under it, the machine's name left, the tag (`file` or
  `catalog`, 11 px `text.secondary`) and a chevron right; disabled with the tooltip while a live run runs or holds.
- **Opened over a run**: the search and the filters are empty, the machine in use is selected, in bold and scrolled into view, the
  search has the keyboard (the machine list when the Files button asked). The summary of a machine-only change reads
  `machine: hobby-router -> AltMill 4x8` (one `Configure`); any other change keeps the line that names the setup.

