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
| `changer.slot` | array of tables | at least one for a magazine | One `[[changer.slot]]` per slot. |
| `slot` | integer | 1 to 99, each once | Slot number. |
| `tool` | integer | 1 to 99 | Tool in the slot. A tool the loaded library lacks is a warning (`unknown_slot_tool`), not an error. |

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
| `stock` | table | required | The blank (`[stock]`), in machine coordinates, its top at Z 0. |
| `x0` | number | -100 000 to 100 000 mm | Lowest X. |
| `y0` | number | -100 000 to 100 000 mm | Lowest Y. |
| `x1` | number | -100 000 to 100 000 mm, above `x0` | Highest X. |
| `y1` | number | -100 000 to 100 000 mm, above `y0` | Highest Y. |
| `thickness` | number | above 0, at most 1 000 mm | The bottom is at minus this. |
| `cell` | number | 0.05 to 5 mm, at most 4 000 000 cells | Cell size of the stock's heightmap. |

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

## Known limits

- The machine file does not set the firmware: `steps_per_mm` must match the controller's `$100..$102` (sent by the
  sender or `--setup`), and a mismatch is not detected.
- Only 3-axis Cartesian machines. Material properties (hardness, feeds), tool wear and tool length offsets are not
  modelled.
