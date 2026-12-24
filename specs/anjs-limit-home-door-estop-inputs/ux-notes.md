# UX notes: switches, homing, alarms

Spec: [specification.md](specification.md) ("Amendment 2026-12-21"). Author: architect for the lead, 2026-12-21; the
ux-engineer reviews them before part A1's app work starts. Only what the app adds: colours, alphas, sizes and type are
tokens of [docs/design-system.md](../../docs/design-system.md); the chip, the readout and the line under the chip are those
of [hzak's](../hzak-job-setup-in-the-app/ux-notes.md) and [2vw2's](../2vw2-sender-mode-and-server-file/ux-notes.md) notes;
the travel box and its label are [mr92's](../mr92-table-travel-and-database-update/ux-notes.md). Nothing new in the token
table. Everything here is a **(Proposal)**, vetoable at the demo. Reference points: ioSender's and UGS's state field and
`Pn:` lamps, Carbide Motion's "Initialize machine" (homing shown as the machine moving, not as a dialog), LinuxCNC's Axis
GUI (homed axes marked in the position display).

## 3D view: switch markers (part A1)

- One marker per switch of `MachineInfo.switches`, on an edge of the travel box so it reads as "the end of this axis":
  X switches on the box's front top edge (Y `travel_min`, Z `travel_max`), Y switches on its left top edge (X `travel_min`,
  Z `travel_max`), Z switches on its front left vertical edge (X `travel_min`, Y `travel_min`), each at the switch's own
  coordinate. A switch in the switch zone thus sits just outside the box's face, where the real one is.
- Shape: a filled square, 8 x 8 px at constant screen size, facing the camera, joined to the box edge by a 1.5 px tick
  across the edge. Released: `TEXT_SECONDARY` at `theme::MARKER_ALPHA`. Pressed: `OK`, full opacity (the probe's
  "triggered" colour: a switch doing its job). Part A2: a shut-off switch is a square outlined 1.5 px instead of filled,
  released `TEXT_SECONDARY` at `MARKER_ALPHA`, pressed `ERROR` filled.
- Hover tooltip (12 px chip style): "Home switch X− at X −1 mm (assumed)", "Shut-off switch Y+ at Y 911 mm" (part A2);
  "(assumed)" only for a catalog machine's mapped switches. No label on the view: the box label of mr92 stays the only text.
- Hidden whenever the travel box is hidden (the frame toggle), like the box label.

## Chip: state and homing phase (part A1)

The chip's state word comes from `Firmware` when the firmware is not idle, after the source part of today's chip:

```text
Live · Sender connected · Homing Z · seek · Volksfräse VF1 · grblHAL · 127.0.0.1:5000
Live · Sender connected · Alarm 1 · Volksfräse VF1 · grblHAL · 127.0.0.1:5000
```

- `home`: "Homing <axes of the latest `Homing` messages> · <phase>" with the phase as "seek", "pull-off", "locate"; two
  axes in the same phase read "Homing X Y · seek".
- `alarm`: "Alarm <code>"; `door`, `hold`, `jog`, `check`, `sleep`, `tool`: the word with its first letter upper case.
  `idle` and `run`: nothing added (the chip stays as today).

## Lines under the chip (part A1, part A2)

The 32 px line of 2vw2's connect strip, docked under the chip (below the strip when both show), one at a time, newest wins:

```text
+------------------------------------------------------------------------------------------------------+
| ! No switch on Z in this machine's model: homing cannot find one; the firmware drives Z on until    |
|   it stops with its own alarm.                                                                       |
+------------------------------------------------------------------------------------------------------+
| x ALARM 9 · Homing failed: the switch was not found within the search distance.                     |
+------------------------------------------------------------------------------------------------------+
| x Power cut: the shut-off switch Y max at Y 911.000. Start switches the controller on again.         |
+------------------------------------------------------------------------------------------------------+
```

- **No switch** (`homing_without_switch`): `WARN` text with the warning icon on `BG_RAISED`; shown from the warning until
  the cycle ends (`Homed` or `Alarm`), then replaced by the alarm line. Names every axis it was raised for ("on Z and X").
  The same text goes to the Warnings list, as every warning does.
- **Alarm** (`Alarm`): `ERROR` text with the error icon: "ALARM <code> · <text>"; shown while `Firmware` is `alarm`,
  removed when the state leaves it (`$X`, reset, a successful `$H`).
- **Power cut** (`PowerCut`, part A2): `ERROR` text with the error icon; shown while `LiveState` is `ended` after it.
- No close button: each line goes away with the state it names (design system: a label names a state).

## Readout (part A1)

Three rows below Probe, same column, labels `TEXT_SECONDARY`, values `TEXT` monospace right-aligned:

```text
| Probe      open     |
| Firmware   Home     |   Idle, Run, Home, Alarm 9, ... (from Firmware)
| Homed      X Y Z    |   "no" in TEXT_SECONDARY until a Homed ok; an axis homed in the last cycle in OK
| Switches   Z+       |   the pressed switches (X−, X+, Y−, ... in axis order), "none" in TEXT_SECONDARY
```

- X, Y, Z keep showing the machine's position (machine coordinates from the steps), so after a matching homing they read
  0.000 while the sender shows `MPos:0.000,...`.
- Rows Homed and Switches only when the machine has switches; Firmware only in a live run (a recording shows it too when
  its event file has state events).

## Facts on the start screen (part A1)

The catalog's facts gain the row "Switch positions" with "X −1, Y −1, Z +1 mm (home)" and the s9ke tag `assumed`; a machine
file shows its switches with the tag `file` ("X −1 home, Y 911 shut-off, ..." in part A2).

## Screenshot check

At 1280 x 800, default camera, the tester views (criteria 34 and 41):

1. VF1 in the sender source at rest: three released markers at the front left corner of the travel box, label legible.
2. VF1 during the Z seek: chip "Homing Z · seek", Z marker released, then lit at the press.
3. VF1 after `$H`: readout Homed "X Y Z" in `OK`, Switches "none", X Y Z 0.000.
4. `limits-router` after `G0 X-5` with hard limits: alarm line, chip "Alarm 1", X− marker lit.
5. The built-in machine during `$H`: the no-switch line, chip "Homing Z · seek", Z moving above the box.
   *(2026-12-21, lead, the customer's answer to Frage 8jfp: a machine without home switches has `$22=0`; the view is now
   `$H` refused there: Received shows `$H` with `error:5`, the line under the strip says "The firmware refused $H
   (error:5): this machine has no home switches, so homing is off ($22=0)." in `WARN` with the warning icon until the
   sender's next line, and the readout has the row Homing "no home switches" in `TEXT_SECONDARY`. The no-switch line
   remains for a scenario that sets `$22=9` on such a machine.)*
6. Part A2: `volksfraese-vf1` with its shut-off markers; after the power cut, the power-cut line and chip "Live · Off".

*(2026-12-21, lead-proposal, review round of part A1, Proposal)* Markers of one corner: the three home switches of a catalog
machine lie within a millimetre of the front left top corner, so the ticks point three ways: X out of the front face, Y out
of the left face, Z upward, 11 px long. Released markers are painted first, a pressed one is never covered, and the hover
takes the square nearest the pointer. The tooltip flips above the square when there is no room below and stays inside the
view on both sides. The chip names only the axes of the latest phase (an axis that finished in an earlier phase drops out),
and the line under the chip names two or three axes as "Z, X and Y ... drives them on until each stops with its own alarm".
The Firmware and Homing rows are shown for grblHAL only (the other controllers write no state events).

*(2026-12-21, lead-proposal, third review round of part A1, Proposal; for the ux-engineer)* `homing-vf1-rest.png` at the screenshot
camera: the three ticks of the corner are drawn, 11 px each in their projected directions, but at this camera the projected X
and Y directions lie within about 30 degrees of each other and the 8 px squares overlap, so the corner reads as one small
grey rectangle over the tool tip. The code follows this file as written; whether the released markers need a minimum angle
between neighbouring ticks (spread the three directions on screen) is a design call, not a defect of the build.

*(2026-12-22, implementer, part A2, after the customer's answer to Frage 7d31 (B with a limit alarm); Proposal, vetoable at the demo)*
Shut-off markers are outlined squares, 8 x 8 px with a 1.5 px stroke, released `TEXT_SECONDARY` at `MARKER_ALPHA`, pressed `ERROR`
and filled; the tooltip says "Shut-off switch Y+ at Y 911 mm" ("..., normally closed" for an `nc` axis). The motors stay off
until the run is stopped and started again, so the power-cut line replaces "x Power cut: ... Start switches the controller on
again" (view 6) with: `x Motor power cut: the shut-off switch Y max at Y 911.000. The controller is still on and believes the
machine moved on. Stop, then Start switches the machine on again.` and, when the firmware alarmed (`$21=1`), `x ALARM 1 · Hard
limit: a limit switch was hit during a move. Motor power cut: the shut-off switch Y max at Y 911.000. Stop, then Start
switches the machine on again.` (`ERROR` text, error icon, wrapping to two lines at 1280 px; the "Stop, then Start" sentence
is left out of a recording's line). It goes with the run (a new `Hello`), not with a firmware state. The chip adds `Motors off`
after the state's word (`Live · Sender connected · Alarm 1 · Motors off · <machine> · ...`), the readout has the row `Motors`
`off` in `ERROR` below Switches, and a machine file's facts have the rows `Home switches` and `Shut-off switches` (tag `file`).
The travel note of the readout ("Y 911.000 mm is 1.000 mm above its travel") no longer shows up to a switch beyond the
travel's end (the switch zone).

*(2026-12-24, ux-engineer, issue 90; replaces the squares-with-ticks of "3D view: switch markers" and of the 2026-12-21
review rounds, Proposal, vetoable at the demo)* At the default camera the three squares of a corner overlapped into one grey
rectangle over the tool tip, and a square alone does not say which switch it is. Each switch is now a **tag**: a plate 16 px
high (`BG_RAISED`, `RADIUS`) with the 8 x 8 px square (filled: home, outlined 1.5 px: shut-off; `TEXT_SECONDARY` at
`MARKER_ALPHA`) and the axis end in 11 px type (`X−`, `Y+`, `Z−`: the names of the readout's Switches row) in
`TEXT_SECONDARY`, joined to its anchor on the box edge by a 1.5 px leader that starts 4 px off the anchor, so the corner and a
tool tip standing on it stay visible. The anchors are those of the first bullet. Placement (`ui/switch_layout.rs`): each tag
takes the direction nearest the one it wants (X out of the front face, Y out of the left face, Z beyond its end: up for the
top switch, down for the bottom one) in 15 degree steps, and the shortest leader (12 to 64 px) at which it keeps 4 px from
every other tag, crosses no leader, covers no anchor, the travel label or the chip, stays inside the view and stays off the
tool where it can stand on the anchor (from the anchor up, a shank's width). The tags are placed in the order of the switch
list, so the layout depends on the camera alone and a tag does not jump when its switch closes. **Pressed:** the plate lit
in `OK` (home) or `ERROR` (shut-off) with the square and the text in `BG_VIEW` (7.9 and 5.7 : 1), the leader in the same
colour, painted after the released tags. The hover takes the tag nearest the pointer (2 px slop), the tooltip text is
unchanged. The tag's text is a name, not a hint: "No label on the view" above meant no explanatory text, and the box label
stays the only sentence. The screenshot check of views 1, 4 and 6 now reads the tags the app drew (`out.markers.txt` beside
the picture) and their pixels: the expected names, none overlapping, none on the tool tip, the pressed one lit.

