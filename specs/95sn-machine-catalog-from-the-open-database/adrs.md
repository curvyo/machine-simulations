# ADRs for "Machine catalog from the open machine database"

- [9vs7](../../docs/adr/9vs7-machine-catalog-from-the-open-machine-database.md): new. A vendored snapshot of
  curvyo/machine-database (copied by `scripts/sync_machine_database.py`, the source commit and file hashes in `SOURCE.toml`),
  embedded at compile time, checked offline in CI; submodule, run-time download and Curvyo's reader rejected. Proposed; this spec
  builds it.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): a database entry becomes the same `MachineConfig` a machine file
  gives (Cartesian 3-axis, manual changer by default); the machine file format is unchanged (`format_version` stays 1). Proposed.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): reader, mapping, assumed values, setup lines and the stream messages are
  pure code in `machsim-core` (`catalog` module); `machsim-server` and `machsim-ctl` resolve `db:` names and send the lines;
  `machsim-app` gets everything through the stream. No new crate. Proposed.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md), [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md):
  the grblHAL simulator stays the one firmware that runs database machines; `grbl` entries use it as the GRBL-family stand-in. No
  firmware is copied; the CC0 data is not firmware. Proposed / Accepted.
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): the entry's lines go through the same "send before a sender can
  connect, stop on a rejected line" path as a scenario's settings, before them. Proposed.
- [p789](../../docs/adr/p789-3d-ui-framework.md): picker and facts panel are `bevy_egui`. Accepted.
- Specs: [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (`ConfigError`, `Configure`, Setup panel),
  [hzak](../hzak-job-setup-in-the-app/specification.md) (job `machine` key, live Start and its setup lines, stream 6),
  [kthx](../kthx-test-harness-scenario-dump-faults/specification.md) (scenario settings, dump), [anjs](../anjs-limit-home-door-estop-inputs/specification.md)
  (switches; `homing` maps to them later).

Dated notes (2026-12-14, architect and product owner, Proposal; each reversible in one PR):

- **Module layout.** `catalog/mod.rs` (the list and lookup by id), `catalog/entry.rs` (schema 1 text to `Entry`, every value with
  its span and source), `catalog/map.rs` (`Entry` to `MachineConfig`, facts and setup lines, the assumed constants beside it),
  `catalog/snapshot.rs` (generated, not edited). An `Origin` enum (`Vendor`, `Own`, `Assumed`, `Unstated`) and a `Sourced<T>`
  value; no trait, since there is one source of machines besides the files and they meet only in `MachineConfig`.
- **Strict reader, no partial entries.** `SCHEMA.md` makes unknown keys errors; the snapshot is checked at sync time and in CI, so
  the program never meets a bad entry at run time and needs no "skip and warn" path. A schema 2 database blocks the next update, not
  the program.
- **Embedded, not read from a folder.** `include_str!` keeps `machsim-core` free of run-time I/O and makes `db:` names work from
  any working directory; the cost is a rebuild to update, which a pinned snapshot needs anyway.
- **Assumed values are ours and visible.** One constant per value, named in the facts row, documented in `docs/config-formats.md`.
  250 steps/mm matches the grblHAL simulator's default and `generic-3axis`, so the derived `$100..$102` and the machine model agree
  (this removes the ed3f known limit "a mismatch is not detected" for database machines). Acceleration 500 / 200 mm/s² instead of
  grblHAL's 10 mm/s²: at 10 an AltMill would need about 40 s to reach 25000 mm/min, which no real machine needs. These are simulation
  defaults, not safety limits (the database's disclaimer applies).
- **Travel origin.** X 0..width, Y 0..depth, Z -travel..0, as the shipped `hobby-router` and `generic-3axis`. The firmware's own
  coordinates after homing (often negative) are not modelled until spec anjs; that is also why `[tool_change] sensor` is not applied.
- **Setup lines before all others.** The machine is the base; a scenario, a job and `--setup` refine it, so later lines win, the
  same precedence as flags over job over files.
- **`Catalog` as its own message, once per connection.** `Hello` is resent on every `Configure`; with a growing database the list
  would be resent each time. The snapshot cannot change while the server runs, so once is enough.
- **Lasers refused, not half-run.** A laser run as a mill would cut a height map with an end mill; issue #71 brings the laser model
  and then lifts the refusal and maps `s_max` to `$30` and `$32=1`.
