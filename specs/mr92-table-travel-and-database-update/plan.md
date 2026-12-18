# Plan: the current machine database, part A of mr92 (issue #83)

Branch `issue-83a-database-snapshot`. Part A only (criteria 1 to 14); part B (table, travel box, label, warnings, shipped
files, criteria 15 to 27) is not built here. Frage dp1h default: the pin is the database's `main` when this part started,
`e8c992ac867a1e840a3c000cd865a1a6f466b230` (pull request #11 was not merged; VF1 has no `cnc.table`, the reader accepts
the key anyway). Frage khc7 default A.
(2026-12-18, lead: the customer merged pull request #11 during the build, so the pin moved to its commit
`71ac7d9271668c22aa1d69803ef8005d5c2b6791` before the pull request; Frage dp1h is answered A. The VF1 now states
`cnc.table` 800 x 1200.)

## Affected crates and files

- `scripts/`: `sync_machine_database.py` (copies `scripts/machines.py` too, prints the new counts line),
  `check_catalog.py` (same line, hashes the new file); `.github/workflows/ci.yml` and `docs.yml` run it unchanged.
- `machsim-core/data/machine-database/` and `catalog/snapshot.rs`: the new pin (generated).
- `machsim-core::catalog`: `entry` (placeholder, optional controller and work area, variants, `cnc.table`,
  `ControllerName`), `read` (+ `read/variants.rs`: the `[[variants]]` reader, `read/expand.rs`: the combinations),
  `map`/`facts` (unknown values, stand-in line), `wire` (new `CatalogEntry` fields), `mod` (names, listing, message).
- `machsim-core::stream`: `FORMAT_VERSION` 13.
- `machsim-server`, `machsim-ctl`: the `db:` names of combinations and the errors, `machsim-ctl machines`, stand-in line.
- `machsim-app`: start screen rows per entry, a selector per variant axis, placeholder rows, controller filter by name.
- Docs: `docs/config-formats.md`, `README.md`, 95sn's dated note and tests.

## Tasks

- [x] A1 New pin, sync script and `check_catalog.py` (criteria 1 snapshot part, 9).
- [x] A2 Reader: placeholders, any controller name, `cnc.table`, `[[variants]]` with error fixtures (criteria 2, 6, 7).
- [x] A3 Combinations: expansion, names, disagreement rule (criteria 3, 5).
- [x] A4 `db:` names, the four error texts, default combination (criteria 2, 3, 4).
- [x] A5 Mapping: facts of unknown values, VF1's rows and lines, stand-in line of other controllers (criteria 5, 8, 11).
- [x] A6 `machsim-ctl machines` and `Catalog` stream format 13 with round trips (criteria 10, 12).
- [x] A7 Start screen: rows per entry, selectors, placeholders, search, filter (criterion 13).
- [x] A8 Snapshot counts and the dependency/wasm/forbid-unsafe checks (criteria 1, 14).
- [x] A9 Docs, 95sn note and updated 95sn tests, README, screenshots, gate (all).

## Validation

Tests first in `machsim-core/tests/all/catalog_mr92.rs` (fixtures in `tests/fixtures/catalog/`), then server, ctl and app
tests. Default-profile tests use the stand-in firmware; nothing compares what depends on a built firmware.

## Deviations (Proposals, vetoable at the demo)

- `Catalog.entries[].variants[]` carries one more field, `index` (the variant's place on its axis in the database's file,
  0 for the default): the stream is sorted by `db:` name, so without it the app could not show the options in file order
  (ux-notes) and the name errors could not list the variant ids in file order.
- `Hello.config.machine`, a saved job and `machsim-ctl`'s error prefix carry the full combination name for an entry with
  variants (criterion 4), also when the name was given as `db:<entry>`.
- The list row of an entry with variants keeps the default combination's work area; the details (and the footer summary,
  `Ortur Laser Master 3 (LR4-1A, 1.3 W infrared, Y extension kit)`) follow the chosen combination.
- A placeholder that states no controller matches no Controller filter (a machine file still matches any), so the filter
  answers "which machines have this controller"; the Kind counts and the header count follow the filtered rows; the filter lists the names of
  the described entries (grbl 26, grblhal 3, redline 3, buildbotics 1, carbide-motion 1, in that order).
- A combination without a work area (and a placeholder) shows only the rows the database states (no assumed rows); the
  details show "Work area -" in the disabled colour.
- Every controller name that is neither `grbl` nor `grblhal` gets the khc7 stand-in line, also `fluidnc` and `linuxcnc`
  although this repository has simulators of those names: no entry of the pin uses them, and a database machine always runs
  on grblHAL (s9ke Frage z7h6 lets the customer choose another controller by hand).
- The first reader error stays the first in file order: "missing `machine.controller` / `work_area`" is only reported when
  nothing else is wrong in the file (a value that is present but wrong is the error, at its own line).
- App: the screenshot driver has two more steps, `variant:<axis>:<id>` and `hint:<row id>` (shows a disabled row's tooltip
  without a pointer, `StartScreen.hint`); the list columns are re-cut (Vendor 92, Ctrl 96, Area 128 px) so that
  `carbide-motion` and `819.15 x 819.15` fit, and a name does not repeat its vendor (the Vendor column says it), so that
  "Shapeoko 5 Pro 4x4 / 4x2 / 2x2" differ where the 1280 px window cuts them; the note of a controller without a
  simulator wraps instead of being cut.
- `scripts/sync_machine_database.py` stops with a message when the database lacks one of its fixed files
  (`scripts/machines.py` among them).
- Choosing the row that is already chosen keeps the picked combination (a click on it, e.g. to focus the list, must not
  reset Module and Extension); another row and back gives the default combination.
- `Open`'s machine name is compared as the full combination name, so the default combination already running is no
  machine change; a saved setup writes the full name also when the server was started with `db:<entry>`.
- Two modules were over 500 lines and were split: the recent-setup checks went to `start_recent.rs`, the variant selectors to
  `ui/variant_selectors.rs`.
- `scripts/check_catalog.py` runs the copied `check.py` with `-B` and fails on any file in the snapshot folder that
  SOURCE.toml does not list; `__pycache__/` and `*.pyc` are ignored.
