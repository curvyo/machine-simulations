# Plan: machine catalog, parts A and B (95sn, issue #70)

Branch `issue-70ab-machine-catalog`. Parts A and B only (criteria 1 to 20). Part C is built inside s9ke's start screen
(issue #69) and is not touched here; there is no UI in this plan, so the review texts are saved text outputs
(`machsim-ctl machines`, one `Catalog` entry, a live grblHAL dump) instead of screenshots.

## Affected crates and files

- `machsim-core`: new `catalog` module (`entry`, `read`, `map`, `facts`, `wire`, generated `snapshot`), data folder
  `data/machine-database/` with `SOURCE.toml`, `stream` format 7 (`Catalog`, `Hello.machine_facts`), `HelloConfig`.
- `machsim-server`: `db:` names in `setup`, the `Catalog` message after `Hello` and `Program`, the twelve setup lines at
  `Start` before every other line, the controller refusal.
- `machsim-ctl`: `machines`, `db:` names in `run`, the scenario and job paths, the lines sent first, the rejection text.
- `scripts/sync_machine_database.py`, `scripts/check_catalog.py`, `.github/workflows/ci.yml` (one step), docs.

## Tasks

- [x] A1 Vendored snapshot, `SOURCE.toml`, sync script, `snapshot.rs` (criteria 1, 11).
- [x] A2 `check_catalog.py` and its CI step (criterion 10).
- [x] A3 Schema 1 reader with 27 error fixtures, `full-cnc.toml`, `full-laser.toml` (criteria 6, 7).
- [x] A4 Mapping with origins, assumed constants, facts rows (criteria 2 to 5).
- [x] A5 Setup lines (criterion 8) and determinism (criterion 9).
- [x] B1 Stream format 7 messages and round trips (criterion 20).
- [x] B2 `db:` names in `machsim-server` for `--machine`, `Configure`, jobs, `Hello`, `Catalog` (criteria 12, 13, 14).
- [x] B3 Setup lines at `Start` and in `machsim-ctl run`, rejected line text (criteria 15, 16, 17).
- [x] B4 Refusals: laser, unknown id, controller (criterion 18).
- [x] B5 `machsim-ctl machines` (criterion 19).
- [x] B6 Docs (`config-formats.md`, README), spec status, gate, text outputs.

## Deviations (Proposals)

- `Catalog::message` is built per connection from the compiled-in snapshot (cheap); the "once per connection" rule holds.
- Facts rows: one row per value; `tool_change_*` rows only when the entry has `[tool_change]`; keys named in `facts.rs`.
- A mill without `z_travel` (allowed by the schema, none in the snapshot) gets the assumed `MILL_Z_TRAVEL` of 50 mm.
- The sync script has `--repository` and `--root` (default: the GitHub URL and this checkout) so the refusal path is
  testable offline; `check_catalog.py` has `--root` for the same reason.
- Own `[settings]` beyond the twelve derived lines follow them in number order, three decimals.
- Size impact: `catalog::snapshot::ENTRIES` embeds the 23 entry files with `include_str!`, 25 665 bytes of text (`du -sb
  machsim-core/data/machine-database/data/machines`), about 25 KB in every binary and in the wasm32 build of `machsim-core`
  once `Catalog::load` is referenced; the parsed entries add heap at run time only. It grows with every sync by the size of the
  new entries. `docs.yml` mentions a `wasm-size.yml` that does not exist in `.github/workflows`, so there is no CI baseline yet.
- `machsim-server/src/setup.rs` is 502 lines after the `db:` arm moved to `setup_db.rs` (was 471 before this branch); the
  next machine-resolution arm goes into its own module too. `Facts::rows` is split into `travel_rows`, `motion_rows`,
  `equipment_rows`, `kind_rows`, `connection_rows`.
- The entry's physical values are `Mm` and `FeedRate` (work area, `max_speed`, `z_travel`, the sensor). `spindle_rpm` stays
  `f64`: the schema allows fractions (`24000.5` in `full-cnc.toml`) and `Rpm` counts whole revolutions. `[settings]` stay `f64`:
  their unit depends on the number.
