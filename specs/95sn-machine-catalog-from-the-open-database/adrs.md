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

## Cross-spec note (2026-12-14)

Architect, after reading 95sn (#70), [s9ke](../s9ke-one-start-and-machine-picker/specification.md) (#69),
[qrdr](../qrdr-laser-cutter-support/specification.md) (#71) and [controller coverage](../../docs/research/controller-coverage.md)
against ed3f, hzak and kthx. Proposal; each point reversible in one PR. The other two specs link here.

- **Build order.** (1) 95sn part A (core; no stream change). (2) 95sn part B (`db:` names, setup lines, stream 7: `Catalog`,
  `Hello.machine_facts`); needs 1. (3) s9ke part A (one command, `--exit-on-stdin-eof`; no stream change); needs nothing new and
  may move earlier. (4) s9ke part B (idle server, `Open`, stream 8, the start screen, which is also 95sn part C); needs 2 and hzak
  part D. (5) s9ke part C (switching, the Files button); needs 4. (6) qrdr part A (the `Q` event, decimal S; stream 9, the
  `Spindle` value changes; 2026-12-16: built as stream 11, 9 and 10 went to s9ke and 2vw2 part C). (7) qrdr part B (laser machine, catalog laser rows, `runnable` true); needs 2, and 4 for the picker
  rows. (8) qrdr parts C and D. qrdr part A needs none of the others and may move, then the numbers move with it (next point).
- **Stream `format_version`: next free at merge.** A spec's number is not fixed when it is written: the first part of a spec that
  changes the stream sets `FORMAT_VERSION` to the number on `main` plus one when it merges; later parts of the same spec add to
  that number as long as no other spec's bump merged in between, else they bump again. With the order above: 95sn 7, s9ke 8,
  qrdr 9 (2026-12-16: qrdr took 11). Criteria that name a version ("a format 6 `Hello` fails") mean "the previous number". Rule also in
  [specs/README.md](../README.md).
- **Machine names: one string.** A machine is named by a string everywhere: a machine file's stem or `db:<id>`. This holds for
  `--machine`, `Configure.machine`, the job file's `machine` key, s9ke's `Open.machine` (no `{ file }` / `{ catalog }` objects),
  `Hello.config.machine` and s9ke's `recent.toml`. A name starting with `db:` is never looked up in `machines/`.
- **Who owns which key.** Machine file (`machines/<name>.toml`, `format_version` 1): ed3f and n030 own the existing keys; qrdr
  adds `kind` (`"mill"` default, `"laser"`) and `[laser]`; nobody adds `controller`, `vendor` or sources (the controller is
  chosen per run: `--controller`, s9ke `Open`). Material file: qrdr adds `[laser]`. Job file: hzak; 95sn widens `machine` to
  `db:<id>`. The database entry is never written back (Frage xfdn). Catalog `kind = "cnc"` maps to machine kind `mill`.
- **Catalog API (what the picker uses).** Only the stream: `Catalog { snapshot { commit, date }, entries }` once per connection
  after the first `Hello` and its `Program` lines, also on an idle server; each entry `id` (`db:<id>`), `name`, `vendor`,
  `kind`, `controller`, `stand_in`, `work_area`, `sources`, `runnable`, `why_not`, `facts`. Origins `vendor`, `own`, `assumed`,
  `unstated`; the app's tags are s9ke's (source id, `assumed`, "-", `file` for a machine file). The snapshot is compiled in, so
  there is no "catalog missing" state and no `Catalog.error`. `Hello.machine_facts` stays for the opened machine (clients other
  than the app). The app never reads the snapshot itself.
- **A laser entry, end to end.** Snapshot entry with `kind = "laser"` → 95sn mapping (travel, `LASER_Z_TRAVEL` focus axis,
  steps, speeds) plus qrdr's rows (`optical_power_w` → `power_w`, `s_max`, `air_assist`, or `LASER_POWER_W`, `LASER_S_MAX`,
  `LASER_AIR_ASSIST` as `assumed`) → `MachineConfig` with kind `laser` and `[laser]` → `Catalog` entry `runnable` false and
  `why_not` 95sn's laser text until qrdr part B, then true and null → s9ke's picker enables the row from `runnable` alone (no app
  change at qrdr) → `Open`/`Configure`/`--machine` with `db:<id>` → setup lines → qrdr's laser model, dose map and power meter.
- **Setup line order (grblHAL).** 95sn's twelve derived lines with the entry's `[settings]` in their place, then qrdr's `$32=1`,
  `$30=<s_max>`, `$31=0` for a laser, then today's lines in today's order (kthx: scenario settings, the job's start lines;
  hzak: `$341=0`, `M61`, `G10 L2`), then `--setup`. Later lines win. Other controllers get none of the `$` lines.
- **Fragen.** No duplicates; three pairs touch: s9ke z7h6 (other controllers for a machine) decides 95sn's controller refusal;
  research dhmw (real GRBL 1.1 on an AVR emulator) only replaces the stand-in that 95sn and s9ke label "grblHAL (for GRBL)";
  95sn ge7s (schema 2) and research hgr9 (asking closed-controller vendors) are independent.

Dated notes (2026-12-15, lead proposal after the tester and review findings; reversible in one PR):

- **Steps and acceleration rows follow `[settings]`.** The mapping table says steps per mm and acceleration are `assumed` on all 23
  snapshot entries, which stays true. For a future entry that states `$100` to `$102` or `$120` to `$122`, the setup line already
  carried the vendor's number, so the machine model (steps per mm) and the facts rows (`steps_per_mm`, `acceleration_xy`,
  `acceleration_z`) now use it too and show origin `vendor` or `own` with its source; the constants apply only to an axis the entry
  leaves out. Axes that differ are shown as `x 800, y 250 steps/mm`. A row never shows our value as the vendor's or the reverse.
- **The sync pins a lineage.** `scripts/sync_machine_database.py` refuses a branch name and a commit that does not descend from the
  pinned one (`--accept-history-change` overrides, after the difference was looked at), warns about a repository other than the
  canonical one, and `check_catalog.py` rejects a `SOURCE.toml` that names another repository. `docs.yml` runs `check_catalog.py`
  too, because `ci.yml` skips Markdown-only pull requests and `SCHEMA.md` is a hash-pinned file.
- **A rejected database line reads the same in both programs.** `machsim-server` words a firmware rejection of a line of the
  entry as `db:<id>: the firmware rejected `<line>`: <reply>`, like `machsim-ctl run`; a line the job states again keeps the plain text.

