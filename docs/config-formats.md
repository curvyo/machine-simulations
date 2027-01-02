# Configuration file formats

The machine, its tools, the material and the job are TOML files (spec
[ed3f](../specs/ed3f-configuration-files-and-tool-changer/specification.md), ADR
[whf1](adr/whf1-machine-config-and-stock-model.md), job: spec
[hzak](../specs/hzak-job-setup-in-the-app/specification.md)). `machsim-server` reads them from a configuration folder
(`--config <dir>`, default `config/` in the working directory) with these subfolders:

```text
config/
  machines/<name>.toml     --machine <name>
  tools/<name>.toml        --tools <name>
  materials/<name>.toml    --material <name>
  jobs/<name>.toml         --job <name>
  scenarios/<name>.toml    --scenario <path>   (setups saved from the app, examples)
  machine-tools/<key>.toml                     (what a machine remembers: its library and slots, written by the app's server)
```

A name is the file stem. Without a flag the built-in value applies: the machine `generic-3axis` (X 0..300, Y 0..200,
Z -100..0 mm, 250 steps/mm, manual changer without a wait), no tool library (every tool number is a flat 6 mm end
mill) and the default stock (X 0..100, Y 0..60, 20 mm thick, cells of 0.15 mm, issue 33). The flags `--stock`, `--cell`,
`--tool` and `--no-stock` still work and win over the files: flags, then the job, then the files, then built-ins.

## Common rules

- UTF-8, TOML 1.1. Every file starts with `format_version = 1`; another version is an error.
- Unknown keys, a wrong type, a missing key and a value outside its range are errors. The first error stops loading
  the file and nothing of it is used. An error is one line: `<file>:<line>:<column>: <what is wrong>`, the line of the
  offending key (of the second occurrence for a duplicate, of the table header for a missing key).
- Lengths are millimetres, times seconds, angles degrees. Integers may be written for any number (`diameter = 6`).
- The app's Setup panel (key `P`) picks other files and reloads them ("Reload", key `R`). Nothing is watched: a
  changed file takes effect only on Reload. A live run keeps the files it started with.

## Machine (`machines/<name>.toml`)

| Key | Type | Range | Meaning |
|---|---|---|---|
| `format_version` | integer | 1 | File format. |
| `name` | string | | Shown in the app's status. |
| `axis.x` | table | required | The X axis (`[axis.x]`); `axis.y` and `axis.z` alike. |
| `axis.y` | table | required | The Y axis. |
| `axis.z` | table | required for a mill; a laser may leave it out | The Z axis. |
| `kind` | string | `"mill"` (default), `"laser"` | What the machine is (spec qrdr). A laser has `[laser]` and no `[changer]`, `[tool_setter]` or `[touch_plate]`; a mill has no `[laser]`. |
| `laser` | table | required for `kind = "laser"` | The laser head (`[laser]`), see below. |
| `steps_per_mm` | number | above 0, at most 100 000 | Motor steps per mm. Must match the firmware's `$100..$102`; a mismatch is not detected. |
| `travel_min` | number | -100 000 to 100 000 mm | Lowest position of the axis. |
| `travel_max` | number | -100 000 to 100 000 mm, above `travel_min` | Highest position of the axis. |
| `start` | number | `travel_min` to `travel_max`; default 0 | Where the axis stands at power-on (machine mm), spec anjs part A1. The core's position is `start` plus the tapped steps; the firmware's `MPos` starts at 0 whatever `start` is. |
| `limit_min` | number | 10 mm below `travel_min` to 10 mm above `travel_max` | The switch at the low end is pressed at this position and below (spec anjs part A1). |
| `limit_max` | number | as `limit_min`, above `limit_min` | The switch at the high end is pressed at this position and above. |
| `limit_contact` | string | `"no"` (default), `"nc"` | Normally open: the input of the axis is active while a switch is pressed. Normally closed: while none is. `"nc"` needs `limit_min` or `limit_max` on the axis (part A2). |
| `stop_min` | number | as `limit_min` | A shut-off switch at the low end: wired to the axis's limit input and into the machine's power. At its position and below the motors lose their power (spec anjs part A2). Not at the end of a `limit_min`. |
| `stop_max` | number | as `limit_min`, above `stop_min` | The shut-off switch at the high end. Not at the end of a `limit_max`. |
| `changer` | table | optional (mills) | The tool changer (`[changer]`); without it: manual, no wait. |
| `kind` (in `[changer]`) | string | `"manual"` (default), `"magazine"` | How tools are changed. |
| `change_time_s` | number | 0 to 600 s; default 0 for manual, required for magazine | How long the machine stands still per tool change (simulated time). |
| `macro` | string | the name of a folder under `macros/` (letters, digits, `-`, `_`, `.`), magazine only, optional | The macro changer (spec zr2q part B): `<config>/macros/<name>/tc.macro` is what grblHAL runs for an `M6`. Loading fails with file, line and column of the name when the folder or its `tc.macro` is missing, and on a manual changer. See "A macro changer" below. |
| `rack_x` | number | -100 000 to 100 000 mm; magazine only, required | X of slot 1 in the view. |
| `rack_y` | number | -100 000 to 100 000 mm; magazine only, required | Y of every slot. |
| `rack_z` | number | -100 000 to 100 000 mm; magazine only, required | Z of every slot. |
| `pitch` | number | above 0, at most 10 000 mm; magazine only, required | Distance between two slots: slot n is drawn at `rack_x + (n - 1) * pitch`. |
| `tool_setter` | table | optional | A fixed tool setter (`[tool_setter]`): a round pad on the table (spec n030). |
| `touch_plate` | table | optional | A touch plate lying on the stock (`[touch_plate]`). |
| `table` | table | optional | The table under the travel (`[table]`, spec mr92 part B), see "Table" below. |
| `changer.slot` | array of tables | at least one for a magazine | One `[[changer.slot]]` per slot. |
| `slot` | integer | 1 to 99, each once | Slot number. |
| `tool` | integer | 1 to 99 | Tool in the slot. A tool the loaded library lacks is a warning (`unknown_slot_tool`), not an error. |
| `x`, `y` | number | -100 000 to 100 000 mm | Centre of the setter's pad or of the plate (machine coordinates), in `[tool_setter]` and `[touch_plate]`. |
| `diameter` | number | above 0, at most 100 mm | Diameter of the setter's pad (`[tool_setter]`, required). |
| `top_z` | number | -100 000 to 100 000 mm | Machine Z of the setter pad's top (`[tool_setter]`, required). In `[table]` it is the table top, see "Table". |
| `touch_off_z` | number | above `top_z`, at most the Z axis's `travel_max`; `[tool_setter]`, optional | Machine Z of the spindle's gauge line where grblHAL's own tool change (`$341` 2 and 3, spec zr2q) stands over the setter before it probes. **Required when the setup's `$341` is 2 or 3**: loading fails naming the `$341` setting's file, line and column. The harness sends `G10 L2 P9 X<x> Y<y> Z<touch_off_z>` (G59.3, machine coordinates, three decimals) after the settings; these are the firmware's `MPos` when its homing settings match the file. It must be above the setter's top by more than the longest tool's `gauge_length`, or the probe is closed at the start (`ALARM:4`). |
| `width`, `depth` | number | above 0, at most 500 mm | Size of the plate along X and Y (`[touch_plate]`, required). |
| `thickness` | number | above 0, at most 100 mm | Thickness of the plate (`[touch_plate]`, required); its top is the stock's top plus this. |

```toml
format_version = 1
name = "ATC router"

[axis.x]
steps_per_mm = 250
travel_min = 0
travel_max = 600

[axis.y]
steps_per_mm = 250
travel_min = 0
travel_max = 400

[axis.z]
steps_per_mm = 250
travel_min = -120
travel_max = 0

[changer]
kind = "magazine"
change_time_s = 8
rack_x = 150
rack_y = 380
rack_z = 0
pitch = 50

[[changer.slot]]
slot = 1
tool = 1
```

### A macro changer (spec zr2q part B)

`[changer] macro = "<name>"` makes the magazine real: the harness copies the files of `<config>/macros/<name>/` into the run's fresh
directory and starts grblHAL with `-d` on that copy, so the firmware's macro plugin runs `tc.macro` for every `M6` that names another
tool than the current one (the run never changes the config's files). The sequence is the macro's, hand-written per machine
(`config/macros/atc-router/tc.macro`); the harness only hands it numbers. After the scenario's settings, in this order, each answered
`ok`, it sends

```text
#<_tc_rack_x>=150    (rack_x, rack_y, rack_z and pitch of [changer], as plain numbers)
#<_tc_rack_y>=380
#<_tc_rack_z>=0
#<_tc_pitch>=50
#1001=1              (#<1000 + tool>=slot, one line per tool, in slot order; a tool in two slots is sent once, with its first slot)
```

The macro reads them: slot n is at `_tc_rack_x + (n - 1) * _tc_pitch`, and `#[1000 + tool]` is the slot of a tool. A tool with no
such line is slot 0 (a numbered parameter never set reads 0): the shipped macro refuses that change before it moves, with the
firmware's `error:2` for the `M6` line (it reads a parameter that is never set), and the machine keeps the tool it had; a `#<_tc_...>`
never set is the firmware's `error:2` too. The live server sends the magazine in force (the remembered slots and the customer's edits over the
file's slots, spec a9j7 part C), so the firmware goes where the scene and the stream say a tool is. With a macro the
harness sends **no `$341` line** (the firmware answers it `error:53`, and the server's and the job's `$341=0` are left out), and a
scenario or `--setup` that sets `$341` fails at load naming its file, line and column. `change_time_s` keeps its meaning (a stand-still
after the `T` event); a macro machine sets it to 0. The setter the macro measures on is in the macro too (X, Y); keep it equal to
`[tool_setter]`. A macro machine needs grblHAL (another controller refuses it at load, in `machsim-ctl` and in the server).

The firmware runs a macro in the modal state of the calling program and saves none of it, so the shipped macro does: it notes
distance mode, units, feed and motion mode, stops spindle and coolant (`M5 M9`, as the core's own tool change does), works in
`G21 G90` and puts back `G20`, `G91`, the feed (also an undefined one) and `G1` (`G2` and `G3` come back as `G0`: an arc needs its centre).
A macro that stops in an alarm (the setter's pin) is aborted where it stands: the parser stays in `G21 G90` (the probe is
an absolute move, so `$X` never leaves `G91` behind), which a sender sets again after `$X`.

### Switches and homing (spec anjs part A1)

`limit_min` and `limit_max` put a limit or home switch at an end of an axis: the machine presses it when its position is at
or beyond the value. A switch may lie up to 10 mm beyond the travel (the switch zone): grblHAL with `$22` bit 3
(`force_set_origin`) works in the travel after `$H` and its switch closes the pull-off (`$27`) beyond it, so the switches of a
catalog machine sit at X -1, Y -1 and Z +1 mm. Both ends of an axis drive the axis's one limit input (grblHAL's `Pn:X`), as on
most GRBL boards. The tapped firmware compares whole steps counted from the power-on position, so the file the core hands it
(`machsim-inputs 1`) holds `limit <axis> <min|max> <steps> no` lines: `floor((limit_min - start) * steps_per_mm)` for `min`,
`ceil((limit_max - start) * steps_per_mm)` for `max`. The core derives the switch states and the homing phases from the same
numbers and shows them in the app (a square beside the travel box that lights while the switch is pressed).

Nothing else is simulated: homing is grblHAL's own cycle. The settings that make the firmware agree with the file are the
scenario's `settings` (they follow the machine's lines and win): `$22=9` (homing on, origin at the pulled-off position), `$23`
(the axes that home toward their low end: `3` for X and Y), `$27` (the pull-off, mm), `$130..$132` (the travel the firmware
works in). `$21=1` turns the hard limits on: a move into a switch is the firmware's `ALARM:1`. A catalog mill with
`homing = true` gets `$22=9`, `$23=3`, `$27=1.000` after its derived lines; `tests/fixtures/scenarios/limits-home.toml` and
`limits-hard.toml` show the same for `config/machines/limits-router.toml`, whose machine powers on in the middle of its
travel (`start`). A machine without switches gets `$22=0` among its setup lines (first for a machine file or the built-in machine,
after the entry's own `[settings]` for a catalog machine), so the firmware refuses `$H` itself with `error:5` and the app says
that the machine has no home switches (2026-12-21, the customer's answer to Frage 8jfp). Only a scenario whose `settings` turn
homing on again (`$22=9`) gets the warning `homing_without_switch` and the firmware's drive to its own `ALARM:9`. Switches are simulated with grblHAL only: a machine file with these keys under another controller is
refused, a catalog machine runs without them there (the `Hello` warning `switches_not_simulated`).

### Shut-off switches, normally closed contacts and lasers (spec anjs part A2)

`stop_min` and `stop_max` are switches that take the power from the motors. They stand on the same limit input as the limit
switches of their axis (so `?` shows `Pn:Y` while one is pressed and, with `$21=1`, the firmware raises its own `ALARM:1`),
and the step that presses one is the machine's last: the tapped firmware writes `<tick> O <axis> <min|max>` and no further
step pulse moves the machine or is written. The controller stays on and connected and goes on believing it moves (its `MPos`
runs on, the machine's `position` stays); the motors stay off until the run is stopped and started again (the customer's
answer to Frage 7d31, 2026-12-21: only the motors lose power, the controller does not). The inputs file is then
`machsim-inputs 2` and holds `stop <axis> <min|max> <steps>` lines beside the `limit` lines; without a shut-off switch it is
`machsim-inputs 1` as before. A shut-off switch and a limit switch need different ends of an axis.
A machine that powers on on a shut-off switch (`start` at or beyond it) has no motor power from the start: the tap writes the `O` line at time 0, before any step, and no step moves the machine.

`limit_contact = "nc"` writes `nc` in the `limit` lines of the axis: the tap holds the axis's input active while no switch of
that axis is pressed, and the firmware's `$5` (limit pins invert mask) says how it reads the pin: with `$5=0` a released
normally closed switch shows `Pn:X`, with the axis's bit set it does not and a pressed one does, as on a real machine.
`tests/fixtures/nc-config/machines/limits-router-nc.toml` and `tests/fixtures/scenarios/limits-nc.toml` show it.

`config/machines/volksfraese-vf1.toml` is the customer's machine as a file (home switches X -1, Y -1, Z +1; shut-off switches
X 561, Y 911, Z -146, all assumed until measured; start X 280, Y 455, Z 0) and `config/scenarios/vf1-file-sender.toml` the
firmware's settings for it (the rates and travel of the database entry, `$22=9`, `$23=3`, `$27=1`, `$21=1`).

A catalog laser with `homing = true` has home switches at X -1 and Y -1 only and the setup lines `$22=9`, `$23=3`,
`$27=1.000` and `$44=3`, `$45=0`, `$46=0` (one cycle with X and Y; `$44` is the axis mask of the first cycle): `$H` homes X and
Y and never moves Z. A laser with `homing = false` has no switch and `$22=0`.

### Table (spec mr92 part B)

Every machine has a table: the clamping surface under the travel, drawn grey in the view, on which the stock lies. The optional
`[table]` of a machine file states it; every key is optional and a file without `[table]` loads as before (`format_version`
stays 1).

| Key | Type | Range | Meaning |
|---|---|---|---|
| `top_z` | number | -100 000 to 100 000 mm, at most the Z `travel_max` | Machine Z of the table top. Default: the Z `travel_min`, the lowest position of the gauge line. A tool of gauge length 0 reaches exactly the table top there; a real tool, whose tip is its gauge length lower, reaches below it. Not allowed on a laser (its bed stays under the sheet). |
| `size` | `[X, Y]` | each above 0, at most 100 000 mm | The clamping surface. Default: the X and Y travel plus 20 mm on every side (`TABLE_MARGIN`). |
| `offset` | `[X, Y]` | each -100 000 to 100 000 mm; only with `size` | How far the travel's front-left corner (X and Y `travel_min`) lies from the table's front-left corner: the table spans `travel_min - offset` to that plus `size`. Default: centred, `(size - travel) / 2` on each axis. |

```toml
# A 680 x 520 mm table with the travel centred on it: X -40..640, Y -60..460, top at the lowest Z.
[table]
top_z = -120
size = [680, 520]
```

The table is a machine property only: it does not grow around the stock, the rack or the frame (the bridge, drawn on request,
stands where it stands). A stock off the table keeps the `stock_outside_travel` warning.

- **The built-in machine** (`generic-3axis`, X 0..300, Y 0..200, Z -100..0) has its table top at Z -20 and the 20 mm margin: X
  -20..320, Y -20..220. Its default stock (100 x 60 x 20 mm) lies on it at Z -20..0, where it always lay; its Z travel
  reaches 80 mm below the table, which the view draws dashed.
- **The stock lies on the table.** A stock whose `top_z` is given by neither the job, nor the material, nor a flag has its
  bottom on the table top (`top_z` = table top + thickness). A job's `thickness` without `top_z` still moves only the top.
  `--stock x0,y0,x1,y1,thickness` gives no Z: the box lies on the table. A stock with an explicit `top_z` stays where it says:
  above the table it stands on two risers (20 mm wide along X under its ends, drawn in the table's colour); with its bottom
  more than 0.001 mm below the table top it gets the `Hello` warning `stock_in_table` ("The stock's bottom Z <b> is <d> mm
  below the table top <t>") and is drawn as it is. A laser's sheet is unchanged: its material's `top_z` (default 0) stays.
- **`tool_in_table`** (mills only): the tool tip (machine Z minus the current tool's gauge length) more than 0.001 mm below the
  table top while X and Y are over the table gives one warning per episode (stream `Warning`, the app's warning list and the
  dump's `warnings` with `position`): the first step that goes below starts one (its time, X, Y, the tip's Z and the depth in
  the text), a step back at or above the top, or off the table, ends it. The run goes on and the stock is cut as before.
- **The view** draws the table exactly as the stream's `MachineInfo.table` (`x0`, `y0`, `x1`, `y1`, `top_z`, null for a
  laser), the travel box above it with the part below the table top dashed, and the label "Travel <X> × <Y> × <Z> mm" (with
  " · <d> below the table" when part of the box is below the table top; a laser without Z: "Travel <X> × <Y> mm").

The shipped files: `hobby-router` `top_z = -60`, `probe-router` `top_z = -100` (its `pine-probe` blank, `top_z = -60`, stands on
risers), `atc-router` `top_z = -120` and `size = [680, 520]`. The lasers' files have no `[table]`: their table is the bed, X
-20..420, Y -20..420, with no top.

### Laser (spec qrdr, parts A and B)

A laser machine is the same gantry with a laser head instead of the cutter: `kind = "laser"` and a `[laser]` table.

| Key (`[laser]`) | Type | Range | Meaning |
|---|---|---|---|
| `power_w` | number | above 0, at most 500 W; required | Optical watts at `s_max`. |
| `s_max` | number | 1 to 100 000; default 1000 | The S that means full power (`$30`). |
| `curve` | array of `[S, W]` | 2 to 64 pairs; S strictly ascending from 0 to `s_max`, W from 0 to `power_w` and not decreasing | The watts of S between the points (piecewise linear); without it W = `power_w` x S / `s_max`. |
| `air_assist` | boolean | default `false` | M8 (flood) is air assist; the view draws a ring and the readout says "Air assist on". |

A laser may leave out `[axis.z]`: the head hovers 5 mm over the sheet, the firmware's Z steps are not drawn and the run
gives one `z_without_axis` warning. A laser with `[axis.z]` is a focus axis: the head moves with it. A laser with
`[changer]`, `[tool_setter]` or `[touch_plate]`, and a mill with `[laser]`, is an error naming the key. A `T` event on a
laser (a program with `T2 M6`) gives one `tool_change_on_laser` warning; no tool is drawn.

**Setup lines.** On grblHAL a laser run sends `$32=1`, `$30=<s_max>`, `$31=0` first: after the lines of a database entry (if
any) and before the scenario's settings, the job's lines and `--setup`, so those can override them (`machsim-ctl run` and
every live Start of `machsim-server`). Other controllers get no `$` lines. A database entry of kind `laser` is a laser: its
`optical_power_w`, `s_max` and `air_assist` come from the entry, else from the assumed constants `LASER_POWER_W` 10,
`LASER_S_MAX` 1000, `LASER_AIR_ASSIST` false.

**Power in the event file.** The patched grblHAL writes the power it applies: `<tick> Q <S> <duty> <period>` at every
change of S by the stepper (laser mode `$32=1`, `M4` scaling with speed, the beam off at the end of a move) and `M <on> <ccw> <S>`
for the output state; S has up to three decimals (`12000.000`), `<duty>` and `<period>` are the counts of a 1 MHz PWM timer
for `$33` to `$36`. The power in effect is the S of the latest `M` or `Q`; the beam is on when the last `M` says on and
that S is above 0. `$30`, `$31` and `$32` take effect without a restart.

Simplifications: the readout and the view show S, its share of `s_max` and the watts of the curve; the sheet shows the dose map
(part C, see "Laser material"); the beam is a vertical line from the nozzle to the sheet, lit while the output is on and S is
above 0, drawn wider than a kerf (a core, a sheath and a glow with a halo on the sheet) so that it reads from the default view.

**Framing and warnings (part D).** Beam-off motion is a thin dashed line in the travel colour; beam-on motion is no line (the
dose shows it). The Laser section's Frame toggle draws the box of all beam-off positions (`travel`) and the box of the cells at or
above `mark` (`marked`). A frame is what the sender does (`G0` or `$J=` jogs, with or without low power); the simulator shows and
measures it. Warnings (stream, Job tab and the dump's `warnings`, each with `time_ns` of the last step before it and the position):
`beam_on_still` (an `M` event sets S above 0 with the beam on: power while nothing moves, or the beam is still on when the first
`M` or idle event after a step arrives: motion that ended with the beam lit; once per busy stretch, with S), `beam_outside_sheet`
(counted beam time at a position outside the sheet; once per busy stretch), `cut_without_air` (a cell is cut through while M8 is
off on a machine with `air_assist = true`; once per busy stretch), plus `tool_change_on_laser`, `z_without_axis` (part B) and
`cell_coarser_than_kerf` (part C, in `Hello`). M3 over-burns the first fraction of a millimetre of a line while the head is
slow, so a plain `M3` job at the default acceleration can give `cut_without_air`; `M4` scales the power with the speed.

```toml
format_version = 1
name = "Diode laser 10 W"
kind = "laser"

[axis.x]
steps_per_mm = 250
travel_min = 0
travel_max = 400

[axis.y]
steps_per_mm = 250
travel_min = 0
travel_max = 400

[laser]
power_w = 10
s_max = 1000
air_assist = true
```

A tool change: when the firmware reports `T <n>` (grblHAL `M6`, `$341=0`, the sender's `~`) at time t, the machine
stands still until t + `change_time_s`; every later event of the run comes that much later. The new tool cuts from
the end of the wait. A magazine machine marks the slot of the new tool; a tool in no slot is changed by hand with a
warning (`not_in_magazine`).

## Tool library (`tools/<name>.toml`)

| Key | Type | Range | Meaning |
|---|---|---|---|
| `format_version` | integer | 1 | File format. |
| `name` | string | 1 to 64 characters, no control characters | The library's name, its title in the Tools tab. |
| `tool` | array of tables | at least one | One `[[tool]]` per tool. |
| `number` | integer | 1 to 99, each once | The tool number of `T<n>`. |
| `name` | string | 1 to 64 characters, no control characters | The tool's name in the tool table panel. |
| `kind` | string | `"flat"`, `"ball"`, `"v"` | Tip shape: flat end mill, ball end mill, V-bit. |
| `diameter` | number | above 0, at most 100 mm | Cutting diameter. |
| `angle` | number | 10 to 170 degrees; `v` only, required there | Included angle of a V-bit. |
| `flutes` | integer | 1 to 20, optional | Cutting edges; shown, not simulated. |
| `length` | number | above 0, at most 500 mm, optional | Cutting length; shown, not simulated. |
| `gauge_length` | number | 0 to 500 mm, optional, default 0 | From the spindle's gauge line to the tip (spec n030). The machine position is the gauge line, so the tip is at machine Z minus this. |

```toml
format_version = 1
name = "Hobby tools"

[[tool]]
number = 4
name = "V-bit 60 degrees"
kind = "v"
diameter = 10
angle = 60
flutes = 2
length = 10
```

A tool number the program changes to but the library lacks cuts as a flat 6 mm end mill, with one warning
(`unknown_tool`) per number and run (Frage 330y, default A).

**The app writes this file** (spec a9j7): the Tools tab edits the library and `Save` makes `machsim-server` write
`<config>/tools/<name>.toml` (the name is `[a-z0-9][a-z0-9_-]{0,63}`) through a temporary file and a rename; `Save as` with a
name that exists asks first, and a file is never replaced by a save that did not ask to replace it. The values are checked by
the same function whether they come from this file, from the app's fields or from a `SetTools` message, so every limit above
holds for all three; the text of a refusal is `T<n> <key>: is <value>; allowed: <limit>` (the file reader adds the file, line
and column).

How the text is made: a file that does not exist yet is written in the canonical form: `format_version = 1`, `name`, the tools in
number order, each with its keys in the order of the table above, an optional key only when it is set, `angle` only for a V and
`gauge_length` only above 0, numbers in their shortest form (`6`, `32.5`). A file that exists is edited, not rewritten: only the
keys whose values changed change, a new tool is appended after the last tool in the style of the file, a deleted tool goes with
its table and the comments directly above it; every other comment, blank line and key order stays as it was. A tool whose number
is changed is a deleted tool and a new one. A hand-edited file that is not a tool library is replaced by the canonical form.

## Machine tools (`machine-tools/<key>.toml`, spec a9j7 parts B and C)

A machine remembers the tool library it uses, and the magazine slots the customer changed. The file is written by
`machsim-server` only (the Tools tab's [Use for this machine], the check box "Use for this machine" of Save as, [Forget]) and
may be edited by hand; the machine file itself is never touched.

| Key | Type | Range | Meaning |
|---|---|---|---|
| `format_version` | integer | 1 | File format. |
| `tools` | string | a library name, `[a-z0-9][a-z0-9_-]{0,63}` | The library in `tools/` the machine uses (required). |
| `slot` | array of tables | optional | One `[[slot]]` per magazine slot the customer changed from the machine file (part C). |
| `slot` | integer | 1 to 99, each once | The magazine slot (inside `[[slot]]`). |
| `tool` | integer | 1 to 99 | The tool in that slot (inside `[[slot]]`); one the library lacks shows `unknown_slot_tool`. |

```toml
format_version = 1
tools = "my-tools"

[[slot]]
slot = 3
tool = 5
```

**Where the file is.** `machine-tools/<stem>.toml` for `machines/<stem>.toml`; `machine-tools/generic-3axis.toml` for the
built-in machine; `machine-tools/db/<id>.toml` for the machine `db:<id>` of the machine database, where `<id>` is the entry's
id, so every combination `db:<id>--<variant>--<variant>` of an entry shares one file (the tools stay when the laser module or the
extension changes). A laser has no tools and no file. A name that is no plain file name (a path, `..`, anything but ASCII letters, digits, `-`, `_` and `.`) has no file: a mill with such a file
name cannot remember tools (`UseTools` says so), and a hand-placed file of it or of a laser is not listed in `Available.machine_tools`.

**Which library a run uses.** In this order: the `--tools` flag (or the `tools` of a scenario file), the job's `tools`, the library
`Configure` or `Open` names, the library the machine remembers, the library chosen so far, none (every tool number is a flat 6 mm
end mill). A flag, a job or a scenario that names a library is never replaced by a memory, so a pinned run is unchanged.
Choosing another machine (`Configure`, `Open`, the start screen) brings the library that machine remembers in place of one that was
only chosen so far; a machine that remembers nothing keeps the library in use. `machsim-ctl run` and `machsim-server` use the same
function, and `--print-scenario` prints the library the machine remembered, so the printed file gives the same run.

**What a broken memory never does: stop a machine.** An error in the file is one line `<file>:<line>:<column>: <what is wrong>`
(a missing `tools`, a library name that breaks the rule, an unknown key, a wrong type, another `format_version`, a syntax error, a
slot or tool outside 1 to 99, a slot twice). It is a warning in `Hello.warnings` (`remembered_file_invalid`) and the machine runs as
if nothing was remembered. A library the file names that does not exist, or does not read (a syntax error, a tool number 0), is the warning
`remembered_tools_missing`; it is also given when another library is in use (a flag, the job or the library chosen so far), so a
machine change that fell back says that the memory was not used. A slot the
machine's magazine lacks (or any slot of a manual machine) is `remembered_slot_unknown` and that entry is ignored.

**Written by the server.** [Use for this machine] writes the library in use (it has to be saved and unchanged) and a `[[slot]]` for
every slot that differs from the machine file, none when the magazine is as the machine file has it; the file goes through a
temporary file and a rename and the folders are created. [Forget] deletes the file and nothing else. Save as with the check box
ticked writes the library file first and the memory file second; if the second fails the library stays saved.

## Material (`materials/<name>.toml`)

| Key | Type | Range | Meaning |
|---|---|---|---|
| `format_version` | integer | 1 | File format. |
| `name` | string | | The material's name. |
| `color` | string | `#rrggbb` | Colour of the stock in the view. |
| `stock` | table | required | The blank (`[stock]`), in machine coordinates, its top at `top_z` (default: lying on the table of a mill, Z 0 for a laser's sheet). |
| `x0` | number | -100 000 to 100 000 mm | Lowest X. |
| `y0` | number | -100 000 to 100 000 mm | Lowest Y. |
| `x1` | number | -100 000 to 100 000 mm, above `x0` | Highest X. |
| `y1` | number | -100 000 to 100 000 mm, above `y0` | Highest Y. |
| `thickness` | number | above 0, at most 1 000 mm | The bottom is at minus this. |
| `cell` | number | 0.05 to 5 mm, at most 4 000 000 cells | Cell size of the stock's heightmap. |
| `top_z` | number | -100 000 to 100 000 mm, optional | Machine Z of the stock's top; the bottom is `thickness` below it (spec n030). Missing: on a mill the blank lies on the machine's table (its bottom at the table top, spec mr92 part B), on a laser the top is Z 0. |
| `laser` | table | optional; required for a laser run | How a sheet answers the beam (`[laser]`, spec qrdr part C), see "Laser material" below. A material with `[laser]` has a dose map instead of a heightmap: its `cell` may give more than 4 000 000 cells (a sheet over 16 000 000 cells gets the next coarser multiple of 0.05 mm). |

```toml
format_version = 1
name = "Pine"
color = "#d8b27a"

[stock]
x0 = 0
y0 = 0
x1 = 100
y1 = 60
thickness = 20
cell = 0.15
```

### Laser material (spec qrdr, part C)

A laser run needs a material with a `[laser]` table; a laser run with a material without one is an error naming the material.
A mill ignores the table.

| Key (`[laser]`) | Type | Range | Meaning |
|---|---|---|---|
| `kerf` | number | 0.01 to 2 mm; required | The width of the beam on the sheet (a top-hat strip of this width). |
| `mark` | number | at or above 0 J/mm²; required | The dose from which a mark shows; below it nothing does. |
| `dark` | number | above `mark`; required | The dose from which the mark has its full colour; between `mark` and `dark` the colour is the linear blend. |
| `mark_color` | string | `#rrggbb`; required | The colour of a fully marked cell. |
| `ablate` | number | at or above `mark`; optional | The dose from which material is removed. Missing: the material is only marked, never removed (no depth, no cut-through). |
| `depth_per_dose` | number | above 0, at most 10 mm per J/mm²; required with `ablate`, an error without it | Depth = (dose - `ablate`) x `depth_per_dose`; a cell is cut through when its depth reaches the sheet's thickness. |

The sheet is the job's or the material's `[stock]` (only its X, Y and thickness count); `cell` is the dose map's cell (0.1 mm
in the presets). The presets (plausible orders of magnitude calibrated to "a 10 W diode cuts 3 mm plywood at 300 mm/min in two
passes", not measurements):

| File | Sheet (mm) | `kerf` | `mark` | `dark` | `ablate` | `depth_per_dose` | Colour, mark colour |
|---|---|---|---|---|---|---|---|
| plywood-3mm | 300 x 200 x 3 | 0.15 | 0.1 | 1.0 | 1.0 | 0.15 | `#d9b98c`, `#3b2a1a` |
| acrylic-3mm (cast, opaque) | 300 x 200 x 3 | 0.2 | 0.5 | 2.0 | 0.8 | 0.16 | `#202020`, `#e8e8e8` |
| cardboard-2mm | 300 x 200 x 2 | 0.2 | 0.05 | 0.5 | 0.3 | 0.5 | `#b08a5a`, `#2a1d10` |
| anodised-aluminium (marking) | 150 x 100 x 1 | 0.08 | 0.5 | 2.0 | none | none | `#1d1d1f`, `#f2f2f2` |

```toml
[laser]
kerf = 0.15
mark = 0.1
dark = 1.0
mark_color = "#3b2a1a"
ablate = 1.0
depth_per_dose = 0.15
```

**The dose map.** One value per cell in µJ/mm² (`u32`, saturating), at most 16 000 000 cells, as one texture in the view. Every
span of time between two step-clock events (`S` or `Q`) of one busy stretch deposits `watts x time` along the path the
steps took in it, as a strip of the kerf's width shared among the cells in proportion to the area of the strip each covers, so the
sum of dose times cell area is the energy (the dump's `laser.energy_j`). An `M` event or an idle marker ends the stretch: those
carry the host's clock, and the time after one never counts. A beam lit while nothing moves warns but adds no dose.
The warning `cell_coarser_than_kerf` is raised when the cell in use is above the kerf.

**Simplifications.** The beam is a top-hat of width `kerf` with no Gaussian profile; dose is energy per area, averaged over a
cell, and does not depend on focus, Z, wavelength, ambient temperature, air assist or the order of passes; depth grows linearly with
dose above one threshold; a cell is cut through when that depth reaches the sheet's thickness; a beam lit while nothing moves warns
but adds no dose (its duration is host time); the material numbers are plausible orders of magnitude, not measurements. The view
draws a texel as the darkest of at least 0.3 mm of cells (a mark a tenth of a millimetre wide must still read), which is
wider than the kerf when you look closely; the numbers in the table and the dump are the cells'.

## Job (`jobs/<name>.toml`)

A job is one setup: it names the other files and holds what differs from job to job, so the machine, tool and material
files stay shared. `--job <name>` loads it; the app's Job panel creates, changes and saves jobs (`jobs/<name>.toml`,
written through a temporary file and a rename; a name is 1 to 64 characters of `a-z`, `0-9`, `-`, `_`, starting with
a letter or digit). Every key but `format_version` is optional.

| Key | Type | Range | Meaning |
|---|---|---|---|
| `format_version` | integer | 1 | File format. |
| `machine`, `tools`, `material` | string | a name in the folder | The files to use; missing: what the server was started with (flags), else the built-in one. A flag (`--machine ...`) wins over the job. |
| `stock` | table | optional | The block on the table (`[stock]`); without it the material's blank is the stock. |
| `x`, `y` | number | -100 000 to 100 000 mm | The corner of the block with the lowest X and Y (machine coordinates). |
| `length` | number | above 0, at most 100 000 mm | Size along X. |
| `width` | number | above 0, at most 100 000 mm | Size along Y. |
| `thickness` | number | above 0, at most 1 000 mm | Size along Z. |
| `top_z` | number | -100 000 to 100 000 mm, optional | Machine Z of the top. Missing: the bottom stays where the material's blank has it (on the table of a mill unless the material states `top_z`), so the thickness moves only the top. |
| `origin` | table | optional | The work zero (`[origin]`). |
| `anchor` | string | `"machine"` (default), `"front-left"`, `"front-right"`, `"back-left"`, `"back-right"`, `"centre"` | `machine`: the machine origin, nothing is sent. The others: that point of the stock's top (front is the lowest Y, left the lowest X). |
| `touch_plate`, `tool_setter` | tables | optional | Move the machine file's plate or setter (`x`, `y`: the centre, -100 000 to 100 000 mm); size and heights stay the machine's. A pad the machine lacks is an error. |
| `tool_change` | table | optional | `start_tool` (1 to 99: the tool in the spindle at time 0), `confirm` (boolean, default `false`: stop at a manual tool change), `[[tool_change.mount]]` with `program` and `tool` (1 to 99; every `program` once). Read, kept and saved; used from the parts of spec hzak that follow. |

The cell size is the material's `cell`, enlarged to the next multiple of 0.05 mm that keeps the grid at 4 000 000
cells or fewer, so a big block never fails (a 600 x 400 mm block of `acrylic` gets 0.25 mm); `Hello.job.cell` has the
size in use. A block that leaves the machine's travel is accepted and drawn, with the warning `stock_outside_travel`.

```toml
format_version = 1
machine = "hobby-router"
tools = "hobby-tools"
material = "pine"

[stock]
x = 50
y = 40
length = 160
width = 90
thickness = 18

[origin]
anchor = "front-left"

[tool_change]
start_tool = 2
confirm = true
```

`config/jobs/pine-sign.toml` is this job (the block spans X 50..210, Y 40..130, Z -20..-2; work zero at X 50 Y 40
Z -2); `probe-demo.toml` moves the plate of `probe-router` to X 80 Y 40 and its setter to X 250 Y 150.

An error is one line as in the other files: `<file>:<line>:<column>: <what is wrong>`; a name that does not exist or a
pad the machine lacks is reported at the key of the job file that asks for it. In the app the stock's five numbers are
fields (Enter or leaving a field sends it, Esc restores it), or the block is clicked, dragged on the table and resized
by its handles (a millimetre grid; the travel's limits, centre lines and the machine origin attract an edge within
8 pixels; Alt turns snapping off). Arrow keys nudge a selected block by 1 mm (Shift: 10 mm), Ctrl+Z and Ctrl+Shift+Z
undo and redo, Ctrl+S saves. A recorded run restarts at 0 after every change: its path never moves, so a moved block
is cut wherever the recorded path runs. A live run keeps the job it started with.

## Scenario (specs kthx and 2vw2)

A scenario is the whole setup of a run in one file: `machsim-ctl run --scenario <file>` (spec kthx, issue 53) and
`machsim-server --scenario <file>` (spec 2vw2 part C, issue 75) read the same format. The file can be anywhere and follows
the common rules above, `format_version = 1` included; every other key is optional, so a file of the first version stays
valid. `config/scenarios/` holds the examples and the setups the app saves ("Save setup as file").

```toml
format_version = 1

config = ".."                            # the config folder, relative to this file
machine = "db:sienci-longmill-mk2-30x30" # a file stem of machines/ or db:<id>
tools = "probe-tools"
material = "pine"
job = "probe-demo"
controller = "grblhal"                   # grblhal | fluidnc | linuxcnc | g2core
speed = 1.0                              # 1 real time, 0 as fast as possible
settings = ["$110=5000"]                 # sent first

# at most one of: program = "<name or path>", recording = "<name or path>", or the table
[sender]
tcp = "127.0.0.1:5000"
pty = false
open_to_network = false
```

- `config` (flag `--config`): The configuration folder. In the file: relative to the file; default `config` of the working directory.
- `machine` (flag `--machine`): A machine file stem or `db:<id>` (spec 95sn).
- `tools` (flag `--tools`): A tool library name.
- `material` (flag `--material`): A material name.
- `job` (flag `--job`): A job of `<config>/jobs/`. Its machine, tools, material, plate and setter positions, stock and work zero are used; `--machine`, `--tools` and `--material` (and their keys) win over the job's names. `confirm` and `mount` are ignored by `machsim-ctl` (it answers every tool change with `~`).
- `controller` (flag `--controller`): `grblhal` (default), `fluidnc`, `linuxcnc`, `g2core`. A sender needs grblhal or fluidnc.
- `speed` (flag `--speed`): 0 or more; the server's default is 1, `machsim-ctl`'s 0. FluidNC and g2core run at 0 only, LinuxCNC at 1 only.
- `settings` (flag `--setup`): Strings `$<n>=<value>` (`n` 0 to 65535, the value non-empty and printable, each `n` once), sent to the firmware before any sender can connect. A setting the firmware rejects stops the run with `<scenario>:<line>:<column>: the firmware rejected ...`.
- `program` (flag `--gcode`): A G-code file the server sends (`machsim-server` with grblhal, linuxcnc, fluidnc or g2core).
- `recording` (flag `--events`): A recorded event file the server plays. `machsim-ctl run` refuses it: it runs a firmware, a recording is for `machsim-server`.
- `[sender] tcp` (flag `--tcp`): The sender's TCP address (`5000` or `addr:port`; port 0 is a free one). Without `tcp` and `pty` the address is `127.0.0.1:0`; with `pty` alone there is no TCP port.
- `[sender] pty` (flag `--pty`): A serial device (pty) as well.
- `[sender] open_to_network` (flag `--open-to-network`): Allows a `tcp` address that is not loopback (Frage mea6: an address alone is refused).

`program` and `recording` are one source each, and so is the `[sender]` table: two of them are an error at the later one.
A bare name (no `/`) in `program` or `recording` is a name in `<config>/programs/`; any other path is relative to the
scenario file. A key outside its table (`tcp` at the top) is an unknown key. Errors are `<file>:<line>:<column>: <message>`.

**Flags win over the file.** The order is: flags, then the file, then the job's names, then the built-ins. A source flag
(`--gcode`, `--events`, `--sender`, `--tcp`, `--pty`) replaces the file's source; `--tcp` and `--pty` together with a file
that has a `[sender]` table keep the keys they do not give. A `--setup` line replaces the file's line for the same `$`
number and is otherwise added; a `--setup` line that is not a `$` setting is sent but not printed.

**`--print-scenario`** (both binaries) writes the effective setup as a scenario to standard output and exits 0 without
starting a firmware or binding a socket: every key with its effective value (the defaults of `controller` and `speed`
included), the config folder and the paths absolute, a bare name kept. Reading the printed file and printing it again gives
the same text byte for byte. `--stock`, `--cell`, `--no-stock` and `--tool` have no key (a job holds the stock and the
tools); they are named on standard error as not printed.

```bash
machsim-server --scenario config/scenarios/longmill-sender.toml
machsim-server --machine probe-router --tcp 127.0.0.1:5000 --print-scenario > my-setup.toml
```

What the firmware is sent before a sender can connect, in this order, each line to be answered `ok`: the machine's lines
(`db:` machines), `$341=0` (the server only), the scenario's settings and `--setup` lines, the job's start lines (`M61 Q<n>`
for `start_tool`, `G10 L2 P1 X Y Z` for a work zero that is not the machine origin). `machsim-ctl` prints `tcp ...`,
`pty ...` and `control ...` only after that. `machsim-ctl run` with a scenario works with `--controller grblhal` only;
with another controller `--scenario`, `--dump` and `--control` are refused (so are the faults below). `machsim-server`
refuses a `[[fault]]` table with "faults are for machsim-ctl run".

### Faults (`[[fault]]`, spec kthx parts B, C and D)

`machsim-ctl run --scenario` also reads a fault script: one `[[fault]]` table for each failure the broker puts on the wire
between the sender and the firmware. The firmware is real (or nothing): a fault changes what crosses the wire and the
firmware itself is never emulated; no alarm text is invented (an alarm in the dump is one the firmware raised). Every fault
has exactly one trigger, fires at most once per run, and is recorded in the dump's `faults`.

```toml
format_version = 1
job = "probe-demo"
settings = ["$110=5000", "$111=4000", "$112=3000"]

[[fault]]                      # the third line gets error:3 and never reaches the firmware
id = "third-line-fails"
kind = "error"
line = 3
code = 3

[[fault]]                      # the cable drops while the fifth line is being sent
kind = "drop"
line = 5
bytes = 4
```

- `id` (optional): `[a-z0-9-]{1,32}`, unique; default `fault-<index>`, the index counting from 0 in file order.
- Trigger `line = N` (1 to 1 000 000): the Nth line the sender starts since the run's start or the last reset, counted by the
  broker across reconnects (realtime bytes such as `?`, `!`, `~`, 0x18 and any byte from 0x80 up are not lines, nor are
  the harness's own lines). Two faults on one line are an error.
- Trigger `time = T` (part D; seconds, 0 to 1 000 000, a whole or decimal number): the run clock, the time base of the rebased
  event stream (`--rebased`, `--idle-gap`: the first step of a run is one gap after 0, a pause for the sender is one gap). The
  fault fires at the first step at or after `T`, with the simulated clock stopped there; its `F` line in the event file stands
  on that step's tick, right after the step. A trigger past the end of the program never fires (`fired` false). Faults that
  act on a moment have a number in the event file: `F <n>`, `n` the fault's index in the file, from 0.
- Trigger `position = { x = [lo, hi], y = [lo, hi], z = [lo, hi] }` (part D; machine mm, inclusive, at least one axis, each `lo`
  not above `hi` and the range inside the travel of its axis on the machine the run uses): fires at the first step after which the
  machine stands inside the box, again with the clock stopped there. `[50, 300]` for X at 250 steps per mm is the step at X 50.000
  (step 12 500). The ranges are rounded inwards to whole steps with a tolerance of a millionth of a step.
- At most 256 faults may stop the clock (a `time` or `position` trigger, or kind `delay` or `input`).
- Kinds (effect `injected`: only the wire changes; `firmware`: the firmware reacts as on a machine):

| Kind | Keys | What happens at line N | Effect |
|---|---|---|---|
| kind `error` | `code` 0 to 255 | The line is not forwarded; the sender gets `error:<code>` (after the replies the firmware still owes for earlier lines). | injected |
| kind `drop` | `bytes` 0 to 4096, default 0 | The first `bytes` bytes of the line (counted from its first non-blank byte, its line end included) reach the firmware, then the sender's connection is closed. The firmware gets the unfinished line ended with `#`, and its whole reply (`ok` or `error`, and the lines of a `$` read) is swallowed. On a pty the bridge closes the master (the sender's reads end), opens a new pty and prints `pty <path>` again; the dump's `transport.pty` names the new one. | injected |
| kind `garble` | `mode` `"flip"` with `byte` 0 to 255 and `bit` 0 to 7, or `"truncate"` with `byte` 0 to 255 | The reply the firmware gives to the line (its `ok` or `error:<n>` line, `\r\n` included) is changed on its way: one bit flipped (`ok` with byte 0, bit 0 is `nk`) or only the first `byte` bytes sent (`byte = 1` is `o` without a line end, followed directly by the next output). A status report that comes between is not touched. | injected |
| kind `stuck` | none | The line and every later one (blank ones too) are neither forwarded nor answered until the sender sends 0x18; `?`, `!`, `~` and the other realtime bytes still pass, and after the 0x18 the firmware's welcome line reaches the sender. Faults on later lines do not fire meanwhile. | injected |
| kind `delay` | `delay` above 0, at most 600 (seconds, part D) | The reply to the line, and every byte the firmware writes behind it, reaches the sender `delay` of the firmware's own simulated clock late (which also runs while the firmware is idle; at `--speed 1` that is real time, at `--speed 0` the idle time is skipped and the delay costs a fraction of a second of wall time). The firmware never knows. | injected |
| kind `reset` | none | The broker sends a soft reset (0x18) to the firmware before the line, holds the line until the firmware's welcome line has come (at most 5 s), then forwards it. A reset in motion is the firmware's own business (`ALARM:3` when it stops the steppers). | firmware |
| kind `input` | `pin` (`"door"`, `"estop"`, `"reset"`, `"hold"`, `"start"`, `"probe"`), `level` (`"on"`, `"off"`; `"auto"` for the probe only), optional `duration` (seconds, above 0, at most 600; spec anjs part B; not for the probe) | The firmware's control input is set, or the probe input is forced (see "Control inputs" and "The probe input" below). At a line the line waits until the machine is at rest. | firmware |

At a `time` or `position` trigger (part D) the same kinds act at the fault point instead of at a line: `error` and `stuck` on the
next line the sender starts after it, `drop` closes the connection there, `garble` and `delay` take the next `ok` or `error`
reply line the firmware writes, and `reset` is a soft reset the firmware gets at that tick: the tap hands 0x18 to the serial
interrupt with the clock stopped and keeps it stopped until the firmware has handled it, so that the alarm, the spindle and
coolant off and the `A 3` line all stand on the tick of the stop. Run the same scenario twice and the `F` ticks, the steps and
the alarm's tick are the same, also under load.

```toml
[[fault]]                      # a soft reset at X 50 while G1 X100 F300 runs: ALARM:3 at step 12 500 in every run
kind = "reset"
position = { x = [50, 300] }

[[fault]]                      # the first ok after simulated second 2 arrives garbled
kind = "garble"
mode = "flip"
byte = 0
bit = 0
time = 2.0

[[fault]]                      # the reply to line 3 comes 1.5 simulated seconds late
kind = "delay"
line = 3
delay = 1.5
```

Errors are `<file>:<line>:<column>: <message>` as everywhere in the scenario: an unknown kind (the message lists them), a
missing or second trigger, `line` 0, two faults on one line, a repeated `id`, a key that belongs to another kind
(`` `code` is a key of kind "error", not of kind "drop" ``), a missing key of the kind, a `time` outside 0 to 1 000 000 seconds, a
`delay` of 0 or above 600, a `position` without a range, with a pair that is not `[lo, hi]` or with `lo` above `hi`, and (when the
machine is known) a range outside the travel of its axis. Fixtures:
`tests/fixtures/scenarios/fault-*.toml`, `points.toml` and `bad-fault-*.toml`. `--print-scenario` prints the table with every key written.

The inputs file of a run with such a fault is `machsim-inputs 3`: the lines of the file the run would have had (the probe rules and
the switches, unchanged), then `gap <ticks>` (the idle gap of the run clock) and one `at <n> time <ticks>` or
`at <n> box <x0> <y0> <z0> <x1> <y1> <z1>` line (steps from the power-on position, inclusive) for each fault with a `time` or `position`
trigger; `tests/fixtures/inputs/points.txt` is the one of `points.toml`. The simulator then takes commands on its standard input
(`continue`, `reset`, `sync`, `arm <n> <seq>`, `timer <n> <ticks>`) and ends when the pipe closes; a run without such a fault gets the
file and the event file it had before. The file is internal: it is written by `machsim-core` and read by the patched simulator only.
A run with an `input` fault has the header `machsim-inputs 4`: the same lines, and the simulator accepts the pipe command `input`
(below).

#### Control inputs (kind `input`, spec anjs part B)

An `input` fault sets one of the firmware's control inputs, as a switch on a real machine would: the machine model drives the
firmware's own input pins through the tap, so every reaction (the door's hold and its `Door:` states, the e-stop's `ALARM:10`, a reset's
`ALARM:3` in motion, a feed hold's `Hold:0`, a cycle start) is the firmware's, and `?` shows the input in `Pn:` as the firmware prints
it. `pin` names the input and `Pn:` letter (`door` D, `estop` E, `reset` R, `hold` H, `start` S; with limit switches pressed the
axes come first: `Pn:XD`); `level = "on"` makes it active, `"off"` releases it; `duration` (a seconds value on the firmware's own clock, the
one of `delay`) sets it back to the other level after that long, so a pulse is `level = "on"` with a `duration`. Two faults can press and
release the same pin (`level = "on"` at a position, `level = "off"` at a line).

```toml
[[fault]]                      # the door opens at X 50 during a cut and closes 2 s later
kind = "input"
pin = "door"
level = "on"
duration = 2.0
position = { x = [50, 300] }

[[fault]]                      # an emergency stop at X 30: the firmware's own ALARM:10
kind = "input"
pin = "estop"
level = "on"
position = { x = [30, 300] }
```

- **At a `time` or `position` trigger** the simulated clock stops at the step (a fault point, as above), the pin is set, and the
  clock stays stopped until the firmware has taken the input (a reset or an e-stop stops the machine in the same tick; a door or a
  feed hold decelerates it by the firmware's own steps), so that the `N` line, the state lines, the spindle and coolant off and the alarm all stand on
  the tick of the stop and every later step is at the same tick in every run, also under load. A `time` trigger fires at a step, so
  a machine that stands (in a hold, behind its door) never reaches one: press the next input with a `line` trigger.
- **At a `line` trigger** the broker holds the line until the firmware has answered every line before it and the machine is at rest
  (nothing planned or stepping; a machine in a hold, behind its door or in an alarm is at rest), the pin is set (the dump's fault has
  `time_ns` and `position` of that moment), the firmware has taken it, and then the line goes on. The change lands in an idle
  stretch of the event stream, so it is at the same place in the rebased stream in every run. With a `duration` the clock then waits
  for the lines that follow (until the first that moves the machine) and before the release for the grbl thread, so `F`, `N S`, `R run`,
  `F`, `N -` come in this order in every run (limits: `docs/guides/testing-a-sender.md`).
- **Event file.** `N <letters>` after every change of an input the firmware sees: the limit axes `X Y Z`, then `R H S D E`, or `-` for none;
  in a run with this header every state change of the firmware is an `R` line (`run`, `hold`, `door`, `alarm`, `idle`). In every run, with or without
  this header (issue 135), a machine that waits in a hold, behind its door, in an alarm or in a program stop (`M0`) is idle (`I 1`), so the pause is not part of the rebased time. The dump's
  `inputs` lists the active inputs after each change (`["x"]`, `["door"]`, `[]`) and `states` the firmware's states.
- **The firmware's behaviour** (grblHAL `ed377fe`, built simulator): the door in motion stops the machine with the firmware's own deceleration (`$120`: 4 mm at F600 and the default settings)
  (`Door:2` while it decelerates, `Door:1` while it stands with the door open, `Door:0` once the door is closed), then waits for `~`; the e-stop is
  `ALARM:10` with `[MSG:Emergency stop - clear, then reset to continue]`, `Pn:E`, and neither `$X` (`error:79`) nor a soft reset unlock
  while it is on; after it is off, 0x18 and then `$X` (after the message `[MSG:'$H'|'$X' to unlock]`) bring the firmware back to `Idle`;
  a reset input in motion is the firmware's `ALARM:3` as after 0x18; a feed hold is `Hold:0` once stopped and a cycle start resumes it.
  `?` words that last only as long as the input (`Door:1` for the `duration`) are seen only when the clock goes slowly (`--speed 1`) or by luck at
  `--speed 0`; read them from the dump's `states` instead.
- Errors: an unknown `pin` (the message lists them), a `level` other than `"on"` and `"off"` (`"auto"` is the probe's only), a `duration` of 0 or above 600, a missing `pin` or `level`, and a `pin`, `level` or
  `duration` on another kind. Fixtures: `tests/fixtures/scenarios/door.toml`, `estop.toml`, `estop-release.toml`, `input-*.toml` and
  `bad-fault-input-*.toml`; the inputs file of a door at a position is `tests/fixtures/inputs/inputs-door.txt`.

#### The probe input (pin `probe`, spec zr2q part A-ii)

`pin = "probe"` is the setter's (or the touch plate's) failure at a moment the script chooses, the same in every run: the setter
already closed when the probe move starts (the firmware's `ALARM:4`) and the setter never hit (`ALARM:5`). It forces the level of the
probe input that the machine model's contact rules (spec n030) otherwise drive: `level = "on"` is closed, `"off"` is open whatever
the rules say, `"auto"` gives it back to the rules. The forced level is an input of the environment into the tap's probe model;
the alarm, the states and every message come from the firmware (ADR aafb: no emulation). A change is written as `P <0|1>` (when the
level changes), the probe input shows as `Pn:P` in `?` while it is closed, and a forced level stays until another fault sets it
(it survives a soft reset). The pin takes the same triggers as the control inputs (`line`, `time`, `position`) and the pipe command
`input probe <on|off|auto> [<n>]`; it has no interrupt, so nothing waits for the firmware after it is set, and it takes no `duration`
(a failed setter stays failed until a fault says otherwise). It is grblHAL's only, like every scenario key.

```toml
[[fault]]                      # the setter is closed before `T2 M6` (line 6): ALARM:4 when the probe move starts
kind = "input"
pin = "probe"
level = "on"
line = 6

[[fault]]                      # or: never hit, scripted by position: open when the machine stands over the setter above G59.3 Z
kind = "input"
pin = "probe"
level = "off"
position = { x = [248, 252], y = [148, 152], z = [-40, 0] }
```

- **`line` counts from the last soft reset, and a fault fires once**: a fault that gives the probe back (`"auto"`) after the recovery
  of a failed change needs a number above the lines sent before the reset (`tests/fixtures/scenarios/tool-change-probe-recover.toml`:
  lines 1 to 3 before the alarm, the recovery is `$X` and the modal state `G90`, `G21`, `G94`, and `T2 M6` is line 5).
- **In a tool change with touch-off** (`$341=3`, spec zr2q) the probe is forced before the handler starts. The firmware's probe
  cycle then finds it closed (`ALARM:4`, state `Alarm`, `Pn:P`, the machine stands at the setter at the G59.3 Z, no `T` event) or
  never closes it (`ALARM:5` after the whole search travel `$342`, `$#`: `[PRB:..:0]`). The event file has `U <new tool>` at the
  probe start, the `R alarm` and `A` lines, and `U <old tool>` (the hook's end call with the tool the firmware still has): the probe
  model measures with the firmware's tool again, not with the one that failed (the known limit: the spindle may physically hold the
  new tool). Dump: `alarms`, the fault with `fired`, `effect` `firmware`, `detail` `{ pin, level }`, `tool` the old one.
- **Rest rule.** At a `line` the input waits until the machine rests as for the control inputs; a tool change counts as running from
  the sender's cycle start (after 0xA3) until the handler's end call, so a fault at the line behind a `T<n> M6` waits for the whole
  touch-off.
- Errors: `duration` with the pin `probe`, a `level` other than `"on"`, `"off"` and `"auto"` for it, `"auto"` for another pin, each at
  the key with file, line and column. Fixtures: `tests/fixtures/scenarios/tool-change-probe-*.toml`, `bad-fault-probe-*.toml`,
  `bad-fault-door-auto.toml`; the recorded runs `tests/fixtures/tool-change-probe-{closed,open,box}.*`.

### Reset (spec kthx part C)

`machsim-ctl reset --control <path> [--scenario <file>]` starts the run behind the socket again, so that many tests run in
a row against one `machsim-ctl run`: the ended run's dump is written to `--dump` with `reason` `"reset"` (a move that is on
is waited for first), the firmware is shut down (Ctrl-F, killed after 5 s), the event file starts empty, a new firmware runs in a
fresh directory and gets the setup lines again (the scenario's settings, the job's start lines, `--setup`), the fault script
is armed again and the line count starts at 0. The listeners, the pty and every connected sender stay; the owner receives
the new firmware's welcome line and stays the owner. Bytes a sender writes while the firmware is replaced are dropped.
`--scenario` names another scenario for this and the following runs (a later bare `reset` repeats it); it is read and
checked before anything stops, and a file with an error is refused with its error line and leaves the running firmware, its
state and the event file as they were. The scenario's own `[sender]` ports are ignored (the listeners stay), a program is
refused, and the controller stays grblhal. A sender's own 0x18 is only the firmware's soft reset: its settings, the fired
faults and the line count go on. `reset` is for a run that waits for senders: with `--gcode` it is refused. The answer is one
JSON line, `{"reset":"ok"}`, or `{"error": "..."}` (the client prints the message to standard error and exits 1).

**Save setup as file.** The app's button (Job tab, Files) sends `SaveSetup { name, replace }`; the server writes
`<config>/scenarios/<name>.toml` with the text `--print-scenario` gives for the setup of the run, and answers
`SetupSaved { path }`. The name follows the job name rules; a name with `/` is `Error save`. Without `replace` (the
default) the file is created new: a file that exists, even one that appeared after the app's last `Hello`, is left as it
is and answered with an `Error save` whose text ends in "the file exists"; the app then asks "Replace?" and sends the
same message with `replace: true`.

## State dump (spec kthx)

`machsim-ctl run --dump <file>` writes the state of the run when it ends (the sender left with `--exit-when-idle`, the
`--gcode` program is out, SIGINT or SIGTERM); `machsim-ctl run --control <path>` opens a Unix domain socket (mode 0600, the
path must not exist, removed at the end) and `machsim-ctl dump --control <path>` prints the dump of the running machine as
one JSON line at any moment. The dump is the JSON object `machsim-dump`, `format_version` 1, with these keys in this order
and no wall-clock value in it. Lengths are mm rounded to 0.001, times are integer nanoseconds of the run clock (the
rebased time base of `--rebased`, `--idle-gap` included). New keys keep the version; removing a key or changing its
meaning bumps it. The keys:

- `format`, `format_version`: `"machsim-dump"`, `1`
- `reason`: `"end"` (written to `--dump`), `"request"` (`machsim-ctl dump`) or `"reset"` (written to `--dump` when `machsim-ctl reset` ends a run)
- `controller`: `"grblhal"`
- `scenario`, `job`: the scenario path as given and the job name, or `null`
- `time_ns`: run time of the last step (of the last event when the machine never stepped)
- `steps`: `{ x, y, z }`: net signed steps counted from the tapped step events
- `position`: `{ x, y, z }`: the machine position computed from those steps by `machsim-core`, not the firmware's `MPos`; on a machine with stall limits it is where the head is, the steps plus what the axes lost
- `commanded`, `lost_steps` (spec ds2m; only for a machine with a `max_rate` or `max_accel` key, so every other dump is unchanged; `format_version` stays 1): `commanded` is `{ x, y, z }` in mm, the position the firmware's steps alone give (what `position` was before a machine could lose steps), `lost_steps` is `{ x, y, z }` in whole steps, actual minus commanded along the commanded direction (0 on an axis without a limit). See "Lost steps" below
- `tool`: the tool number of the last `T` event, or `null`
- `spindle`, `coolant`: `{ on, ccw, rpm }`, `{ flood, mist }` after the last events; `rpm` is the S of the last `M` or `Q` event (a whole number, else up to three decimals)
- `warnings`: `{ kind: "out_of_travel", axis, time_ns }`, one per excursion out of the travel, in run order (on a machine with stall limits also `near_limit` and `lost_steps`, see "Lost steps"; at one step they come before `out_of_travel`); on a mill also `{ kind: "tool_in_table", time_ns, position: { x, y } }` once per episode of the tip below the table top (spec mr92 part B); on a laser also `{ kind: "z_without_axis", axis: "z", time_ns }` and `{ kind: "tool_change_on_laser", time_ns }`, each once, and (part D) `{ kind: "beam_on_still" | "beam_outside_sheet" | "cut_without_air", time_ns, position: { x, y }, s? }` (`s` for `beam_on_still`) and `{ kind: "cell_coarser_than_kerf", time_ns: 0 }`, sorted by `time_ns`; in the end dump of a run whose event file ends in the middle of a line (the firmware was killed) also `{ kind: "event_file_cut", time_ns, line }` (`line` is the 1-based number of the line that was left out; issue 112), last in the list
- `laser`: `null` for a mill; for a laser the power meter (spec qrdr part C, new keys keep `format_version` 1): `power_w`, `s_max`, `curve` (the pairs or `null`), `beam_ns` (counted time with the beam on), `energy_j` (sum of W x time, 0.001), `by_s` (one `{ s, watts, time_ns, energy_j }` per S above 0 that counted time, ascending, 0.001), `travel` (the box `{ x0, y0, x1, y1 }` of all positions reached with the beam off, or `null`), `marked` (the box of the cells at or above `mark`, or `null`), `cut_area_mm2` (cut-through cells times the cell's area, 0.001)
- `firmware.status`: the full status report (`0x87`) as `raw` and parsed: `state` (`Idle`, `Alarm`, `Door:1`, ...), `mpos`, `wpos`, `wco` (each an array or `null`), `pins` (`Pn:` letters, `""` for none), `feed`, `speed`; `null` when it was not answered
- `firmware.settings`: `{ read_at_ns, stale, values }`: the last `$$` reply, `values` maps the number to the value as the firmware printed it (`"110": "5000.000"`); `stale` is true when the machine was not idle and the values are from an earlier read (or never read: `read_at_ns` is `null`)
- `firmware.offsets`: the last `$#` reply by name (`"G54": [x, y, z]`, `"TLO": [...]`, `"PRB": { "position": [...], "ok": true }`) and `raw`, the lines as printed; `null` when never read
- `firmware.parser`: `{ raw, tool }`: the last `$G` line and its `T` word, or `null`
- `inputs`, `states`, `homed` (spec anjs part A1; left out when empty, so older dumps are unchanged): `inputs` is `{ time_ns, active }` per change of the inputs the firmware sees (`active`: the pressed limit axes as `"x"`, `"y"`, `"z"`, then from spec anjs part B the control inputs as `"reset"`, `"hold"`, `"start"`, `"door"`, `"estop"`), `states` is `{ time_ns, state }` per change of the firmware's state (`idle`, `run`, `hold`, `jog`, `home`, `alarm`, `door`, `check`, `tool`, `sleep`), `homed` the axes of the last successful homing cycle
- `power_cut` (spec anjs part A2; left out of the dump, not `null`, when no shut-off switch took the power from the motors, so older dumps are unchanged): `{ time_ns, axis, end }`, the run time of the tap's `O` event, the axis (`"x"`, `"y"` or `"z"`) and the end of the switch (`"min"` or `"max"`); only the first cut is kept. A machine whose `start` lies on a shut-off switch has it at time 0 (the motors have no power at power-on)
- `alarms`: `{ code, time_ns }` per alarm the firmware raised (the tap's `A <code>` event), in order; never an alarm the firmware did not raise
- `messages` (spec zr2q part A-iii; left out when empty, so older dumps and every run in `$341` 0 and 4 are unchanged; `format_version` stays 1): the texts of the firmware's `[MSG:...]` lines in the order it wrote them, as strings, without `[MSG:` and `]` (an empty `[MSG:]`, which the firmware prints at the end of `$H` and of a manual tool change, is `""`). **No time**: the two moments a message could be stamped with (the grbl thread that raised it, the stepper that reaches a `(msg, ...)` block) are not the same, so only text and order are promised. Only while the firmware's tool change is `$341` 1 to 3 or it reports an ATC (a macro): see "The firmware's messages" below
- `changer` (spec zr2q part B; left out for a manual changer, so older dumps are unchanged; `format_version` stays 1): `{ "in_spindle": <tool or null>, "slots": [{ "slot", "tool", "present" }], "source": "model" }`, the magazine of the machine file and the run's `T` events: the tool in the spindle (the dump's `tool`) leaves its slot empty (`present` false), every other slot holds its tool. It is **a model, not firmware state**: the firmware knows no slot.
- `faults` (spec kthx part B): one entry per `[[fault]]` in file order: `id`, `kind`, `effect` (`"injected"` or `"firmware"`), `trigger` (`{ "line": N }`, `{ "time": seconds }` or `{ "position": { "x": [lo, hi], ... } }`), `fired`, and when it fired `line` (the line count then), for a fault on the simulated clock (part D) `time_ns` (the rebased run time of its first `F` event) and `position` (`{ x, y, z }`, the machine's position then, mm to three decimals), and `detail`: for `error` `{ replied: "error:3" }`, for `drop` `{ bytes }`, for `garble` `{ mode, before, after }` (the reply as it was and as the sender got it; `{}` until the reply came), for `stuck` `{ swallowed }` (the lines it swallowed so far), for `delay` `{ delay: seconds }`, for `reset` `{}`, for `input` `{ pin, level, duration }` (the seconds only when the fault has one). A fault the firmware itself caused (grblHAL repeats the last error until a `$` line) is in no entry: an injected `error` is a fault that fired, with `lines.forwarded` below `lines.started`
- `lines`: `{ started, forwarded, answered }`: the sender's lines (blank ones left out; one a fault withheld counts as started only, a dropped one as started and, with bytes, forwarded) and the `ok` and `error` answers (an injected `error` counts), counted by the broker since the start or the last reset
- `transport`: `{ tcp: "127.0.0.1:<port>" or null, pty: "<path>" or null }`

A request asks the firmware for `$$`, `$#` and `$G` only when the sender has no line outstanding (it waits up to 1 s for
that) and the state is `Idle` or `Alarm`; otherwise only the status is read and `firmware.settings.stale` is true. The
sender's next line waits meanwhile and none of the replies reaches it. `machsim-ctl run` writes the file form
(indented, arrays of numbers on one line); `machsim-ctl dump` prints the same object on one line. `tests/fixtures/dump-3axis.json`
is the end dump of `tests/fixtures/grblhal-3axis.nc` on the built grblHAL with `tests/fixtures/scenarios/settings.toml`.

### The firmware's messages (event line `W`, dump key `messages`, spec zr2q part A-iii)

The patched grblHAL writes one event line per `[MSG:...]` line it sends to the sender: `<tick> W <text>`, the text between `[MSG:`
and the closing `]` (an empty `[MSG:]` is `<tick> W ` with an empty text), in the order in which the firmware says them, also relative to its own `T` and `R` (the line is written where the firmware puts the message in its send buffer, issue 140: `W`, `T 2`, `R idle` at the end of a manual tool change). They are the firmware's own
words (the core's tool change: `Reference tool length offset established`, `Warning: Perform a probe with $TPW first!`, `Probe
failed, try again.`, `Press cycle start to continue.`, `Remove any touch plate and press cycle start to continue.`; a program's
`(msg, ...)` comments); the harness adds none. A message that the wire cuts in several pieces, two in one write, or one cut off
by a soft reset gives exactly one whole line or none (one already in the send buffer when the reset comes gets its line, whether or not the sender reads it): a wire line is a message when it starts with `[MSG:`, ends with `]` and ends at its
line end.

- **Only in the modes that have a tool change of their own.** A `W` line is written only while `$341` is 1, 2 or 3 or the firmware
  reports an ATC (a macro changer, part B), judged per line. Every run in `$341` 0 and 4, and every recorded run of today, has none,
  so those files, and the dumps made from them, are byte for byte as before.
- **Untrusted text.** The text is the firmware's and a program's `(msg, ...)`. It is **cut at 200 bytes** (`MESSAGE_MAX_BYTES`; a character
  is never split, and nothing marks the cut); every byte that is not text (a control byte, a byte that is not UTF-8, a C1
  control, U+2028, U+2029) is written as U+FFFD, so no text can end the line, start another event line or make the file unreadable. The
  tap's file is always valid UTF-8. A reader refuses a `W` line with a text over 200 bytes or with a control character (a file that
  was not made by the tap) and reads bytes that are not UTF-8 as U+FFFD (`machsim_core::decode_event_bytes`).
- **The tick** of a `W` line is the tick of the event before it: it only keeps the file's ticks from going back, and moves no other
  line's tick. `machsim-ctl run --rebased` and the idle rebase keep the text as it is (spaces at its end too). A reader that does not
  know `W` stops at the line with "unknown event tag", never misreads it; event files are made and read by the same build, also the
  `--events` recordings the server plays (the server and the app ignore the line: the stream carries moves, not messages, and stays at
  `format_version` 18).
- **The dump** has the texts in `messages`, in file order, without a time.

## Tool length (spec n030)

The machine position is the spindle's *gauge line*; the tool tip is at machine Z minus the tool's `gauge_length`
(0 for every file without the key, so nothing changes for them). Cutting, the view and the probe use the tip. A machine
with a `[tool_setter]` and/or a `[touch_plate]` drives grblHAL's probe input: the probe is triggered when the tool axis
is over the pad (the setter's disc, the plate's rectangle) and the tip is at or below the pad's top. Setter and plate
are wired in parallel. The plate lies on the stock, so its top is the stock's `top_z` plus `thickness`; a machine with
a plate run without a stock (`--no-stock`) gets the warning `plate_without_stock` and the plate is left out.

The shipped example is `probe-router` (setter at X 280 Y 160, 10 mm, top at Z -70; plate at X 20 Y 20, 30 x 30 x 10 mm)
with `probe-tools` (T1 flat 6 mm, `gauge_length` 40; T2 flat 3 mm, 32.5) and `pine-probe` (the blank 0..100 x 0..60,
top at Z -60, 20 mm thick). Run it with the real grblHAL (built with NGC expressions by `scripts/build_grblhal.sh`):

```text
machsim-ctl run --config config --machine probe-router --tools probe-tools --material pine-probe \
    --events out.txt --setup '$341=0' --tcp 0
```

then send `tests/fixtures/tool-length.nc` with a sender that answers the tool change (`T1 M6`) with `~`. The program:

1. `T1 M6`, then `G38.2` down on the plate at X 20 Y 20: grblHAL reports `[PRB:20.000,20.000,-10.000:1]` (the tip of
   T1 is 40 mm below the gauge line and touches the plate's top at Z -50). The tool runs on 0.6 mm while it stops, so
   the program goes back to the probed point (`G1 Z[#5063]`) and sets the work zero there, `G10 L20 P1 Z10`.
2. `G38.2` on the setter: `[PRB:280.000,160.000,-30.000:1]`; `#100 = #5063` keeps it as the reference. Cut 1 with T1
   at work Z -2.
3. `T2 M6`, `G49`, `G38.2` on the setter again: `[PRB:280.000,160.000,-37.500:1]`. `G43.1 Z[#5063 - #100]` sets the
   tool length offset (-7.5, shown by `$#` as `[TLO:0.000,0.000,-7.500]`). Cut 2 with T2 at work Z -1.

Both cuts come out as deep as programmed, 2.000 and 1.000 mm. `tool-length-fixed.nc` does not measure T2 but applies
`G43.1 Z-7.5`, the offset T2 of `probe-tools` should get: with a library that says T2 is 3 mm longer (`gauge_length =
35.5`) the same program cuts 4 mm deep, 3 mm too deep, which shows in the stock. `machsim-server --live` takes the same
files with the same flags and draws the setter, the plate and the tool at its gauge length.

## Machine database (spec 95sn, spec mr92 part A)

A machine name `db:<id>` stands for an entry of the open machine database
([curvyo/machine-database](https://github.com/curvyo/machine-database), CC0, schema 1) wherever a machine name is accepted:
`--machine` of `machsim-server` and `machsim-ctl run`, `Configure { machine }`, the job file's `machine` key and the
scenario's job. A name starting with `db:` is never looked up in `machines/`. `machsim-ctl machines` lists the entries.
The database is a pinned copy inside the program (`machsim-core/data/machine-database/`, its commit, date and one SHA-256
per file in `SOURCE.toml`), so it works offline; the stream's `Catalog` message and `Hello.machine_facts` carry it to the
app. Every value of the machine is shown with its origin: `vendor` (source id, title, URL and the place in it), `own` (the
database maintainer's own measurement), `assumed` (a named constant of ours) or `unstated` (the entry leaves it out).

**The pin.** Commit `71ac7d9271668c22aa1d69803ef8005d5c2b6791` (2026-12-17, tagged `v1`; the schema grew without a
new number, so the reader follows the pinned `SCHEMA.md` and `check.py`): 53 entries, 34 described (21 `cnc`, 13 `laser`) and
19 placeholders, 45 machines after the variants are expanded, 42 of them with a work area. Controllers of the described
entries: `grbl` 26, `grblhal` 3, `redline` 3, `buildbotics` 1, `carbide-motion` 1. The reader accepts `[cnc] table` (the
clamping surface, `{ v = [X, Y], src, at }`); the Volksfräse VF1 states it (800 x 1200 mm, `own`).

**Placeholders.** An entry with `status = "placeholder"` and a `note` is known to exist but is not described yet (it may
lack `controller` and `work_area`). It is listed (`machsim-ctl machines`: `db:<id> <kind> - known, not yet described`; a
`Catalog` item with `placeholder` true, `runnable` false and `why_not` "Known, not yet described: <note>") and never run:
`db:<id>` fails with `db:<id> is known but not yet described in the machine database: <note>`. Its facts are only the rows
it states, nothing assumed.

**Variants.** `[[variants]]` describe interchangeable parts (laser modules, an axis extension) on axes. A machine is one
variant per axis, named `db:<entry>--<variant>--<variant>` (axes in file order); `db:<entry>` is the default combination (the
first variant of every axis), and `Hello.config.machine`, a saved job and a saved setup carry the full name. A combination
is the entry with the chosen variants' values laid over it; a key two chosen variants state differently is unknown for that
combination (the entry's own value is dropped too) and is treated like a value the entry does not state: the assumed
constant where the mapping has one, otherwise `unstated`, and `[settings]` numbers left unknown send no line of their own.
A combination without a work area is listed and not runnable (`db:<name>: the work area of this combination is not known
(the variants <a> and <b> state different ones)`). A name that chooses wrongly fails with one line: `db:<name>: <entry> has no
variant `<v>` on axis `<axis>` (<id>, <id>, ...)`, or `db:<name>: <entry> has <n> variant axes (<axis>, <axis>); name one
variant of each` (`has 0 variant axes` for an entry without variants).

| What | From the entry | Otherwise (assumed, constant) |
|---|---|---|
| Kind, controller | `machine.kind`, `machine.controller` (any lower-case name) | required (a placeholder may lack the controller) |
| X, Y travel | `0..work_area` | required (a combination may lack it: not runnable) |
| Z travel | mill: `-z_travel..0` | `-50..0` mm (`LASER_Z_TRAVEL`, `MILL_Z_TRAVEL`) |
| Steps per mm | `[settings]` `$100`..`$102` | 250 (`STEPS_PER_MM`) |
| Max rate X, Y | `[settings]` `$110`/`$111`, else `max_speed` | 3000 mm/min (`MAX_RATE_XY`) |
| Max rate Z | `[settings]` `$112` | 1000 mm/min (`MAX_RATE_Z`) |
| Acceleration X, Y / Z | `[settings]` `$120`/`$121` / `$122` | 500 / 200 mm/s² (`ACCELERATION_XY`, `ACCELERATION_Z`) |
| Tool changer, setter, plate | `[tool_change]` is read, not applied | manual, 0 s (`CHANGER`); none (`NO_SETTER`, `NO_PLATE`) |
| Table, mill | `cnc.table` (X, Y) | travel + 2 x 20 mm (`TABLE_MARGIN`) |
| Table offset | never stated | centred: `(table - travel) / 2` (`TABLE_CENTRED`) |
| Table top, mill | never stated | `travel_min` of Z, the lowest Z the axis reaches (`TABLE_TOP_AT_TRAVEL_MIN`) |
| Table, laser | never stated | the bed: travel + 2 x 20 mm, centred, no top (`TABLE_MARGIN`, `TABLE_CENTRED`) |
| Limit switches, spindle, laser, connection | shown as stated | "not stated" |

The origin of a number taken from `[settings]` is the entry's source for that setting (`own` for the maintainer's records).
The travel starts at X 0, Y 0 with Z top 0; the firmware's own coordinates after homing are not modelled. Acceleration
and steps per mm are simulation defaults, not safety limits.

**Setup lines.** A live grblHAL run gets `$100 $101 $102 $110 $111 $112 $120 $121 $122 $130 $131 $132` from the mapping
with three decimals (`$110=25000.000`), the entry's own `[settings]` in the place of the line with the same number (own
settings beyond the twelve follow in number order), before every other setup line: `machsim-server` at `Start` before
`$341=0`, `machsim-ctl run` before the scenario's settings. A line the firmware rejects stops the run with
`db:<id>: the firmware rejected `<line>`: error:<n>`. A recorded run uses the travel only.

**Controllers.** `grblhal` entries run on the grblHAL simulator, every other controller runs on it as a stand-in (spec mr92
Frage khc7 A): `grbl` entries as the GRBL-family stand-in (the line protocol and the `$` numbers are the same), any other name
(`redline`, `buildbotics`, `carbide-motion`, ...) with the same twelve derived lines and the stand-in line `<Name>, simulated
with grblHAL (no simulator for <name>)` (`Redline CNC controller`, `Buildbotics`, `Carbide 3D controller`, the name itself for
one `SCHEMA.md` does not list). `machsim-ctl run` refuses another controller with
`db:<id> runs on grblhal (controller <name>), not <name>`; `machsim-server` runs the entry on any controller (spec
s9ke, Frage z7h6 answered A): the twelve setup lines go to grblHAL only, another controller runs it as it runs a machine file. A laser entry is a laser machine (spec qrdr
part B): `optical_power_w`, `s_max` and `air_assist` come from the entry (`vendor`) or are the assumed constants
`LASER_POWER_W` (10 W), `LASER_S_MAX` (1000) and `LASER_AIR_ASSIST` (no); the travel and the Z of `LASER_Z_TRAVEL` as above;
and `$32=1`, `$30`, `$31=0` follow the twelve lines.

**The table** (spec mr92 part B) of a catalog machine is the machine file's `[table]` with these values: the facts rows `table`
(`800 × 1200 mm`, `own` with its place, or `assumed` `TABLE_MARGIN`), `table_offset` (`120, 145 mm`, `assumed`) and, for a mill,
`table_top_z` (`-145 mm`, `assumed`). The stock lies on it, and the view draws it, as for a machine file.

**The stream (format 14, `MachineInfo.table` and the warning codes `tool_in_table`, `stock_in_table` from part B; the `Catalog` items as format 13 introduced them).** `Catalog.entries` has one item per machine and per placeholder (64 at the pin), sorted by `db:`
name: `placeholder`, `note`, `base` (`db:<entry>` of a combination, else null), `variants` (the chosen `{ axis, id, name,
index }` in axis order; `index` is the variant's place on its axis in the database's file, 0 for the default), `default`
(true for an entry's default combination and for every item that is not a combination); `controller` is text or null,
`work_area` `[x, y]` or null, `stand_in` null for a placeholder.

**Updating the snapshot.** `python3 -I scripts/sync_machine_database.py <commit-or-tag>` (needs the network and `git`)
copies the entries, `SCHEMA.md`, `LICENSE` and the database's `scripts/check.py` and `scripts/machines.py` (which `check.py`
imports), refuses a commit whose entries `check.py` reports, and writes `SOURCE.toml` and
`machsim-core/src/catalog/snapshot.rs`; it prints `snapshot <commit 7> <date>: 53 entries (34 described, 19 placeholders), 45
machines (42 runnable)`. `python3 -I scripts/check_catalog.py` (offline, run in CI) checks the files against `SOURCE.toml`,
`snapshot.rs` against the script, and the copied `check.py`, and prints the same line. Update the golden counts of
`machsim-core/tests/all/catalog_mr92.rs` in the same change, and the reader when the database's schema grew.

## Programs (spec s9ke)

`<config>/programs/` holds the files the start screen offers (`Hello.programs`): G-code `*.nc`, `*.ngc`, `*.gcode`, `*.tap`
and recordings `*.events.txt`, `*.events.txt.gz`, sorted, only the folder's own files (not subfolders, no other
extensions); a missing folder is an empty list. `config/programs/` ships `grblhal-3axis.nc`, `laser-square.nc`, `m0-change.nc`,
`plate-at-job.nc` and the recordings `3axis-lines.events.txt.gz` and `3axis-fast-a.events.txt.gz`. An `Open` names a file of
this folder by its name or any file by its absolute path (the socket is the user's own; a network transport would restrict
this to names). `Hello.controllers` says for grblhal, linuxcnc, fluidnc and g2core whether the server finds the program now,
and when not the path searched and the build script.

## Lost steps (spec ds2m, part A)

A machine file can say at what rate or acceleration an axis stalls. The firmware stays the real grblHAL and never learns of
the loss: **lost steps are a property of the machine model, applied by `machsim-core` after the firmware's steps**, measured from
the step stream and deterministic. An axis with neither key behaves byte for byte as before (dump, stream, event handling).
`format_version` of the machine file, the dump (1) and the stream (18) stay. The catalogue machines never have these keys. A
machine file with `max_rate` or `max_accel` and a `--controller` other than `grblhal` is refused by `machsim-ctl` and the
server with one line naming the key and the controller (only grblHAL is measured).

Four optional keys per axis (`[axis.x]`, `[axis.y]`, `[axis.z]`); an axis without `max_rate` and `max_accel` has no model:

- `max_rate`: number above 0, at most 1 000 000 mm/min. The axis stalls above this rate; compare `$110`.
- `max_accel`: number from 1 to 1 000 000 mm/s^2. The axis stalls above this acceleration; compare `$120`.
- `lost_plus`: integer 0 to 100 000 steps, default 128. The steps the head slips back by a stall while the axis moves towards plus.
- `lost_minus`: integer 0 to 100 000 steps, default 64. The same towards minus.

`lost_plus` or `lost_minus` on an axis with neither limit is a loading error, as is any value out of range or of the wrong type
(`<file>:<line>:<column>: <message>` naming the key).

```toml
[axis.x]
steps_per_mm = 250
travel_min = 0
travel_max = 200
start = 100
max_rate = 1030          # mm/min; `$110` is the firmware's own cap
max_accel = 55           # optional, mm/s^2; leave it out for a normal job (see below)
lost_plus = 128          # optional steps, the defaults are 128 and 64
lost_minus = 64
```

**The rule** (Proposal, per axis, on the firmware's steps; integer nanoseconds and 2^-20 steps, so every platform agrees):

- `P(t)` is the axis's step count, linear between two steps; before the first step of a run of steps it is the count before that
  step. A *standstill* is a gap of more than 100 ms between two steps of the axis, or an idle marker between them (so raw and
  rebased events agree); it clears the history.
- *Rate* at a step: `|P(t) - P(t - 20 ms)| / 20 ms`. Where `t - 20 ms` lies before the first step of the current *stretch*
  (the steps of one axis from the first after a standstill or a change of direction), `P` there is the count at that step, so
  a reversal does not charge its first step with the speed of the way out.
- *Acceleration* at a step: with `T = max(20 ms, sqrt(1 / (steps_per_mm * max_accel * 0.02)))`,
  `|P(t) - 2 P(t - T) + P(t - 2T)| / T^2` minus one step of resolution, `1 / (steps_per_mm * T^2)`, never below 0. It looks back
  across a reversal (turning round is acceleration) but not across a standstill.
- Both are evaluated **only at steps**, never on a time grid, so an abrupt stop (a reset in motion, a homing contact, a shut-off
  switch, a hard limit) never counts as a stall: the pulses just end.
- **Lost steps:** at the first step of a stretch at which the rate is above `max_rate` or the acceleration above `max_accel`
  (strictly) the axis stalls once per stretch (cause `rate` when both are above). The head slips against the motion by
  `lost_plus` or `lost_minus` steps, at once.
- **Near limit:** at the first step of a stretch at which a reading is at or above 90 % of its limit, one `near_limit` per
  stretch and cause, also when a stall follows in the same stretch.
- The amounts are unequal on purpose: a round trip stalls once each way and equal amounts cancel. With the defaults a round trip
  leaves -64 steps (-0.256 mm at 250 steps/mm). Only the onset is modelled; a real stepper slips by whole electrical cycles.

**Dump** (`machsim-ctl run --dump`, `machsim-ctl dump`): the keys `commanded` and `lost_steps` after `position`, and in `warnings`,
in run order:

```json
{ "kind": "near_limit", "axis": "x", "time_ns": 15600000, "cause": "rate", "value": 936.0, "limit": 1030.0 }
{ "kind": "lost_steps", "axis": "x", "time_ns": 17200000, "steps": -128, "mm": -0.512, "cause": "rate",
  "value": 1032.0, "limit": 1030.0, "position": { "x": 99.836, "y": 100.0, "z": 0.0 } }
```

`steps` is the signed change of the offset, `mm` is `steps / steps_per_mm`, `cause` is `"rate"` or `"accel"`, `value` and `limit`
are in mm/min or mm/s^2 (0.001), `value` is the reading at the step where the threshold was first crossed (the move may go on to a
higher one), `position` is the head after the jump.

**What the loss changes and what it does not.** "Actual" is the firmware's steps plus the offset.

- Follows the actual position: `position` in the dump and the stream, the 3D view, out-of-travel warnings, stock removal, tool in table.
- Follows the firmware's steps (commanded): `steps`, `commanded`, the firmware's `MPos`, the tap's probe, setter, limit, home and
  shut-off switches and the fault boxes, the position of a fired fault and of a power cut, the homing and probe transitions of the
  core, a laser's dose and sheet box.

After a loss the two differ; that is a known limit until part C (Frage vdq7, not built). The offset stays when a sender's own `0x18`
resets the firmware. It ends when the axis is reported homed (the `H` event with result 1 for that axis: the offset of that axis
becomes 0 and the position jumps back; the stream sends a `Position` then) or the run is reset (`machsim-ctl reset` is a new
run). What is wrong until homing is the travel to the switch (by the offset), the switch time and a probe contact.

**A five-level example** (`tests/fixtures/lost-steps-config/machines/model-accel.toml`, `max_rate = 1000`, `max_accel = 40`;
program `tests/fixtures/lost-steps-levels.nc`: `$110` and `$120` per level, `G1 X50`, `G4 P0.2`, `G1 X0`, `G4 P0.2`; the dwell
is needed because the firmware takes a `$` line only when idle):

| Level (mm/min, mm/s^2) | What the dump shows, per leg |
|---|---|
| 500/20, 625/25, 781/31 | nothing |
| 976/38 | `near_limit` `accel` (36.023), then `near_limit` `rate` (900.496) |
| 1220/47 | `near_limit` `accel` (36.373), `lost_steps` `accel` (40.201; -128 out, +64 back), `near_limit` `rate` (900.255) |

Ten warnings in all; the run ends with `lost_steps.x` -64 and `position.x` 0.256 mm below the commanded mark.

### What the rule cannot see

- Ramps shorter than 2T read too low (a 20 ms ramp at F600 A500: 0.89 of the set value). A stretch shorter than 20 ms reads too
  low a rate. Steps more than 100 ms apart are a stretch each, so a speed below `600 / steps_per_mm` mm/min (120 at 5 steps/mm,
  2.4 at 250) is never judged.
- **grblHAL itself exceeds `$120`** on corners, reversals, arcs and jogs joined without a stop, up to about 2 times (spikes of the
  firmware, not reading errors). A `max_accel` just above `$120` therefore loses steps in a normal job (`laser-power-grid` with
  `$120 = 10`: 8 stalls at `max_accel = 12`, none at 20). For normal jobs leave `max_accel` out or set it well above twice `$120`.
- **Curvyo's pattern** (30 `$J=` legs in one go) is such a case: 1.3 to 1.4 times the set acceleration at 31 to 47 mm/s^2. With
  `max_accel = 40` steps are lost at 781/31 already (41.4). Choose `max_accel` from the peaks measured on the pattern (43.2 at level
  3, 51.4 at level 4, 55.2 or more at the first loss of level 5: 55 works), or use `max_rate` alone as `model.toml` does. Its limit
  should lie above the last good level and at most that level / 0.9, so that the level before the loss warns.
- Position lost by an abrupt stop is not modelled, although the firmware says "Position has likely been lost": `lost_steps` 0
  after such an alarm is no proof that the mark still fits.
- FluidNC, g2core and LinuxCNC are not established (arcs, hold, homing, reset, steps per mm other than 250) and are refused.

## Known limits

- The machine file does not set the firmware: `steps_per_mm` must match the controller's `$100..$102` (sent by the
  sender or `--setup`), and a mismatch is not detected.
- Only 3-axis Cartesian machines. Material properties (hardness, feeds) and tool wear are not modelled.
- The probe touches at the tool axis over a flat pad (not at the edge of the tool's diameter, not the stock itself);
  there is one probe input for setter and plate together; a live run cannot change setter, plate or gauge lengths;
  LinuxCNC and FluidNC have no probe input yet (ADR neer).
- A macro changer (spec zr2q part B) is a hand-written file the firmware runs: the drop and pick are drawn in the 3D scene only
  as the firmware's `T` says (a slot empties with the `T` that brings its tool to the spindle), the probe model measures with the tool
  that leaves (the macro's `M61` comes after its probe), and the `L` events of a change carry the macro's own line numbers.
- grblHAL's core tool change (`$341` 1 to 3) is the firmware's own and has no magazine: `$341=3` (touch-off at the setter) is
  supported (spec zr2q part A-i, see "Tool changes" in the testing guide); `$341` 1 and 2 need a sender that probes with `$TPW`
  (a test sender over TCP drives them, spec zr2q part A-iii, "Modes 1 and 2 step by step") and are refused for a program of
  `machsim-ctl run --gcode` and the server's Start; a machine file with a magazine and no macro refuses all three.
