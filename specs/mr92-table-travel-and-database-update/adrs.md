# ADRs for "The table where it is, a labelled travel box, and the current machine database"

- [9vs7](../../docs/adr/9vs7-machine-catalog-from-the-open-machine-database.md): **kept** (option B, a pinned snapshot
  compiled in; the CI check; nothing fetched at run time). Extended by the dated notes below: the reader follows the
  pinned commit's schema 1 as it grew before the database's `v1` tag, accepts `cnc.table` ahead of the pin, lists
  placeholders, expands variants, and reads any controller name. Its sentence "controllers outside schema 1 need a schema
  2" is overtaken by the database (any controller name is schema 1 now); 95sn Frage ge7s is thereby answered by the
  database, not by us. Proposed.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): **extended.** The machine model gains the table (top Z,
  size, offset) as an optional `[table]` in the machine file (`format_version` stays 1, defaults keep every old file
  valid), and the stock model's missing `top_z` changes from "Z 0" to "on the table". Proposed.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): **kept.** In `machsim-core` (pure): the reader, the variant
  expansion, the names, the mapping and its constants, the table from file or mapping, the stock placement, `tool_in_table`
  and `stock_in_table`, the stream messages. In `machsim-server`/`machsim-ctl`: the names and `machsim-ctl machines`. In
  `machsim-app`: the rows and selectors, the drawing and the label. Scripts: `sync_machine_database.py`,
  `check_catalog.py`. No new crate, no new dependency, no I/O in the core. Proposed.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): **kept.** No firmware change; machines with
  controllers we do not simulate run on the grblHAL simulator as a stand-in (Frage khc7 A), as `grbl` entries already do.
  Proposed.
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): the dump's `warnings` may carry `tool_in_table`; new
  warning kinds keep the dump's `format_version` 1. Proposed.
- Specs: [95sn](../95sn-machine-catalog-from-the-open-database/adrs.md) (the catalog this updates; its criteria 1, 2, 5, 6,
  10, 11, 12 and 19 are restated by part A), [s9ke](../s9ke-one-start-and-machine-picker/adrs.md) (start screen; Frage
  z7h6 A is what lets khc7 A run other controllers' machines), [n030](../n030-tool-length-sensor/adrs.md) (gauge line
  and tip), [qrdr](../qrdr-laser-cutter-support/adrs.md) (the laser's bed and sheet stay as they are).

No new ADR file: no new crate, dependency, platform, licence, simulation model or firmware reuse. The stream change is format
13 for part A and, unless another spec's bump merges in between, the same number for part B ("next free at merge",
[specs/README.md](../README.md)).

## Dated notes (2026-12-17, architect, Proposal; each reversible in one PR)

- **Schema 1 grew without a new number.** The database has no `v1` tag, and its `SCHEMA.md` now says the format grows
  only by raising `schema` once `v1` is tagged. Options: (A) our reader follows the pinned commit's `SCHEMA.md` and
  `check.py`, and a snapshot update that brings new keys comes with the reader change in the same PR (the CI check fails
  otherwise, because the copied `check.py` passes entries our golden tests refuse); (B) refuse to move the pin until the
  database tags `v1`. B blocks the customer's machine on a release that is not ours to make. A wins; once `v1` is tagged,
  9vs7's "unknown key is an error, schema 2 needs a reader change" holds again unchanged.
- **`cnc.table` before the pin has it.** The reader accepts the key whether the pinned commit's `check.py` knows it or not
  (pull request #11 is open). Accepting one documented, reviewed key early costs one rule; refusing it would make the pin
  depend on a merge in another repository (Frage dp1h). If #11 changes the key's shape before merging, part A's reader
  follows the merged shape.
- **Placeholders are listed, never driven.** The database says so in `SCHEMA.md`. They are `Catalog` items with
  `placeholder` true and only the facts they state, so the start screen shows that the machine is known and why it is not
  usable (`note`); no assumed value is made up for a machine nobody can run.
- **Variants: one item per combination on the wire, one row per entry on the screen.** Options: (A) `Catalog` carries
  each combination as an item with `base`, `variants` and `default`, and the app groups by `base`; (B) `Catalog` carries
  the entry with its axes and the app computes combinations; (C) one row per combination on the screen. B would duplicate
  the overlay and disagreement rule in the app (the core already needs it for `db:` names and facts); C gives the Ortur 12
  near-identical rows. A keeps the rule in one place and the list short.
- **`db:<entry>` of an entry with variants is the default combination**, and what is saved is the full name. The
  database names the first variant of an axis as the default; saving the full name keeps a job pinned to the module it
  was made for when the database later adds a variant in front.
- **Rates, acceleration and steps from `[settings]`.** 95sn mapped `$110`..`$112` already; VF1 is the first entry with
  `$120`..`$122`, and without this its facts would say 500 mm/s² `assumed` while the firmware gets `$120=100`. The rule
  is the same for all nine numbers, so the facts and the setup lines cannot disagree.
- **Where the table top is.** Options for the default: (A) the Z `travel_min`, the lowest gauge-line position; (B) the Z
  `travel_min` minus the shortest gauge length of the tool library; (C) the stock's bottom (today). B ties a machine
  property to the tools file, which changes per run and is absent for many runs; C is what issue #83 reports as wrong. A
  is a machine property, needs no other file, and gives "the shortest tool reaches the table top or slightly below" for
  every real tool (gauge length above 0). The warning, not the default, judges the actual tool.
- **The stock rests on the table.** Options: (A) a stock without `top_z` lies on the table, an explicit `top_z` stays and
  gets risers or `stock_in_table`; (B) every stock keeps "top at Z 0" and floats over the table; (C) the stock's Z always
  follows the table. B leaves the customer's VF1 stock 125 mm in the air; C removes spec n030's `top_z`, which its
  tool-length demo needs. A is what #83 asks for and keeps explicit placements. Its cost is that a material file without
  `top_z` means something new; the built-in machine's table at -20 keeps the built-in stock, and with it every recorded
  fixture on the built-in machine, where it was.
- **The table is the machine's, not grown around the stock.** Today `table_box` unions travel, stock, rack and the
  bridge's run. The customer wants the real clamping surface; a table that grows with the stock would again hide where
  the machine ends. The stock outside the travel already warns (`stock_outside_travel`).
- **`tool_in_table` is a warning, not #56's crash.** #56 point 3 defines `crash` events in the event file for keep-out
  boxes against tip and holder. The table check here is one plane against the tip, as a stream and dump warning with no
  event-file change; when #56 is specified it can make the table one of its boxes and decide whether this warning stays.
- **`TABLE_MARGIN` 20 mm, not the old 6 percent clamped to 10..40.** One constant is easier to state as `assumed` in the
  facts and to test; 20 mm reads as "narrow" from a 3018 (284 x 180) to an AltMill 4x8 (1265 x 2460).

## 2026-12-17 Lead proposal: the stand-in line template of Frage khc7

The Scope text writes the line as "<Name> controller, simulated with grblHAL (no simulator for <name>)". Read literally
it gives "Redline CNC controller controller" and contradicts criterion 11, whose line is "Redline CNC controller,
simulated with grblHAL (no simulator for redline)". The line is therefore "<Name>, simulated with grblHAL (no simulator
for <name>)", where <Name> is the `SCHEMA.md` table's name for the controller (`Redline CNC controller`, `Buildbotics`,
`Carbide 3D controller`, `MASSO`) and the controller's own name for one the table does not list; no " controller" is
appended. `masso` is listed, so "MASSO, simulated with grblHAL (no simulator for masso)" is right and the tester's first
reading of the text was the one to correct. (Proposal, vetoable at the demo.)

## 2026-12-18 Lead proposal: the depth in the `tool_in_table` text (review of the issue 83 branch)

Criterion 24 and the Scope text fix the warning at the first step below the table top ("the first step that goes below
starts one ... the tip's Z and the depth below the table top in the text"). The depth is therefore always about one step
("0.004 mm") whatever the plunge, while ux-notes ("tip 10.0 mm below the table top") reads as the depth of the crash. The
code follows criterion 24, so the text is as specified and no code was changed; the wording promises more than a timed
one-shot warning can know in a live run. Options for the customer: (A) keep, text as is (the episode's start, its tip Z
and X/Y); (B) word it "Tool in the table at X .. Y ..: tip Z .. (table top ..)" without a depth that reads as a graze;
(C) a second warning at the episode's end carrying the deepest tip (needs the episode's end, so a recorded run only until
a live run has one). Recommended: B (smallest, honest); default if unanswered: A. (Proposal, vetoable at the demo.)
