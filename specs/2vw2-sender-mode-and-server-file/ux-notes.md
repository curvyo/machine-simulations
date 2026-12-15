# UX notes: Sender mode

Spec: [specification.md](specification.md). Author: architect for the lead, 2026-12-15; the ux-engineer reviews them before
part A's app work starts. Only what the app adds: the start screen, its tokens and keys are those of
[s9ke's ux-notes](../s9ke-one-start-and-machine-picker/ux-notes.md) and [hzak's](../hzak-job-setup-in-the-app/ux-notes.md)
("Visual design direction"); nothing new in the token table. Everything here is a **(Proposal)**, vetoable at the demo.
Reference points: LightBurn's device list (the address of a network laser shown with its state), ioSender's and UGS's
connection bar (port, state, one button), VS Code's "Ports" view (address, Copy, who is connected).

## Connect strip (part A)

One line, 32 px, docked under the chip at the top of the view, full width of the view, `bg.raised`; shown whenever
`Hello.sender` is set. It names things only; it does not explain the protocol.

```text
+--------------------------------------------------------------------------------------------------------------+
| CONNECT YOUR SENDER TO  127.0.0.1:41234 [Copy]   or  /dev/pts/7 [Copy]               o Waiting for a sender |
+--------------------------------------------------------------------------------------------------------------+
| CONNECT YOUR SENDER TO  0.0.0.0:5000 [Copy]                                   * Connected · TCP 192.168.1.20  |
| ! The sender port 0.0.0.0:5000 is open to the network: anyone who can reach this computer can move the      |
|   simulated machine. GRBL's protocol has no password.                                                       |
+--------------------------------------------------------------------------------------------------------------+
```

- Caption "CONNECT YOUR SENDER TO" (11 px, upper case, `text.secondary`); the address and the pty path in monospace
  `text`, selectable; Copy is an icon button (copy icon, tooltip "Copy"), after a click its tooltip reads "Copied" for 2 s.
- Indicator right-aligned: a 8 px dot and the text. "Waiting for a sender" (dot outline, `text.secondary`); "Connected · TCP
  <peer>" or "Connected · serial device" (dot filled `accent`); "Controller off" in `ended` (dot outline, `text.disabled`).
  The address stays shown when off: the sender gets the "off" line there, and Start brings it back on the same address.
- Network warning: a second line in `warn` with the warning icon, only when `network` is true; never dismissible.
- Not shown for a program or a recording run; the chip still carries the state (below).

## Received panel (part A)

The G-code panel of 8s5x, titled "Received" when `Hello.sender` is set; same place, size, key and follow toggle.

```text
+-------------------------------------------- Received --+
|  41  G0 X10 Y10                                        |
|  42  T2 M6                                             |
|  43  ~ cycle start                                     |
|  44  G1 X5                                  error:22   |
|  45  ! feed hold                                       |
+--------------------------------------------------------+
```

- Rows 20 px, number right-aligned in `text.secondary`, text monospace; realtime entries in `text.secondary` with their name
  ("~ cycle start", "! feed hold", "0x18 reset", other bytes as "0x85"); a row with an answer other than `ok` has the error
  colour for its text and the answer right-aligned.
- The connection is told in the strip, not in the log (one place each). A power-on empties the list.
- No highlight of an executing line (spec Out); clicking a row does nothing.

## Hold card with the sender source (part A)

hzak's Hold card without its primary button:

```text
+------------------------------------------------+
| TOOL CHANGE                                    |
| Program asks for   [silhouette] T2  ball 3 mm  |
| Mounted tool       [ T2  ball 3 mm        v ]  |
| Continue with cycle start in your sender       |
+------------------------------------------------+
```

- Titles as hzak ("Tool change", "Program paused, line 43" with the `SenderLine` number, and new "Feed hold" for
  `feed_hold`, which has no tool rows).
- "Mounted tool" picker preset to `suggested`; picking a tool or Enter sends one `Mount`; the picker then shows the mounted
  tool. The last line in `text.secondary` replaces the Continue button; Space does nothing here.

## Chip, Start and Stop (part A)

- Chip: "Live · Waiting for a sender · <machine> · grblHAL · 127.0.0.1:41234", "Live · Sender connected · ...", "Live · Held
  · ...", "Live · Off · ..." (the address or "pty" in the place of the program's file name).
- The bar keeps hzak's Start and Stop. Stop is enabled in `setup`, `running`, `held`, tooltip "Turns the controller off; the
  sender is disconnected". Start is enabled only in `ended`, tooltip "Turns the controller on".

## Start screen additions (part B, inside s9ke part B)

s9ke's Program section becomes "PLAY" for a controller (for Recording it stays the list of recordings):

```text
| PLAY                                         |
|   > Nothing: a sender connects               |
|     grblhal-3axis.nc                         |
|     plate-at-job.nc                          |
|   Path [                                  ]  |
| SENDER PORT                                  |
|   TCP  [ 127.0.0.1:0                      ]  |
|   [x] Serial device (pty)                    |
|   [ ] Reachable from the network             |
```

- "Nothing: a sender connects" is the first row; for LinuxCNC and g2core it is disabled with the server's reason as
  tooltip. Choosing it shows SENDER PORT under the list; choosing a file hides it.
- TCP field: placeholder "127.0.0.1, free port" in `text.disabled`; empty means `127.0.0.1:0`. A non-loopback address with
  the checkbox off gets the error border and, under the field, "not a loopback address: tick Reachable from the network";
  ticking the checkbox shows the warning text of the strip under it in `warn`.
- Footer summary "<machine> · grblHAL · sender on 127.0.0.1" ("· pty" when ticked; "· network" when reachable).
- Recent column: "grblHAL · sender · 12-15 16:02".
- Tab order: Recent, Search, filters, machine list, Controller, Play list, TCP, Serial device, Reachable from the network,
  Open.

## Save setup as file (part C, Should)

A button "Save setup as file..." in the Job tab's Files section under the machine button (Ctrl+Alt+S; Ctrl+Shift+S stays hzak's
"save job as"), enabled while a run exists: an inline row under it with a name field (the job name rules of hzak), Save (Enter) and Esc. After `SetupSaved`, the row shows the path and the line
`machsim-server --scenario <path>`, each with Copy, until Esc or 10 s. An existing name first shows hzak's inline "Replace?"
row.

## Keys (additions; nothing changes meaning)

| Key | Action | When |
|---|---|---|
| Enter | send `Mount` with the picked tool | a Hold card with the sender source |
| Ctrl+Alt+S | Save setup as file | a run exists, no text field focused |

The key test of s9ke criterion 35 lists these too.
