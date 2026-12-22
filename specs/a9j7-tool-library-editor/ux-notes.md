# UX notes: edit the tool library and keep it for the machine

Spec: [specification.md](specification.md). Author: ux-engineer role (written by the product owner for the lead), 2026-12-22.
Only what this spec adds to the Tools tab of [hzak's ux-notes](../hzak-job-setup-in-the-app/ux-notes.md) and to the start screen of
[s9ke's](../s9ke-one-start-and-machine-picker/ux-notes.md). Tokens, spacing and type are those of
[docs/design-system.md](../../docs/design-system.md); nothing new in the token table. No operating tips and no hint labels
(customer rule, 2026-10-16): labels name controls and states, tooltips name the control and its key or say why it is disabled.
Everything here is a **(Proposal)**, vetoable at the demo. Reference points: Fusion 360's tool library (list left, form right),
Carbide Create's tool database (one list, one form), LightBurn's material library (rows, one Save); what we do differently: the
same Save, Replace and Discard rows the Job tab already has, and the cutter in the 3D view is the preview.

## Today and after

| Task | Today | After |
|---|---|---|
| Change T2 from 3 to 4 mm | open `hobby-tools.toml` in an editor, find the table, edit, save, `R` | click T2, type 4, Enter (3 actions) |
| See what a longer gauge length does | edit, `R`, look at the tip | type it; the tip moves while typing |
| Keep it | it is the file | Save (Ctrl+S) |
| Have the VF1 bring its tools | pass `--tools` or name them in a job | save once with "Use for this machine"; pick the machine |

## Tools tab (part A)

```text
| TOOLS                                             |
| Library [my-tools      v] •   [+] [Save] [Save as]|   header: choice, dot while unsaved, New, Save, Save as
|  Replace `my-tools`?  [Replace] [Cancel]          |   inline rows, only when asked
|  Discard changes?     [Discard] [Cancel]          |
| ------------------------------------------------- |
| TOOLS                                 [+] [c] [x] |   Add, Copy, Remove (icon buttons 28 px)
|  /|  T1  flat 6 mm      Flat end mill 6 mm        |
| >/|  T2  flat 4 mm      Flat end mill 3 mm        |   selected row: ACCENT outline; the current tool keeps its ACTIVE bar
|  )   T3  ball 3 mm      Ball end mill 3 mm        |
| ------------------------------------------------- |
| TOOL T2                                           |
|  Number        [2        ]                        |
|  Name          [Flat end mill 3 mm            ]   |
|  Kind          [flat] [ball] [V]                  |   segmented control with the silhouettes
|  Diameter      [4        ] mm                     |
|  Angle         [60       ] degrees                |   only for V
|  Flutes        [2        ]                        |   empty = not set
|  Flute length  [15       ] mm                     |
|  Gauge length  [32.5     ] mm                     |
| MACHINE                                           |   part B
|  Uncle Phil Volksfräse VF1: my-tools (remembered) |
|  [Use for this machine] [Forget]                  |
| MAGAZINE                                          |   part C, magazine machines only
|  Slot 1  [T1  flat 6 mm   v]  ...                 |
```

- **List**: today's rows (silhouette, number, size, name; hover card with gauge, flutes and length stays). Order by number. The
  selected row has the `ACCENT` outline; a click selects, Up/Down move the selection while no field has focus, Esc clears it.
  The empty state (no library) keeps "Any number: flat 6 mm" and offers [New library].
- **Form** (24 px rows, label 72 px `TEXT_SECONDARY`, value field, unit 11 px): Enter or leaving the field commits (one
  `SetTools`), Esc restores, as hzak's job fields. The form sits under the list, not beside it: the left column is narrow and the
  list is the thing the eye returns to. Labels: Number, Name, Kind, Diameter, Angle, Flutes, Flute length, Gauge length; units
  "mm" and "degrees". Gauge length is the customer's "total length": the label stays "Gauge length", the word of the spec n030
  and of every machinist's tool-length offset, not "Total length" (Frage svgd).
- **Errors**: an invalid field draws its border in `ERROR` and shows the limit text under it in `ERROR` 11 px ("Diameter: above
  0, at most 100 mm"); nothing is sent; the other fields stay editable. A server `Error tools` shows its text under the form
  until the next edit.
- **Kind** switches in one click; choosing V shows Angle with 60; leaving V hides it. The silhouettes are the 12 x 16 px ones of
  the list.
- **Add / Copy / Remove**: icon buttons in the list's header (tooltips with the keys: "Add tool (Insert)", "Copy tool (Ctrl+D)",
  "Remove tool (Delete)"). Remove has no confirmation: it is one undo step. Disabled states say why in their tooltip ("a library
  needs a tool", "all 99 numbers are used").
- **Header**: the library choice lists `available.tools`; the current one bold; a dot after the name while unsaved (as the job
  choice). New (`+`) starts a library of one tool. Save (Ctrl+S) is disabled while clean. Save as (Ctrl+Shift+S) opens the inline
  name field (hzak's), with "Use for this machine" as a check box under it in part B (checked, Frage 9mjm).
- **Replace?** is hzak's inline row "Replace `my-tools`?" [Replace] [Cancel]. When the file had comments the row's first line is
  "Comments in the file are not kept", `WARN`, and the button reads [Replace].
- **Discard changes?** inline, as hzak, before switching library, New, `R`, Open or another machine.
- **Read-only while a live run runs**: fields, Add, Copy, Remove and New are disabled with the tooltip "stop the run to change
  the tools"; the list can still be selected and Save as stays enabled. The refusal of Save job or Save setup shows the one line
  "The tool library has unsaved changes" in `WARN` with [Save library] next to the Save row it came from.
- **Chip**: "Recorded · pine-sign" gains nothing; the dot of an unsaved library sits in the Tools tab's header only, plus a dot on
  the tab's label "Tools •" so it is not forgotten when another tab is shown.

## Preview in the 3D view (part A)

- With the Tools tab shown, a row selected and the run not moving, the spindle tool in the view is the selected tool, drawn exactly
  as the run draws its tool (same surfaces, so what the customer sees is what the simulation uses), and a chip over it (12 px,
  `TEXT_SECONDARY` on `BG_RAISED`, anchored to the spindle, constant screen size): "Preview T2". No tint: `ACTIVE` means "the
  current tool of the run" and a preview is not that.
- The preview follows each keystroke of a valid value; an invalid value keeps the last valid drawing. Changing Gauge length moves
  the tip relative to the spindle gauge line, which is the point of the field: a longer tool reaches lower.
- Esc in the list, another tab, nothing selected, or a run that moves, and the preview goes; the readout's tool is never changed by
  it. Nothing about the preview is sent.
- A tool the run does not use is previewed at the spindle's current position; no warning is shown for a preview that would hit
  the table (the run's `tool_in_table` warning comes after a commit and a restart).

## Machine line and Use for this machine (part B)

- A section "MACHINE" under the form (hidden for a laser, which has no Tools tab): "<machine name>: `my-tools` (remembered)" or
  "<machine name>: not remembered". [Use for this machine] is a plain button, enabled when the library is saved, clean and not
  the remembered one (tooltip otherwise: "save the library first" or "already remembered"); [Forget] is plain, shown only when
  something is remembered. Neither asks; the line shows the effect at once.
- The check box "Use for this machine" in the Save as row is the same action in one click.

## Start screen (part B)

- The Tools drop-down follows the selected machine: it shows the machine's remembered library, with the tag `saved` in the
  details' new row "Tools  my-tools  saved" (11 px tag, as s9ke's provenance tags; the tag word `saved` means "the customer saved it
  for this machine"). A machine without a memory leaves the drop-down as it is and shows no Tools row. Picking another library
  is for this Open only; the drop-down returns to the machine's own when another machine is chosen.
- A catalog row, a placeholder or a laser shows no Tools row. A combination row shows its entry's library.
- No new column and no new button: the list stays as mr92's.

## Magazine (part C)

- The Magazine section of today's tab becomes one row per slot: "Slot 3" and a drop-down of the library's tools ("T5  flat 6 mm
  Flat end mill 6 mm", silhouette in front); the current one bold. A tool the library lacks shows "T9 not in library" in `WARN`
  (the drop-down still lists the library's tools). Choosing sends one `SetSlots`. The rack in the 3D view follows after the
  restart (ed3f criterion 25). A slot that differs from the machine file has a dot after "Slot 3" until it is remembered.
- No drag and drop between slots: a drop-down is keyboard-reachable and the slot list is short.

## Keyboard (additions; hzak's, ed3f's and 2vw2's keys keep their meaning)

| Key | Action | When |
|---|---|---|
| `Up` / `Down` | select the previous or next tool | Tools tab shown, no field focused; with no tab: seek as today |
| `Insert`, `Ctrl+D`, `Delete` | add, copy, remove the selected tool | Tools tab shown, editable, no field focused |
| `Ctrl+S`, `Ctrl+Shift+S` | save, save as the library | Tools tab shown (the Job tab: the job, as hzak) |
| `Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+Y` | undo, redo library and slot edits | Tools tab shown, editable, no field focused |
| `Tab`, `Shift+Tab` | next, previous field of the form | a field focused |
| `Enter`, `Esc` | commit, restore a field; in an inline row: confirm, cancel | as hzak |

`docs/design-system.md`'s keyboard table gets these rows when part A is built (the ux-engineer's change in the same PR). The
keys act only while no text field has focus, except `Tab`, `Enter` and `Esc` inside the form.

## States

| State | Shows |
|---|---|
| Empty (no library) | "Any number: flat 6 mm" and [New library] |
| Loading a library with an error | the one-line error of the file in `ERROR` under the header; the old library keeps working (ed3f criterion 24) |
| Saving | the Save row is disabled until `Library` or `Error save` arrives |
| `Error save` | its text under the Save row until the next save or edit |
| Disconnected | the tab keeps its last values, every control disabled, "Disconnected" as elsewhere |
| 99 tools | the list scrolls, Add and Copy are disabled with their tooltip |

## Checks for the review

- Every control reachable by Tab and the keys above, focus ring 2 px `ACCENT`, hit targets at least 24 x 24 px.
- Contrast of the new text pairs is computed from the tokens by the existing test (`ERROR`, `WARN`, `TEXT_SECONDARY` on
  `BG_PANEL` and `BG_RAISED`).
- The preview draws the same surfaces as the run (one function), checked in a headless test of `tool_shape`/`cutter`.
- Nothing clipped at 1280 x 800 with a 64-character tool name (the name field scrolls; the list row cuts the name with an
  ellipsis and shows it in the hover card).
- Nightly screenshots: the Tools tab with a selected row and the preview chip; the Replace? row; the start screen with the
  `saved` tag; the Magazine section; the tester views the PNGs against the sketch above.
