# Entry format, `schema = 1`

One TOML file per machine: `data/machines/<id>.toml`. `<id>` matches `[a-z0-9-]{3,48}` and equals the
file name without `.toml`. Lengths are millimetres, speeds millimetres per minute, rotation in rpm.

```toml
schema = 1
id     = "acme-l10"
name   = "Acme L10 10 W"
vendor = "Acme"
# status = "placeholder"                                    # optional, see below
# note   = "No vendor document gives the work area."        # why it is a placeholder; required for one

[[sources]]
id    = "manual"
title = "Acme L10 user manual, rev. 2"
url   = "https://example.com/l10-manual.pdf"

[machine]
kind       = { v = "laser", src = "manual", at = "p. 3" }   # laser | cnc
controller = { v = "grbl",  src = "manual", at = "p. 3" }   # see Controllers
work_area  = { v = [400, 400], src = "manual", at = "p. 3" } # X, Y
max_speed  = { v = 10000, src = "manual", at = "p. 3" }      # fastest travel the vendor states
homing     = { v = true, src = "manual", at = "p. 12" }      # limit switches fitted

[laser]                                                       # kind = "laser" only
optical_power_w = { v = 10, src = "manual", at = "p. 3" }
wavelength_nm   = { v = 455, src = "manual", at = "p. 3" }
s_max           = { v = 1000, src = "manual", at = "p. 20" } # `$30`
air_assist      = { v = true, src = "manual", at = "p. 3" }

[cnc]                                                         # kind = "cnc" only
z_travel    = { v = 45, src = "manual", at = "p. 5" }
spindle_rpm = { v = [0, 10000], src = "manual", at = "p. 6" }
table       = { v = [360, 240], src = "manual", at = "p. 5" } # clamping surface X, Y; often larger than work_area

[connection]                                                  # optional hint, never a setting
transport = { v = "usb-serial", src = "manual", at = "p. 8" } # usb-serial | tcp | wifi
baud      = { v = 115200, src = "manual", at = "p. 8" }

[tool_change]                                                 # optional, cnc only (ADR 5r7c fields)
scenario = { v = "sensor", src = "manual", at = "p. 21" }     # manual | sensor | plate | changer
sensor   = { v = [-5, -170, -60], src = "manual", at = "p. 21" } # X, Y, Z of the length sensor, machine coordinates

[settings]                                                    # optional, vendor-recommended `$` values
"$110" = { v = 1500, src = "manual", at = "p. 30" }
```

Rules (checked by `scripts/check.py`; the Curvyo app checks the same and is the authority):

- `schema`, `id`, `name`, `vendor` and at least one `[[sources]]` are required; every source has `id`
  and `title`, and `url` unless its id is `own` (own measurements).
- `[machine]` with `kind`, `controller` and `work_area` is required, except in a placeholder. `[laser]`
  only for a laser, `[cnc]` only for a mill.
- A **placeholder** (`status = "placeholder"`) is a machine we know exists but cannot yet fill from vendor
  documents. It needs `note` (what is missing and why, e.g. "product page blocked, manual gives no work
  area"), at least one source (normally the vendor's product page) and `machine.kind`. Everything it does
  state is sourced like in any other entry. Programs should list a placeholder as "known, not yet described"
  and never drive a machine from it. When the missing values are found, remove `status` and `note`.
- Every other value is `{ v, src, at }`: `src` names a source id, `at` says where in it (page, section).
- A value the vendor does not state is left out, never guessed.
- `machine.work_area` is the travel: how far the tool or the beam moves. `cnc.table` is the clamping surface
  the work is fixed on. Where the travel lies on the table is not part of the format yet.
- An unknown table or key is an error: once release `v1` is tagged, the format grows only by raising `schema`.
- Values are copied from the vendor's own public manuals, datasheets or product pages. A manual the vendor
  wrote that is re-hosted on a manual archive (manualslib, manuals.plus) counts; cite the archive URL and say
  whose manual it is in the source title. The manual files themselves are never added to this repository.
- A LightBurn device profile (`.lbdev`, `.lbzip`) the machine vendor publishes counts as a vendor source; cite
  its download URL. `scripts/lightburn.py import` takes only controller, work area, connection type, baud rate
  and S value scale from it. A profile you made for your own machine counts as `own`. The device files that
  ship inside LightBurn, Fusion or other programs are never read or copied, and profile files are never added
  to this repository. Values from other open projects may be used to find a source, never as the source.

## Variants

One machine often comes with interchangeable parts: laser modules, an axis extension, a bigger bed. Such an entry
describes the parts as `[[variants]]` instead of one file per combination. Each variant belongs to an `axis`
(`module`, `extension`, ...); a buildable machine is one variant per axis. Every variant can state any value of
`[machine]` (except `kind`), `[laser]`, `[cnc]`, `[connection]`, `[tool_change]` and `[settings]`, sourced like
every other value; it is laid over the base entry.

```toml
[machine]                       # base: true unless a chosen variant says otherwise
kind       = { v = "laser", src = "support", at = "Main Features" }
controller = { v = "grbl",  src = "own", at = "checked 2026-12-14" }
work_area  = { v = [400, 400], src = "support", at = "Engraving Area" }

[[variants]]
axis = "module"
id   = "lu2-10a"
name = "LU2-10A, 10 W"
laser.optical_power_w = { v = 10, src = "support", at = "LU2-10A Optical Power" }

[[variants]]
axis = "module"
id   = "lu3-20a"
name = "LU3-20A, 20 W"
machine.work_area     = { v = [400, 380], src = "support", at = "Engraving Area (LU3-20A)" }
laser.optical_power_w = { v = 20, src = "support", at = "LU3-20A Optical Power" }

[[variants]]
axis = "extension"
id   = "none"
name = "no extension"

[[variants]]
axis = "extension"
id   = "y-850"
name = "Y extension kit"
machine.work_area = { v = [400, 850], src = "own", at = "measured 2026-12-14" }
```

- `axis` and `id` are lower case `a-z 0-9 -`; `id` is unique in the entry; `name` is shown to people.
- Every axis lists at least two variants, the plain one included (`no extension`).
- The first variant of an axis is its default: the one a tool preselects (usually what ships in the box).
- A combination's id is `<entry id>--<variant id>--<variant id>` (axes in file order); its name is
  `<name> (<variant name>, <variant name>)`. `scripts/machines.py` expands them.
- A variant states only what it changes; the usual value belongs in the base. In the example, LU2-10A without
  extension is 400 × 400 (base), LU3-20A without extension 400 × 380, LU2-10A with the kit 400 × 850.
- When two chosen variants state different values for the same key, that key is unknown for the combination:
  nothing is guessed (LU3-20A with the kit above has no work area until a source gives it). A complete entry gives every
  combination a controller and at least one combination a work area. A combination without a known work area is
  shown as "not known" and is not exported to LightBurn.
- LightBurn export writes one device per combination.

## Controllers

`machine.controller` names what runs the machine: lower case `a-z 0-9 -`. Use one of these when it fits,
and add a new name to this list in the same pull request when none does:

| value | controller |
|---|---|
| `grbl` | Grbl 1.1 and its direct ports (Grbl-ESP32 laser builds, vendor forks that speak the Grbl protocol) |
| `grblhal` | grblHAL |
| `fluidnc` | FluidNC |
| `linuxcnc` | LinuxCNC |
| `mach3`, `mach4` | Mach3, Mach4 (motion controller named in the entry's sources) |
| `masso` | MASSO |
| `redline` | Redline CNC controller (RealTime CNC) |
| `buildbotics` | Buildbotics |
| `carbide-motion` | Carbide 3D controller, only when the vendor does not say it runs Grbl |
| `ruida` | Ruida (DSP laser controllers) |
| `marlin` | Marlin |
| `smoothieware` | Smoothieware |
| `ezcad` | EZCAD / BSL galvo controllers |

Only `grbl` and `grblhal` laser entries export to LightBurn device files (`scripts/lightburn.py`).
