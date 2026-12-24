# Design system

The look of `machsim-app` (spec [hzak](../specs/hzak-job-setup-in-the-app/specification.md) part D, criteria 40 to 44). One
theme module, `machsim-app/src/ui/theme.rs`, holds every colour, spacing and text size of the panels; nothing in
`machsim-app/src/ui/` names a colour or a font size on its own (a test greps for it). This document is the table the module
implements; a test compares the contrast of every text colour with its background, computed from the token values.

Dark theme only: the 3D view is dark and nobody asked for a light one. The app is a tool people look at for hours, so the
panels are calm, dense and quiet; the 3D view is the product and the chrome stays out of its way.

## Colour tokens

| Token | Value | Use |
|---|---|---|
| `BG_VIEW` | `#171A1F` | 3D clear colour (`visuals.rs`: 0.09, 0.10, 0.12) |
| `BG_PANEL` | `#1D2026` | panels, the bar |
| `BG_RAISED` | `#262A31` | fields, buttons, cards, the chip |
| `BG_HOVER` | `#2E333B` | hovered control |
| `BG_PRESSED` | `#363C46` | pressed control, a toggle that is on |
| `LINE` | `#323843` | hairlines between sections, field borders |
| `TEXT` | `#E6E8EB` | values, names |
| `TEXT_SECONDARY` | `#A3AAB5` | labels, units, section headers |
| `TEXT_DISABLED` | `#626A76` | disabled controls (exempt from the contrast rule) |
| `ACCENT` | `#4C8DFF` | selection outline, focus ring, handles, snap guides, the current tab's underline; lines and fills, never text |
| `ACCENT_FILL` | `#2F6FE0` | primary button (Start, Continue), the G-code row of the running line; text on it is `TEXT_ON_ACCENT` `#FFFFFF` |
| `ACCENT_FILL_ACTIVE` | `#2A5FC4` | the primary button under the pointer or pressed; text on it is `TEXT_ON_ACCENT` |
| `ACTIVE` | `#FF8C1A` | the current tool, a running change, a mounted tool that differs from the program |
| `AXIS_X` / `AXIS_Y` / `AXIS_Z` | `#E5484D` / `#4CC38A` / `#4C8DFF` | the work-zero marker's axes (X red, Y green, Z blue, as the gizmo) |
| `CUT` | `#FFD166` | the 1-cell outline of a cut edge on the laser sheet (spec qrdr part C); never text |
| `TRAVEL` / `MARKED` | `#9BE564` / `#B88CFF` | beam-off travel (dashed line) with the travel box, and the box of the marked cells, in the 3D view (spec qrdr part D); never text |
| `BEAM` / `AIR` | `#FF3B30` / `#46C8E6` | the laser beam with its glow, and the air-assist ring around the nozzle in the 3D view (spec qrdr); never text |
| `OK` / `WARN` / `ERROR` | `#4CC38A` / `#E5B341` / `#F2666A` | status lines, probe triggered, field errors |

Contrast (WCAG 2.x relative luminance, computed by `theme::contrast`, checked by a test for every pair the app draws):

| Text | on `BG_PANEL` | on `BG_RAISED` | on `BG_HOVER` | on `BG_PRESSED` |
|---|---|---|---|---|
| `TEXT` | 13.3 | 11.7 | 10.3 | 9.0 |
| `TEXT_SECONDARY` | 7.0 | 6.2 | 5.4 | 4.7 |
| `ACTIVE` | 7.0 | 6.2 | 5.5 | 4.8 |
| `OK` | 7.4 | 6.5 | | |
| `WARN` | 8.4 | 7.4 | | |
| `ERROR` | 5.3 | 4.7 | | |
| `TEXT_ON_ACCENT` on `ACCENT_FILL` / `ACCENT_FILL_ACTIVE` | 4.7 / 5.9 | | | |
| `BG_VIEW` on `OK` / `ERROR` (the lit tag of a pressed switch) | 7.9 / 5.7 | | | |

Every text is at least 4.5 : 1 on the background it is drawn on. `TEXT_DISABLED` (3.0 : 1) is exempt, as WCAG allows for
disabled controls; a disabled control keeps its value visible and explains itself by its tooltip.

## Spacing

A 4-px scale: `SPACE_XS` 4 (inside a control), `SPACE_S` 8 (between items of a row, between rows is 4), `SPACE_M` 12
(panel padding), `SPACE_L` 16 (between sections), `SPACE_XL` 24 (between the groups of the bar). Form rows are 24 px
high (`ROW`), G-code rows 18 px, the bar 40 px, the tab strip 32 px. Every clickable control is at least 24 x 24 px
(icon buttons 28 x 28).

## Type

egui's default fonts. Section header 11 px, upper case, letter-spaced 0.5 px, `TEXT_SECONDARY`; body 13 px; numbers 13 px
monospace, right-aligned in their column; small (units, captions) 11 px. The chip that rides along a dragged edge is 12 px
(`font_chip`), the heading of a card (the Hold card's title) 15 px, not bold. No bold except the current entry of a list,
which is white on `ACCENT_FILL`.
There is no panel title: the tab is the title.

## Shape

Radius 4 px on fields, buttons, the chip and the cards, 0 on panels. No shadows, no animation. A hairline of `LINE` separates
the panels from the view and the sections from each other; sections are not boxed.

## Icons

Drawn as vector shapes with egui's painter (`ui/icons.rs`), 16 px in a 28 px button, 1.5 px strokes, monochrome in the text
colour: play, pause, replay, start, stop, restart, slower, faster, trail, stock, frame, isometric view, readout, new job,
chevrons. No icon font and no dependency. Tool silhouettes (flat, ball, V) are drawn from `ToolShape` at 12 x 16 px.
Every icon button has a tooltip with its name and key.

## States

One rule for every control, applied by the theme and the icon button:

| State | Look |
|---|---|
| rest | `BG_RAISED` (buttons, fields), no fill (icon buttons, tabs) |
| hover | `BG_HOVER` |
| active (pressed) | `BG_PRESSED` |
| on (a toggle that is switched on) | `BG_PRESSED` and `TEXT`; off is `TEXT_SECONDARY` on no fill; the word never changes |
| focus (keyboard) | 2 px `ACCENT` ring |
| disabled | `TEXT_DISABLED`, the value stays visible, the tooltip says why |
| error | 1.5 px `ERROR` border, the range in `ERROR` below the field |

## 3D view

The view is the product, the chrome stays out of its way. The clear colour is `BG_VIEW` (`visuals.rs` takes it from the theme).
The travel box is drawn at 35 percent opacity (`theme::BOX_ALPHA`), a guide and not the loudest thing on screen. The selection
outline, the handles and the snap guides are `ACCENT`; guides are dashed. A ghost (the block or a pad while it is dragged) is
`ACCENT` at 40 percent (`theme::GHOST_ALPHA`); the work-zero tripod and the pad markers are drawn at 60 percent
(`theme::MARKER_ALPHA`). A pad that was touched is `OK`. Text on the view, like the chip of a dragged value, sits on `BG_RAISED`. Tags on the
view (a switch's `X−`) stand at the end of a short leader and never cover one another, the tool or the travel label; a tag
whose state is on is lit: the plate in the state's colour, its text `BG_VIEW`.

## Layout

Window 1280 x 800 and up. The left column is 300 px (resizable, 260 to 480) with the tabs Job, Tools and G-code on
top; the readout is 220 px on the right; the bar is 40 px at the bottom; the chip sits top left of the 3D view. Nothing is
clipped at 1280 x 800: a test runs the panels in a headless egui context and fails when a text is elided or reaches past
the edge of the area it is drawn in.

## Keyboard

Keys are physical positions, so a shortcut is shown by the key's name on a German and on a US keyboard alike. The tooltips
name them: `Space`, `Home`, `Tab`, letters, digits, `,` and `.` for slower and faster (the bracket keys of earlier versions
sit under AltGr on a German keyboard and still work, but are not the shown ones).

| Key | Action |
|---|---|
| `Space` | play or pause; Start in a live Setup; Continue at a hold |
| `Home` | restart |
| `,` `.` | slower, faster |
| `T` `S` `F` `0` | trail, stock, frame all, isometric view |
| `1` `3` `7` | front, side, top view |
| `Tab` | readout |
| `P` `L` `G` | the Job, Tools and G-code tab (again: hide the column) |
| `C` | the tool in the spindle |
| `R` | reload the files |
| `Shift+L` | the Server log drawer (when the app started the server) |
| `Enter` | Start server or Restart server on the card that is shown |
| `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+Z`, `Ctrl+Shift+Z` | save, save as, undo, redo |
| `Ctrl+Alt+S` | save the setup of the run as a scenario file (spec 2vw2 part C) |
| `Up` `Down` | the Tools tab shown, no field focused: select the previous or next tool |
| `Insert`, `Ctrl+D`, `Delete` | the Tools tab shown, editable, no field focused: add, copy, remove the selected tool (spec a9j7) |
| `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+Z`, `Ctrl+Shift+Z` or `Ctrl+Y` | on the Tools tab they save, save as, undo and redo the tool library, on the Job tab the job (spec a9j7) |
| `Esc` | on the Tools tab: cancel Discard changes?, the Save as row, then clear the selection |

## Interaction conventions

No operating tips and no hint labels: consistency replaces explanation. A label names a control or a state; a tooltip names
the control and its key, or says why it is disabled. Keys act only while no text field has focus.
