# Configuration file formats

The machine, its tools and the material are TOML files (spec
[ed3f](../specs/ed3f-configuration-files-and-tool-changer/specification.md), ADR
[whf1](adr/whf1-machine-config-and-stock-model.md)). `machsim-server` reads them from a configuration folder
(`--config <dir>`, default `config/` in the working directory) with three subfolders:

```text
config/
  machines/<name>.toml     --machine <name>
  tools/<name>.toml        --tools <name>
  materials/<name>.toml    --material <name>
```

A name is the file stem. Without a flag the built-in value applies: the machine `generic-3axis` (X 0..300, Y 0..200,
Z -100..0 mm, 250 steps/mm, manual changer without a wait), no tool library (every tool number is a flat 6 mm end
mill) and the default stock (X 0..100, Y 0..60, 20 mm thick, cells of 0.15 mm, issue 33). The flags `--stock`, `--cell`,
`--tool` and `--no-stock` still work and win over the files: flags, then files, then built-ins.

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
| `axis.z` | table | required | The Z axis. |
| `steps_per_mm` | number | above 0, at most 100 000 | Motor steps per mm. Must match the firmware's `$100..$102`; a mismatch is not detected. |
| `travel_min` | number | -100 000 to 100 000 mm | Lowest position of the axis. |
| `travel_max` | number | -100 000 to 100 000 mm, above `travel_min` | Highest position of the axis. |
| `changer` | table | optional | The tool changer (`[changer]`); without it: manual, no wait. |
| `kind` | string | `"manual"` (default), `"magazine"` | How tools are changed. |
| `change_time_s` | number | 0 to 600 s; default 0 for manual, required for magazine | How long the machine stands still per tool change (simulated time). |
| `rack_x` | number | -100 000 to 100 000 mm; magazine only, required | X of slot 1 in the view. |
| `rack_y` | number | -100 000 to 100 000 mm; magazine only, required | Y of every slot. |
| `rack_z` | number | -100 000 to 100 000 mm; magazine only, required | Z of every slot. |
| `pitch` | number | above 0, at most 10 000 mm; magazine only, required | Distance between two slots: slot n is drawn at `rack_x + (n - 1) * pitch`. |
| `tool_setter` | table | optional | A fixed tool setter (`[tool_setter]`): a round pad on the table (spec n030). |
| `touch_plate` | table | optional | A touch plate lying on the stock (`[touch_plate]`). |
| `changer.slot` | array of tables | at least one for a magazine | One `[[changer.slot]]` per slot. |
| `slot` | integer | 1 to 99, each once | Slot number. |
| `tool` | integer | 1 to 99 | Tool in the slot. A tool the loaded library lacks is a warning (`unknown_slot_tool`), not an error. |
| `x`, `y` | number | -100 000 to 100 000 mm | Centre of the setter's pad or of the plate (machine coordinates), in `[tool_setter]` and `[touch_plate]`. |
| `diameter` | number | above 0, at most 100 mm | Diameter of the setter's pad (`[tool_setter]`, required). |
| `top_z` | number | -100 000 to 100 000 mm | Machine Z of the setter pad's top (`[tool_setter]`, required). |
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

A tool change: when the firmware reports `T <n>` (grblHAL `M6`, `$341=0`, the sender's `~`) at time t, the machine
stands still until t + `change_time_s`; every later event of the run comes that much later. The new tool cuts from
the end of the wait. A magazine machine marks the slot of the new tool; a tool in no slot is changed by hand with a
warning (`not_in_magazine`).

## Tool library (`tools/<name>.toml`)

| Key | Type | Range | Meaning |
|---|---|---|---|
| `format_version` | integer | 1 | File format. |
| `name` | string | | The library's name. |
| `tool` | array of tables | at least one | One `[[tool]]` per tool. |
| `number` | integer | 1 to 99, each once | The tool number of `T<n>`. |
| `name` | string | | The tool's name in the tool table panel. |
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

## Material (`materials/<name>.toml`)

| Key | Type | Range | Meaning |
|---|---|---|---|
| `format_version` | integer | 1 | File format. |
| `name` | string | | The material's name. |
| `color` | string | `#rrggbb` | Colour of the stock in the view. |
| `stock` | table | required | The blank (`[stock]`), in machine coordinates, its top at `top_z` (default Z 0). |
| `x0` | number | -100 000 to 100 000 mm | Lowest X. |
| `y0` | number | -100 000 to 100 000 mm | Lowest Y. |
| `x1` | number | -100 000 to 100 000 mm, above `x0` | Highest X. |
| `y1` | number | -100 000 to 100 000 mm, above `y0` | Highest Y. |
| `thickness` | number | above 0, at most 1 000 mm | The bottom is at minus this. |
| `cell` | number | 0.05 to 5 mm, at most 4 000 000 cells | Cell size of the stock's heightmap. |
| `top_z` | number | -100 000 to 100 000 mm, optional, default 0 | Machine Z of the stock's top; the bottom is `thickness` below it (spec n030). |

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

## Known limits

- The machine file does not set the firmware: `steps_per_mm` must match the controller's `$100..$102` (sent by the
  sender or `--setup`), and a mismatch is not detected.
- Only 3-axis Cartesian machines. Material properties (hardness, feeds) and tool wear are not modelled.
- The probe touches at the tool axis over a flat pad (not at the edge of the tool's diameter, not the stock itself);
  there is one probe input for setter and plate together; a live run cannot change setter, plate or gauge lengths;
  LinuxCNC and FluidNC have no probe input yet (ADR neer); grblHAL's automatic tool-change modes `$341=1..3` need
  homing and are not supported.
