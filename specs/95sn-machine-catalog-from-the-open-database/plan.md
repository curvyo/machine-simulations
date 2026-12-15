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
- [ ] B1 Stream format 7 messages and round trips (criterion 20).
- [ ] B2 `db:` names in `machsim-server` for `--machine`, `Configure`, jobs, `Hello`, `Catalog` (criteria 12, 13, 14).
- [ ] B3 Setup lines at `Start` and in `machsim-ctl run`, rejected line text (criteria 15, 16, 17).
- [ ] B4 Refusals: laser, unknown id, controller (criterion 18).
- [ ] B5 `machsim-ctl machines` (criterion 19).
- [ ] B6 Docs (`config-formats.md`, README), spec status, gate, text outputs.

## Deviations (Proposals)

- `Catalog::message` is built per connection from the compiled-in snapshot (cheap); the "once per connection" rule holds.
- Facts rows: one row per value; `tool_change_*` rows only when the entry has `[tool_change]`; keys named in `facts.rs`.
- A mill without `z_travel` (allowed by the schema, none in the snapshot) gets the assumed `MILL_Z_TRAVEL` of 50 mm.
- The sync script has `--repository` and `--root` (default: the GitHub URL and this checkout) so the refusal path is
  testable offline; `check_catalog.py` has `--root` for the same reason.
- Own `[settings]` beyond the twelve derived lines follow them in number order, three decimals.
