# UX notes: table, travel label, variants and placeholders

Spec: [specification.md](specification.md). Author: architect for the lead, 2026-12-17; the ux-engineer reviews them before
part A's app work starts. Only what the app adds: the start screen, its tokens and its tags are those of
[s9ke's ux-notes](../s9ke-one-start-and-machine-picker/ux-notes.md); colours and alphas are tokens of
[docs/design-system.md](../../docs/design-system.md); nothing new in the token table. Everything here is a **(Proposal)**,
vetoable at the demo. Reference points: Fusion 360's machine library (one machine, options per component), LightBurn's
device list (one device per laser module), Carbide Create and Estlcam (the machine bed drawn under the work area).

## Start screen: variants (part A)

One row per database entry. A row of an entry with variants shows its default combination's values (Area of the default
module) and a small "6 × 2" caption after the name in `text.secondary` (the number of variants per axis), so it reads as a
machine with options, not one machine.

```text
| ORTUR · LASER · catalog             |      | ORTUR · LASER · catalog             |
| Ortur Laser Master 3                |      | Ortur Laser Master 3                |
| Module     [LU2-10A, 10 W       v]  |      | Module     [LU3-20A, 20 W       v]  |
| Extension  [no extension        v]  |      | Extension  [Y extension kit     v]  |
| Work area  400 x 400 mm   support   |      | Work area  -                        |
| Power      10 W           support   |      | Power      20 W           support   |
```

- The selectors sit in the Machine details, above the value rows, one per axis, labelled with the axis name with its first
  letter upper case ("Module", "Extension"), as form rows of 24 px; options are the variants' `name` in file order; the
  first is preselected when the row is chosen. Changing a selector updates the value rows and tags at once (from that
  combination's `Catalog` item) and the footer summary.
- A combination without a work area: Work area "-" in `text.disabled`, Open disabled, Open's tooltip the item's `why_not`.
  The row itself stays enabled (another module works).
- Search matches the entry's name, vendor and id and every variant name; a match on a variant does not change the
  selection.

## Start screen: placeholders (part A)

- A placeholder is a row in the usual order, every cell in `text.disabled`, not selectable, tooltip "Known, not yet
  described: <note>". Unknown cells show "-". No separate group: a maker searching "Shapeoko 5" should see that it is known
  and why it cannot be opened, right where it would be.
- The Kind filter counts placeholders; the header count counts rows, placeholders included.

## Facts: the table rows (part B)

Under Work area and Z travel, three rows with s9ke's tags: Table "800 × 1200 mm" (tag the source id, e.g. `own`, or
`assumed`), Table offset "120, 145 mm" (`assumed`), Table top "-145 mm" (`assumed`; mills only). A machine file shows
them with the tag `file`.

## 3D view: table, travel, label (part B)

- **Table**: the box of `Hello.machine.table`, same material and colour as today; the grid stays on the floor under it.
- **Travel box**: as today (wireframe, `theme::BOX_ALPHA`). The part below the table top keeps its edges but dashed (dash
  6 px, gap 4 px, same colour and alpha), and the four vertical edges change from solid to dashed at the table top. A
  wireframe that disappears into the table would read as a drawing error; dashed reads as "hidden behind the table".
- **Label**: "Travel 560 × 910 × 145 mm" (U+00D7, numbers with at most one decimal, trailing zeros dropped; a laser
  without Z: "Travel 400 × 400 mm"), and " · 80 below the table" appended when part of the box is below the table top.
  12 px (`font_chip`), `TEXT_SECONDARY` on a `BG_RAISED` plate (design system: text on the view sits on `BG_RAISED`),
  anchored at the travel box's top back-left corner, offset 8 px up on screen, constant screen size, never clipped by the
  view edge (it slides inside). Hidden whenever the travel box is hidden. It names the box; it does not explain it.
- **Risers**: under a stock that stands above the table, two blocks in the table's colour, 20 mm wide along X, under its
  left and right ends, the stock's full depth along Y, from the table top to the stock's bottom.
- **Warnings**: `tool_in_table` in the existing list: "Tool in the table at X 100 Y 100: tip 10.0 mm below the table top".
  `stock_in_table`: "The stock's bottom Z -150 is 5 mm below the table top -145".

## Screenshot check

At 1280 x 800, default camera: VF1 with the default stock (table, travel on it, label legible, stock on the table); the
built-in machine (dashed part below the table, label with "80 below the table"). The tester views both (criterion 27).
