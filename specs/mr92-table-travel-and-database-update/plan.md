# Plan: mr92 (issue #83), part A the current machine database, part B table and travel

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


# Part B: table and travel (criteria 15 to 27)

Branch `issue-83b-table-and-travel`, built after part A (PR #87 merged; stream format 13). Frage khc7 and dp1h are part A's
and stay as answered. The stream format is 14 (next free after part A). Spec status line: "In progress (part B)".

## Affected crates and files

- `machsim-core`: `table` (new: `TableSpec`, `Table`, `TABLE_MARGIN`), `table_run` (new: the tool against the table top),
  `machine` (`Machine::table`, `with_table`, the built-in top -20), `config/table` (new: the `[table]` reader) and
  `config/machine`, `config/material` (`top_given`, `Material::blank_on`), `stock` (`StockBox::resting_on`), `catalog`
  (`cnc.table` into the machine, the rows `table`, `table_offset`, `table_top_z`), `stream` (`MachineInfo.table`, the codes
  `tool_in_table`, `stock_in_table`, `FORMAT_VERSION` 14), `playback/table` (the check follows the events, seeks and late
  clients), `dump` (`Input.tools`, the warning `tool_in_table`).
- `machsim-server`: `setup` and `setup_stock` (the blank, `--stock` and the job's stock on the table, `stock_in_table`).
- `machsim-ctl`: `plan` (the same blank, the tool library for the dump), `dump`, `main`.
- `machsim-app`: `machine_shape` (the table from `MachineInfo.table`, risers), `travel_box` (new: edge pieces with
  `below_table`, the label text), `visuals` (dashed pieces, risers), `ui/travel_label` (the label), `scene`, `model`,
  `start_*` (the three rows), the screenshot driver.
- `config/`: `hobby-router`, `probe-router`, `atc-router` `[table]`; the materials' comments; `docs/config-formats.md`, `README.md`.

## Tasks

- [x] B1 Core: `TableSpec`, `Table`, `Machine::table`, built-in top -20, `StockBox::resting_on` (criteria 15, 17).
- [x] B2 `[table]` in the machine file with the error fixtures (criteria 15, 16).
- [x] B3 The stock on the table: `Material::blank_on`, `--stock`, the job's stock, ctl and server (criteria 17, 18, 19).
- [x] B4 `stock_in_table` at `Hello`; risers in the shape (criterion 19).
- [x] B5 Catalog: `cnc.table` into the machine and the three rows (criterion 20).
- [x] B6 `tool_in_table`: `TableRun`, playback (live, recorded, seek), dump (criteria 24, 25).
- [x] B7 Stream format 14: `MachineInfo.table`, the codes (criterion 25).
- [x] B8 App: table from `MachineInfo.table`, the travel box with dashed part, label, risers (criteria 21, 22, 23).
- [x] B9 Start screen rows for the table (ux-notes "Facts") (criterion 20).
- [x] B10 Shipped files and their tests (criteria 18, 19, 26).
- [x] B11 Docs, README, screenshots, gate (criteria 26, 27).

## Validation

Core tests in `machsim-core/tests/all/table_mr92b.rs` (fixtures `tests/fixtures/config/table-*.toml`,
`tests/fixtures/catalog/mr92b-vf1-no-table.toml`), server and ctl tests for the stock and the warning, app tests for the shape,
the edges and the label (`machsim-app/tests/all/table_mr92b.rs`), screenshots as `#[ignore]`d `screenshot::` tests.
Default-profile tests use the stand-in firmware; nothing compares what depends on a built firmware.

## Changed expectations (reason: the stock lies on the table, the table is the machine's, spec part B)

Each line names the test, the old and the new value and why. Nothing else was weakened; every other existing test passes
unchanged.

- **The stream number** (`FORMAT_VERSION` 14): every test that names the current number (`format_version` 13 in a `Hello`, "speaks
  13", `supported: 13`, `hello(13)`, the raw `Hello` lines of `acceptance_b9zd` and `tester_8s5x`) names 14; "the other format"
  cases (`connection` c25: found 15) moved with it. The raw `Hello` lines gained `"table":{...}` (the built-in machine's).
- **Hello's `machine` has `table`** (core and app support code: `stream`, `stream_ed3f`, `acceptance_n030`, `acceptance_m585`,
  app `support` and `connection`): the built-in machine's table is added to every hand-made `MachineInfo`.
- **Line numbers of the shipped files**: `[table]` sits at the end of `hobby-router`, `probe-router` and `atc-router`, so no line
  of an existing key moved (`acceptance_n030` c2 asserts lines of `probe-router`).
- **`view_issue21` and `cutter_issue32`** (app, `ShapeInput` gained `table`): the inputs are what the machine now sends (the
  table of its file or the built-in's, the stock lying on it: hobby `-60..-40`, atc `-120..-100`); the old checks "the table's top
  is the stock's bottom" and "the table covers the stock and the rack" hold because the stock lies on a table that is big
  enough, and are now stated as "the table's top is the machine's own".
- **`acceptance_ed3f`** (own embedded `PINE` blank): states `top_z = 0` so it stays where its program cuts (it lay at Z 0 before
  the stock lay on the table); c3 `pine` on `hobby-router`: bottom -60, top -40 (was -20, 0); c21 `--stock 0,0,50,50,10` bottom
  -100 on its machine (was -10), c1 `every documented key occurs in a shipped file`: `atc-router` states `offset = [40, 60]`
  (what centred means for its 680 x 520 table; criterion 26's numbers are the same).
- **`config_ed3f`**: c15 `acrylic` on `atc-router`: bottom -120 (was -10), c21 `--stock` on `hobby-router`: bottom -60 (was -10),
  c19 the helper reads the thickness as top minus bottom (the bottom is no longer minus the thickness).
- **`job_hzak`, `acceptance_hzak`, `live_hzak`, `tester_hzak`, `acceptance_kthx` (ctl)**: `pine-sign` spans Z -60..-42 (was
  -20..-2), its work zero Z -42 (was -2; the `G10 L2` lines and `$#` read `Z-42.000`), the `--stock` flag on it bottom -60 (was
  -10), the blank helper uses the hobby router's table (`Material::blank_on`); the probe router with `pine-sign`'s tools and
  material: the stock top -82 (18 mm on the blank lying at Z -100, was -2).
- **`stock_m585` c16**: `--stock -10,-5,90,45,12` on the built-in machine: Z -20..-8 (was -12..0).
- **`catalog_95sn` c12**: the first eight fact keys of an AltMill now include the three table rows after `travel_z`.
- No recorded fixture or golden dump on the built-in machine changed.

## Deviations (Proposals, vetoable at the demo)

- **Stream format 14** (part A took 13); `specs/README.md` lists both.
- **The text of `tool_in_table`** is "Tool in the table at X 100 Y 100: tip Z -100.004 is 0.004 mm below the table top -100" (the
  numbers the spec names: position, tip Z, depth, top); ux-notes' example said "tip 10.0 mm below the table top". The depth is the
  depth at the step that starts the episode.
- **An episode also ends when X and Y leave the table** (the warning needs the tip below the top while over the table, so a
  step off the table is a step out of it); the spec names only "a step back at or above the top".
- **`atc-router` states `offset = [40, 60]`** next to its `size`: what centred means for 680 x 520, so criterion 26's numbers
  hold, and `acceptance_ed3f` c1 (every documented key occurs in a shipped file) stays as it is.
- **`[table]` stands at the end of the three shipped machine files**, so no line number of an existing key moved.
- **Dashes** of the travel box are 6 px and 4 px measured at the orbit distance (one pixel size for the whole box), not per
  segment under perspective.
- **The label** is painted by egui at `Order::Middle` (under the start screen's sheet, over the panels' background), anchored at the
  top back-left corner of the box, 8 px up, kept inside the view; for a catalog laser with a Z axis it names three sizes (only a
  laser without Z names two).
- **The start screen's details** list the Z travel and the table rows right after the work area (and a laser's rows); a value
  with the tag `assumed` (italic) stands 3 px inside its cell because its last glyph was clipped (`1305 × 2500 mm`).
- **A job's stock keeps its Z** when the machine is changed in the Job panel or by `Configure` (its `top_z` is an explicit value
  of the job by then); only a stock that comes from the material, the default or a flag is laid on the new machine's table.
- **Screenshots**: the low view is the front view (`1`) after `f`; `3` after `f` does not re-frame in the picture driver, so a
  low side view was not taken. The pictures are in `target/screenshots/` by the ignored `screenshot::table::` tests.
- **New code**: `machsim_core::table` (`TableSpec`, `Table`), `table_run` (`TableRun`), `Material::blank_on`,
  `StockBox::resting_on`, `dump::Input.tools`, `machsim-ctl` `Plan.tools`, `machsim_app::machine_shape::TableBox` and `risers`,
  `travel_box`, `ui::travel_label`.
