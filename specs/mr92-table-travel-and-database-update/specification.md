# The table where it is, a labelled travel box, and the current machine database

Status: In progress (part B); part A Done (PR #87; pinned at database commit 71ac7d9 with `cnc.table`, Frage dp1h answered A; Frage khc7 built with default A)
Priority: Must
Origin: Customer (issue #83, 2026-12-17, with the customer's Volksfräse VF1 as the reference machine; the database moved on
after spec 95sn). Proposals: the `[table]` keys and their defaults, the stock resting on the table, the built-in machine's
table, the `db:` names of variant combinations, the placeholder rows, the margin constant, the warning `tool_in_table`, the
drawing and the label

Issue: https://github.com/curvyo/machine-simulations/issues/83. Database: https://github.com/curvyo/machine-database (CC0),
its pull request #11 (`cnc.table`, open on 2026-12-17). Decisions: [adrs.md](adrs.md). UX: [ux-notes.md](ux-notes.md).
Depends on (Done): [95sn](../95sn-machine-catalog-from-the-open-database/specification.md) (snapshot, reader, mapping, `db:`
names, `Catalog`), [s9ke](../s9ke-one-start-and-machine-picker/specification.md) parts A and B (start screen, Frage z7h6
built with A: a machine may run on any built controller), [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md)
(machine file), [n030](../n030-tool-length-sensor/specification.md) (gauge length: the tip is machine Z minus it),
[hzak](../hzak-job-setup-in-the-app/specification.md) (job stock, anchors), [qrdr](../qrdr-laser-cutter-support/specification.md)
(laser machines, stream format 12). Related, not built here: issue #56 point 3 (crash events against keep-out boxes).

## Goal

The customer picks "Uncle Phil Volksfräse VF1" on the start screen and sees his machine: the 800 x 1200 mm clamping table,
the 560 x 910 x 145 mm travel lying on it, labelled "Travel", reaching down to the table top and not 100 mm into it, and the
stock lying on the table. A tool that goes into the table gives a warning. The machine list shows the database as it is
today: about twice as many machines, placeholders as "known, not yet described", and machines with interchangeable modules
(the Ortur Laser Master 3 with five laser modules and a Y extension) as one row with a choice per module.

## Users

- The customer and other makers checking a job on their own machine before the stock is clamped.
- A Curvyo developer pinning `--machine db:<id>` (or a combination) in a connector test.

## The database today (2026-12-17)

`main` is `e8c992ac867a1e840a3c000cd865a1a6f466b230` (2026-12-17T09:56:07+01:00), `schema = 1` (no release tagged yet, so
the schema still grows without raising the number; its `SCHEMA.md` says so). 53 entries, all valid by its `check.py`:

- 34 described (21 `cnc`, 13 `laser`) and 19 placeholders (`status = "placeholder"` with a `note`; 10 `cnc`, 9 `laser`;
  they may leave out `controller` and `work_area`).
- `machine.controller` is any lower-case name now (`^[a-z0-9][a-z0-9-]{1,31}$`, a table of known names in `SCHEMA.md`). Of
  the described: `grbl` 26, `grblhal` 3, `redline` 3 (Onefinity Elite), `buildbotics` 1 (Onefinity Woodworker),
  `carbide-motion` 1 (Nomad 3).
- `[[variants]]`: one entry, `ortur-laser-master-3`, axis `module` (6 variants) and axis `extension` (2), so 12
  combinations, `<entry>--<variant>--<variant>` (axes in file order), named `<name> (<variant name>, <variant name>)`.
  A combination is the base with the chosen variants laid over it; a key that two chosen variants state differently is
  unknown for that combination (the base value is dropped too). Three Ortur combinations (LU3-20A, LU3-40A 40 W, LU3-40A
  20 W, each with the Y extension) have no work area for that reason. The database's `scripts/machines.py` expands them
  and `check.py` imports it.
- 33 described entries without variants plus 12 combinations: 45 machines, 42 of them with a work area.
- New: `unclephil-volksfraese-vf1`, the customer's machine (`grbl`, travel 560 x 910, `z_travel` 145, homing true, nine
  `[settings]` `$110`..`$112`, `$120`..`$122`, `$130`..`$132`, all from the source `own`). Pull request #11 adds the
  optional `[cnc] table = { v = [X, Y], src, at }` (the clamping surface; VF1: 800 x 1200, `own`); "where the travel lies
  on the table is not part of the format yet".

## Parts (each is a demo; build in this order)

- **Part A: the current database.** New pin, reader for placeholders, variants, any controller name and `cnc.table`,
  `db:` names of combinations, mapping from `[settings]`, `machsim-ctl machines`, `Catalog` (stream), the start screen's
  rows. Demo: on the start screen type "volks", pick the VF1, Open: it runs with travel 560 x 910 x 145; the Ortur row
  offers Module and Extension; "Sculpfun S30" is listed greyed as "known, not yet described".
- **Part B: table and travel.** The `[table]` keys, the table of catalog machines, the stock on the table, the drawing
  with the label, the warning `tool_in_table`, the shipped files. Demo: VF1 shows its table (800 x 1200 if the pin has
  `cnc.table`, else 600 x 950 `assumed`), the travel box on it labelled "Travel 560 × 910 × 145 mm", the default stock on
  the table at Z -145..-125; a program that drives a 40 mm tool to machine Z -120 at X 100 Y 100 gives `tool_in_table`.

## Scope

In, part A:

- **Pin** (Frage dp1h): `machsim-core/data/machine-database/` at the database's `main` when part A starts:
  `e8c992ac867a1e840a3c000cd865a1a6f466b230`, or the merge commit of pull request #11 if it is merged by then (it adds no
  entry; the only difference the criteria see is VF1's `cnc.table`, and they say both). The copied files gain
  `scripts/machines.py` (`check.py` imports it). `scripts/sync_machine_database.py` copies it, `scripts/check_catalog.py`
  checks its hash; both print the new counts line (criterion 9).
- **Reader** (`machsim_core::catalog`, still pure, still the first error only, `<id>.toml:<line>:<column>: <message>`):
  - `status` (only `"placeholder"`) and `note` (text, required for a placeholder). A placeholder needs `name`, `vendor`,
    a source and `machine.kind`; everything else it states is read with the usual rules and shown, never driven.
  - `machine.controller`: any name matching the pattern above; the reader keeps it as text (a `ControllerName` newtype),
    no longer a closed enum. Required for a described entry (or for every combination of one with variants).
  - `[[variants]]` with exactly the keys `axis`, `id`, `name` and the value tables `machine` (not `kind`), `laser`, `cnc`,
    `connection`, `tool_change`, `settings`, each value `{ v, src, at }` with the base's rules; `axis` and `id` lower case
    `^[a-z0-9][a-z0-9-]{0,31}$`, `id` unique in the entry, `name` not blank, every axis at least two variants. The
    combinations are expanded as `machines.py` does (same order, ids, names, overlay and the disagreement rule).
  - `[cnc] table` (two numbers above 0, mill only, also in a variant), accepted whether or not the pinned `check.py`
    knows it (ADR 9vs7 dated note in [adrs.md](adrs.md)). Part A keeps it in the entry; part B maps it.
  - A described entry needs a work area in its base or in at least one combination (the database's rule).
- **Names**: `db:<entry>` names an entry without variants. `db:<entry>--<v1>--<v2>` names a combination (one variant id
  per axis, in file order); the entry is the snapshot id that the name starts with, followed by `--` or the end.
  `db:<entry>` of an entry with variants is its default combination (the first variant of every axis), and
  `Hello.config.machine`, a saved job and a saved setup carry the full combination name. Errors (one line, nothing
  starts, the old machine keeps running after a `Configure`):
  - a placeholder: `db:<id> is known but not yet described in the machine database: <note>`;
  - a variant id the axis lacks: `db:<name>: <entry> has no variant `<v>` on axis `<axis>` (<id>, <id>, ...)`;
  - the wrong number of variant ids: `db:<name>: <entry> has <n> variant axes (<axis>, <axis>); name one variant of each`
    (also for variant ids on an entry without variants: `has 0 variant axes`);
  - a combination without a work area: `db:<name>: the work area of this combination is not known (the variants <a>
    and <b> state different ones)`.
- **A value a combination leaves unknown** (two chosen variants disagree) is treated exactly like a value the entry does
  not state: the mapping's assumed constant where it has one, `unstated` otherwise; `[settings]` keys left unknown send
  no line of their own (the derived line stays). Only an unknown work area makes the combination not runnable.
- **Mapping from `[settings]`** (Proposal, fixes VF1's facts disagreeing with its setup lines): steps per mm, max rate and
  acceleration of X, Y, Z come from `$100`..`$102`, `$110`..`$112`, `$120`..`$122` when the entry or the chosen variants
  state them, with that value's origin (`vendor` or `own`); otherwise as 95sn maps them. Nothing else of 95sn's table
  changes.
- **Controllers other than `grbl` and `grblhal`** (Frage khc7, default A): such a machine runs on the grblHAL simulator
  like a `grbl` one, with the twelve derived setup lines; its stand-in line reads "<Name> controller, simulated with
  grblHAL (no simulator for <name>)" where <Name> is the `SCHEMA.md` table's name (`Redline CNC controller`,
  `Buildbotics`, `Carbide 3D controller`), the name itself for an unlisted one. As s9ke Frage z7h6 A, every built
  controller can still be chosen; grblHAL is preselected.
- **`machsim-ctl machines`**: one line per machine (entry without variants or combination) and per placeholder, sorted
  by `db:` name: `db:<name> <kind> <controller> (on grblhal) <X> x <Y> mm` (no "(on grblhal)" for `grblhal`), `work area not
  known` in place of the size for a combination without one, `db:<id> <kind> - known, not yet described` for a
  placeholder; then `snapshot <commit 7> <date>: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)`.
- **Stream** (format 13, the next free number at merge; [specs/README.md](../README.md)): `Catalog.entries` has one item
  per machine and per placeholder (64 at the pin), sorted by `db:` name. New fields: `placeholder` (bool), `note` (text or
  null), `base` (`db:<entry>` for a combination, else null), `variants` (the chosen `{ axis, id, name }` in axis order,
  empty otherwise), `default` (true for an entry's default combination and for every item that is not a combination).
  `controller` becomes text or null (a placeholder may lack it), `work_area` `[x, y]` or null, `stand_in` null for a
  placeholder. A placeholder's `facts` are only the rows it states (no assumed rows, it is never driven); its `runnable`
  is false and `why_not` is "Known, not yet described: <note>".
- **Start screen** (s9ke's list; [ux-notes.md](ux-notes.md)): one row per entry, not per combination. A row of an entry
  with variants shows its default combination; the details get one selector per axis, and Open sends the chosen
  combination's name. Placeholders are rows like the others, disabled, tooltip `why_not`, the missing cells "-". The
  search also matches variant names; the Controller filter lists the names the catalog has.
- Docs: `docs/config-formats.md` "Machine database" section (pin, names of combinations, placeholders, the settings rows,
  the counts); a dated note at the top of 95sn's specification naming the criteria this part restates.

In, part B:

- **Machine file `[table]`** (optional table, every key optional; `format_version` stays 1, every old file loads, its
  table drawn at the default):
  - `top_z` (mm, -100 000 to 100 000, at most the Z `travel_max`): machine Z of the table top. **Default: the Z
    `travel_min`**, the lowest position of the gauge line. A tool of gauge length 0 (the end of the collet nut or holder)
    reaches exactly the table top there; a real tool, whose tip is its gauge length lower (spec n030), reaches that far
    below it, which is "at or slightly below". Tool length does not enter the default: the machine file does not know the
    tools, and the tool changes during a run; the warning below judges the real tip. Not allowed on a laser (error naming
    the key): a laser's bed stays under the sheet as in qrdr.
  - `size = [X, Y]` (mm, each above 0, at most 100 000): the clamping surface. **Default: the X and Y travel plus
    `TABLE_MARGIN` (20 mm) on every side.**
  - `offset = [X, Y]` (mm, each -100 000 to 100 000, only with `size`): how far the travel's front-left corner (X and Y
    `travel_min`) lies from the table's front-left corner, so the table spans `travel_min - offset` to that plus `size`.
    **Default: centred**, `(size - travel) / 2` on each axis (with the default size that is the 20 mm margin).
  - The table is a machine property only: it no longer grows to hold the stock, the rack or the frame's side plates and
    beam (the bridge, drawn only on request since issue #32, stands where it stands). A stock off the table keeps the
    existing `stock_outside_travel` warning.
- **The built-in machine `generic-3axis`** has `top_z` -20 (built-in value, Proposal): the built-in default stock (20 mm,
  issue 33) lies on it at Z -20..0, where it is today, so every recorded fixture, golden dump and stock test made on the
  built-in machine keeps its result. Its Z travel (-100..0) reaches 80 mm below the table and is drawn so (below).
- **The stock lies on the table** (whf1 dated note): a stock whose `top_z` is given by neither the job, nor the material,
  nor a flag has its bottom on the table top (`top_z` = table top + thickness). This changes the meaning of a missing
  `top_z` in a material file from "Z 0" to "on the table" (the customer asked for it in #83). A job's `thickness` without
  `top_z` still moves only the top. A stock with an explicit `top_z` stays where it says: above the table it is drawn on
  two risers; with its bottom more than 0.001 mm below the table top it gets the `Hello` warning `stock_in_table` ("The
  stock's bottom Z <b> is <d> mm below the table top <t>") and is drawn as it is. A laser's sheet is unchanged.
- **Catalog machines** (mapping rows, Proposal): `table` from `cnc.table` with its origin when the machine states it,
  otherwise travel + 2 x `TABLE_MARGIN`, `assumed` (`TABLE_MARGIN`); `table_offset` always centred, `assumed`
  (`TABLE_CENTRED`; the database has no key for it); `table_top_z` the Z `travel_min` (-`z_travel`), `assumed`
  (`TABLE_TOP_AT_TRAVEL_MIN`), mills only. A laser entry gets `table` (its bed) and `table_offset`, both `assumed`.
- **Stream** (format 13 if no other spec's bump merged since part A, else the next free number): `MachineInfo.table`
  `{ x0, y0, x1, y1, top_z }` (mm, `top_z` null for a laser), computed in `machsim-core` from the file or the mapping;
  the warning codes `tool_in_table` and `stock_in_table`.
- **Drawing** ([ux-notes.md](ux-notes.md)): the table box exactly `MachineInfo.table` (top at `top_z`, the thickness as
  today); the travel box above the table as today, the part of it below the table top (when the Z `travel_min` is lower)
  with dashed edges; the label "Travel <X> × <Y> × <Z> mm" at the box, with " · <d> below the table" when part of it is;
  risers under a stock that stands above the table.
- **Warning `tool_in_table`** (mills only; in the stream's `Warning`, the app's warning list and the dump's `warnings`):
  the tip (machine Z minus the current tool's gauge length) is more than 0.001 mm below the table top while X and Y are
  over the table. Once per episode: the first step that goes below starts one (its `at_ns`, X, Y, the tip's Z and the
  depth below the table top in the text), a step back at or above the top ends it. The run goes on and the stock is cut
  as before. Issue #56 point 3 will add `crash` events for keep-out boxes (tip and holder); when it is built, that spec
  decides whether the table becomes one of its boxes; nothing of it is built here.
- **Shipped files**: `hobby-router` `[table] top_z = -60`; `probe-router` `top_z = -100` (its `pine-probe` blank,
  `top_z = -60`, then stands on 20 mm risers, the "Pine on risers" its file names); `atc-router` `top_z = -120`,
  `size = [680, 520]` (centred: X -40..640, Y -60..460, the rack at Y 380 on it). The lasers' files do not change. Every
  material file's comment "its top is at Z 0" becomes "it lies on the table". The shipped job `pine-sign` keeps its
  anchor `front-left`, so its program cuts the same relative to the stock's top.
- Docs: a "Table" part in the machine section of `docs/config-formats.md` (keys, defaults, the stock on the table, risers,
  the two warnings), the built-in machine's table in its intro paragraph, the catalog rows in "Machine database".

Out:

- Where the travel lies on the table in the database (not in its format); proposing that key there.
- Crash events, keep-out boxes and the holder or collet hitting the table or the stock (issue #56 point 3).
- Stopping the run, alarms or limit behaviour at the table; the simulated firmware's soft limits.
- Grid tables, T-slots, vacuum tables, spoilboard surfacing as its own feature; a table that is not a flat box.
- Running a controller other than grblHAL for a non-GRBL database machine (redline, buildbotics, carbide-motion have no
  simulator of ours).
- Writing a database machine as a machine file (95sn Frage xfdn stays A).

## Acceptance criteria

Expected values come from this spec and the pinned database's files, not from the code. Catalog fixtures in
`machsim-core/tests/fixtures/catalog/`. Tolerance for lengths 0.001 mm unless a criterion says otherwise.

Part A: the current database

1. Given the pinned snapshot, then all 53 entries parse; 34 are described (21 `cnc`, 13 `laser`) and 19 placeholders (10
   `cnc`, 9 `laser`); the described name the controllers `grbl` 26, `grblhal` 3, `redline` 3, `buildbotics` 1,
   `carbide-motion` 1; the expansion gives 45 machines, 42 with a work area; the snapshot reports the pinned commit and
   its date; `SOURCE.toml` lists `scripts/machines.py`.
2. Given `xtool-s1` (a placeholder without controller or work area), then it reads as a placeholder of kind `laser` with
   its `note`; its `Catalog` item has `placeholder` true, `runnable` false, `why_not` "Known, not yet described: <note>",
   `controller` and `work_area` null and only stated `facts`; `--machine db:xtool-s1` on `machsim-server` and
   `machsim-ctl run`, `Configure { machine: "db:xtool-s1" }` and a job naming it fail with the placeholder text of the
   scope (the job at its `machine` key's line) and start nothing.
3. Given `ortur-laser-master-3`, then it expands to the 12 combinations of the database's `machines.py`, in its order,
   with its ids and names (first `ortur-laser-master-3--lu2-10a--none`, "Ortur Laser Master 3 (LU2-10A, 10 W, no
   extension)"); `--lu3-20a--none` has the work area 400 x 380 and 20 W, `--lu2-10a--y-850` 400 x 850 and 10 W, each
   `vendor` with the variant's source and `at`; `--lr4-1a--none` has the wavelength 1064 nm; the three LU3 combinations
   with `y-850` have no work area and are not runnable with the work-area text of the scope.
4. Given `--machine db:ortur-laser-master-3`, then the run uses `--lu2-10a--none` (X 0..400, Y 0..400, 10 W) and
   `Hello.config.machine` is `db:ortur-laser-master-3--lu2-10a--none`; `db:ortur-laser-master-3--lu2-10a--y-850` runs
   with Y 0..850; `--lu9--none`, `--lu2-10a` and `db:sienci-altmill-4x8--big` fail with the scope's texts naming the
   axis and its variant ids, the two axes, and `has 0 variant axes`; a job saved after opening `db:ortur-laser-master-3`
   writes the full combination name.
5. Given the fixture `variants-disagree.toml` (two axes whose variants state `laser.optical_power_w` 10 and 20, and
   `settings.$110` 3000 and 4000), then that combination's power is 10 W `assumed` (`LASER_POWER_W`), its X max rate
   comes from `machine.max_speed` (or `MAX_RATE_XY` without one), it sends `$110` as derived, and it is runnable; the
   combinations where only one variant states a value take it.
6. Given one fixture per case, then the reader returns exactly one error naming the key, at its line: `status =
   "draft"`; a placeholder without `note`; a placeholder without `machine.kind`; a described entry without
   `machine.controller`; `controller = "Masso"` (upper case); a variant with an unknown key; a variant with
   `machine.kind`; two variants with the same id; an axis with one variant; an axis `Module`; a variant without `name`;
   an entry with variants where one combination has no controller; `cnc.table` of `[800, 0]`, of three numbers and as
   text; `[cnc] table` on a laser. The seven examples of the database's `tests/bad/` are among the fixtures, and the
   copied `check.py` reports at least one problem for every fixture. 95sn's
   `controller masso` fixture now parses (it is replaced by the upper-case case above).
7. Given the fixture `table-cnc.toml` (`[cnc] table = { v = [800, 1200], src = "own", at = "..." }`) and a variant
   stating `cnc.table`, then both parse and keep the value with its origin; `controller = "linuxcnc"` and `"redline"`
   parse.
8. Given `db:unclephil-volksfraese-vf1`, then the machine has X 0..560, Y 0..910, Z -145..0, X and Y max rate 3000 and Z
   600 mm/min, acceleration X and Y 100 and Z 50 mm/s², each `own` (source `own`, the `at` of the file; acceleration and
   Z rate from `$120`..`$122` and `$112`), steps per mm 250 `assumed`, homing true `own`; its setup lines are exactly
   `$100=250.000`, `$101=250.000`, `$102=250.000`, `$110=3000.000`, `$111=3000.000`, `$112=600.000`, `$120=100.000`,
   `$121=100.000`, `$122=50.000`, `$130=560.000`, `$131=910.000`, `$132=145.000`; `machsim-server --events
   tests/fixtures/3axis-lines.events.txt.gz --machine db:unclephil-volksfraese-vf1` plays to `Ended`.
9. Given the committed snapshot, then `python3 -I scripts/check_catalog.py` exits 0 and prints `snapshot <commit 7>
   <date>: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)`; the tamper cases of 95sn criterion 10
   and a changed byte in `scripts/machines.py` make it exit 1 naming the file; `scripts/sync_machine_database.py <pinned
   commit>` on the committed tree changes no file (network, by hand).
10. Given `machsim-ctl machines`, then it prints 65 lines: 45 machine lines and 19 placeholder lines sorted by name,
    among them `db:unclephil-volksfraese-vf1 cnc grbl (on grblhal) 560 x 910 mm`, `db:onefinity-elite-foreman cnc
    redline (on grblhal) 1245 x 1248 mm`, `db:ortur-laser-master-3--lu3-20a--y-850 laser grbl (on grblhal) work area
    not known` and `db:xtool-s1 laser - known, not yet described`, then the counts line of criterion 9.
11. Given `--machine db:onefinity-elite-foreman` (Frage khc7 A), then it runs on the grblHAL stand-in with the twelve
    derived lines, `Hello.machine_facts` carries the stand-in line "Redline CNC controller, simulated with grblHAL (no
    simulator for redline)" and the `Catalog` item has `runnable` true and `stand_in` `grblhal`. (With khc7 answered B:
    `runnable` false, `why_not` "controller redline is not simulated", and `--machine` fails with that text.)
12. Given every format 13 message including `Catalog` with a placeholder, a combination and an entry without variants,
    when encoded and decoded, then the result equals the original, one line each; a format 12 `Hello` to this decoder
    fails naming both versions. `Catalog` has 64 items at the pin; the AltMill item's `facts` still equal its
    `Hello.machine_facts`.
13. Given the start screen with that `Catalog` (headless, the pure list functions), then the list has 53 catalog rows
    plus the files; the Ortur row shows the default combination's work area (400 x 400); its details have the selectors
    Module (6 names) and Extension (2), preselected LU2-10A and "no extension"; choosing LU2-10A and "Y extension kit"
    shows 400 x 850 and Open sends `Open` with `db:ortur-laser-master-3--lu2-10a--y-850`; choosing LU3-20A with the kit
    disables Open with the work-area tooltip; placeholder rows are disabled with their `why_not` and "-" for unknown
    cells; the search "lu3" keeps the Ortur row, "volks" only the VF1; the Controller filter offers grbl, grblHAL,
    redline, buildbotics and carbide-motion.
14. Given the snapshot inside `machsim-core`, then it gets no new dependency, reads no file at run time, builds for
    `wasm32-unknown-unknown` and keeps `#![forbid(unsafe_code)]`; parsing an entry twice gives equal results.

Part B: table and travel

15. Given machine files with `[table]` (`top_z = -50` on a Z travel -60..0; `size = [800, 1200]` on a travel X 0..560, Y
    0..910; the same with `offset = [0, 0]`), then `MachineInfo.table` is top -50; X -120..680, Y -145..1055; X 0..800,
    Y 0..1200. Given no `[table]`, then the top is the Z `travel_min` and the table is the travel plus 20 mm on every side
    (`hobby-router`: X -20..320, Y -20..200, top -60).
16. Given machine files with `size = [800, 0]`, `size = [800]`, `size = [100001, 10]`, `offset` without `size`, `offset
    = [200000, 0]`, `top_z` above the Z `travel_max`, an unknown key in `[table]`, and `top_z` on a laser, then each
    fails with one line `<file>:<line>:<column>: <message>` naming the key; one fixture per case.
17. Given the built-in machine, then its table is X -20..320, Y -20..220, top -20; the built-in default stock lies at Z
    -20..0; every recorded fixture's golden dump and stock result in the repository is unchanged (the existing tests pass
    without changed expectations, except those this spec names and a `tool_in_table` warning in a dump whose program
    takes a gauge-0 tip below Z -20, which the tester lists).
18. Given `hobby-router` with the material `pine` (no `top_z`), then the stock spans Z -60..-40; with `--stock
    0,0,100,60,20` the same; given the job `pine-sign`, then the block spans Z -60..-42 and a live Start sets work zero at
    its front-left top corner, X 50 Y 40 Z -42 (the tests that asserted -20..-2 and Z -2 now assert these).
19. Given `probe-router` with `pine-probe` (`top_z = -60`), then the stock spans -80..-60, no warning, and the scene's
    shape data has two risers from Z -100 to -80 under it; given a material with `top_z = -130` and thickness 20 on a
    machine whose table top is -145, then the `Hello` warning `stock_in_table` says 5 mm and no riser is drawn.
20. Given `db:unclephil-volksfraese-vf1` at a pin without `cnc.table`, then its facts have `table` "600 × 950 mm"
    `assumed` (`TABLE_MARGIN`), `table_offset` "20, 20 mm" `assumed` (`TABLE_CENTRED`) and `table_top_z` "-145 mm"
    `assumed` (`TABLE_TOP_AT_TRAVEL_MIN`), and `MachineInfo.table` is X -20..580, Y -20..930, top -145. Given the fixture
    entry with `cnc.table` 800 x 1200 (or the pin after #11), then `table` is "800 × 1200 mm" `own` with its `at`,
    `table_offset` "120, 145 mm" `assumed`, and the table X -120..680, Y -145..1055. Given `db:sienci-altmill-4x8`, then
    the table is 1305 x 2500 `assumed` with top -210; given `db:creality-falcon2-40w`, then `table` and `table_offset`
    are `assumed` and there is no `table_top_z` row.
21. Given any mill, then the scene's shape data has the table box exactly as `MachineInfo.table` (top at `top_z`, the
    old thickness below it) and the same margin in front, behind, left and right for a default table (within 0.001 mm);
    nothing of the table lies behind it for the bridge; with the frame on, the bridge is drawn as before.
22. Given VF1 (table top = Z `travel_min`), then no edge of the travel box is dashed; given the built-in machine, then
    the edges from Z -20 up are solid and those from -100 to -20 are dashed (headless: every travel edge segment with
    its `below_table` flag).
23. Given VF1, then the travel label reads "Travel 560 × 910 × 145 mm"; the built-in machine "Travel 300 × 200 × 100 mm
    · 80 below the table"; `diode-laser-10w` "Travel 400 × 400 mm"; `db:carbide3d-nomad-3` "Travel 203.2 × 203.2 × <Z>
    mm" (one decimal at most, trailing zeros dropped); the label follows a `Configure` to another machine.
24. Given `probe-router` (table top -100) with `probe-tools` T1 (gauge length 40) in the spindle, and a recorded program
    that moves to X 100 Y 100, down to machine Z -70, up to -50, down to -65 and up to 0, then there are exactly two
    `tool_in_table` warnings, the first at the first step whose tip is below -100.001 with the text naming X 100, Y 100,
    a tip Z of -100.004 (the first step below; 250 steps/mm) and the depth, the second at -65's way down; moving to
    -60 (tip exactly -100) gives none; on a fixture machine whose `[table]` leaves X 100 Y 100 off the table the same
    moves give none; a laser run never gives one;
    the warnings are in the stream, the app's list and the dump, and two replays give identical warnings.
25. Given the stream format of part B, then `MachineInfo.table` and both new warning codes round-trip; a laser's
    `table.top_z` is null.
26. Given the shipped files after this spec, then each machine, material and job loads; `atc-router`'s table is X
    -40..640, Y -60..460, top -120; `hobby-router`'s top -60; `probe-router`'s -100; the lasers' tables are X -20..420,
    Y -20..420 with a null top; `docs/config-formats.md` documents `[table]`, the stock on the table and both warnings.
27. Given a screenshot test (`#[ignore]`, nightly) of VF1 with the default stock and of the built-in machine, then the
    tester views them: the table under the travel with even margins, the stock on the table, the label readable at
    1280 x 800, the dashed part below the table on the built-in machine.

## Fragen

**Frage dp1h (DBPIN)**: The VF1's real table (800 x 1200) is in the database's pull request #11, not yet merged. A: merge
#11 in `curvyo/machine-database` first, part A pins the merge commit and the VF1 shows 800 x 1200 `own` from the start
(recommended: the customer's machine with its real table, and the field the issue asks for). B: pin today's `main`
(`e8c992a`) now; the VF1 table is 600 x 950 `assumed` until the next snapshot update. Default: part A pins whatever
`main` is when it starts (A if #11 is merged by then, otherwise B); the reader accepts `cnc.table` either way.

**Frage khc7 (OTHERCTRL)**: The database now has machines with controllers we cannot simulate (Onefinity Elite: Redline;
Onefinity Woodworker: Buildbotics; Nomad 3: Carbide 3D). A: they run on the grblHAL simulator as a stand-in with the
derived `$` lines, and the app says "no simulator for <controller>" (recommended: their mechanics are what the simulator
shows, as s9ke Frage z7h6 A already lets any machine run on any built controller). B: listed but not runnable, tooltip
"controller <name> is not simulated". Default: A.

Decided as **(Proposal)**, vetoable at the demo: one start-screen row per entry with a selector per variant axis;
`db:<entry>` meaning the default combination and the full name being saved; placeholders listed, disabled; acceleration
and steps per mm from `[settings]`; the `[table]` keys `top_z`, `size`, `offset` and their defaults (travel minimum,
20 mm margin, centred); tool length not in the default; the built-in machine's table at -20; the stock resting on the
table when no `top_z` is given, risers under one that stands higher, `stock_in_table`; `tool_in_table` once per episode,
tip only, over the table only; the dashed part below the table and the label text; the shipped files' values.

## Links

Issues #83, #56, #70; database pull request #11. ADRs [9vs7](../../docs/adr/9vs7-machine-catalog-from-the-open-machine-database.md),
[whf1](../../docs/adr/whf1-machine-config-and-stock-model.md), [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md),
[aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md), [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md).
