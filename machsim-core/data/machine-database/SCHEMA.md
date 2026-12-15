# Entry format, `schema = 1`

One TOML file per machine: `data/machines/<id>.toml`. `<id>` matches `[a-z0-9-]{3,48}` and equals the
file name without `.toml`. Lengths are millimetres, speeds millimetres per minute, rotation in rpm.

```toml
schema = 1
id     = "acme-l10"
name   = "Acme L10 10 W"
vendor = "Acme"

[[sources]]
id    = "manual"
title = "Acme L10 user manual, rev. 2"
url   = "https://example.com/l10-manual.pdf"

[machine]
kind       = { v = "laser", src = "manual", at = "p. 3" }   # laser | cnc
controller = { v = "grbl",  src = "manual", at = "p. 3" }   # grbl | grblhal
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
- `[machine]` with `kind`, `controller` and `work_area` is required. `[laser]` only for a laser,
  `[cnc]` only for a mill.
- Every other value is `{ v, src, at }`: `src` names a source id, `at` says where in it (page, section).
- A value the vendor does not state is left out, never guessed.
- An unknown table or key is an error: the format grows only by raising `schema`.
- Values are copied from the vendor's own public manuals, datasheets or product pages. A manual the vendor
  wrote that is re-hosted on a manual archive (manualslib, manuals.plus) counts; cite the archive URL and say
  whose manual it is in the source title. The manual files themselves are never added to this repository.
- A LightBurn device profile (`.lbdev`, `.lbzip`) the machine vendor publishes counts as a vendor source; cite
  its download URL. `scripts/lightburn.py import` takes only controller, work area, connection type, baud rate
  and S value scale from it. A profile you made for your own machine counts as `own`. The device files that
  ship inside LightBurn, Fusion or other programs are never read or copied, and profile files are never added
  to this repository. Values from other open projects may be used to find a source, never as the source.
