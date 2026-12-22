# Machine catalog from the open machine database

Status: Part B Done (parts A and B: PR #73); part C is built with the start screen of spec s9ke (PR #79) except the Configure on a machine switch of criterion 21, which is s9ke part C; Fragen xfdn, ge7s, dhmw built with default A
Priority: Should
Origin: Customer (issue #70, 2026-12-15); the `db:` names, the assumed values, the stream messages, `machsim-ctl machines` and
the picker layout are Proposals

Issue: https://github.com/curvyo/machine-simulations/issues/70. Laser entries run only with issue #71 (laser support).
*(2026-12-16: qrdr parts A and B are built on branch `issue-71ab-laser-machine`: a laser entry is `runnable`, `resolve` and
`machsim-ctl machines` no longer refuse or mark it ("needs issue #71" and the refusal text of the criteria below are
history), and `optical_power_w`, `s_max` and `air_assist` rows are `assumed` where the entry is silent instead of
`unstated` (qrdr criterion 17); the wavelength stays `unstated`.)*
*(2026-12-17: spec [mr92](../mr92-table-travel-and-database-update/specification.md) part A moves the pin to the
database's current `main` (53 entries, placeholders, `[[variants]]`, any controller name, `cnc.table`) and restates criteria 1,
2, 5, 6, 10, 11, 12 and 19 with the new counts and names; the texts below stay as written for `a8e705b`.)*
Decisions: [adrs.md](adrs.md), ADR [9vs7](../../docs/adr/9vs7-machine-catalog-from-the-open-machine-database.md).
Cross-spec note (architect, 2026-12-14): build order, stream numbers, machine names, key owners, the catalog API and the laser
flow shared with [s9ke](../s9ke-one-start-and-machine-picker/specification.md) (#69) and
[qrdr](../qrdr-laser-cutter-support/specification.md) (#71) are in [adrs.md](adrs.md) ("Cross-spec note"). Changed here:
`Catalog` entries carry `facts`; `Catalog` follows `Hello` and its `Program` lines; the picker of Part C is s9ke's start screen;
the controller refusal holds until s9ke part B (Frage z7h6).
Depends on (all Done or built far enough): [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (machine file,
`Configure`, Setup panel), [hzak](../hzak-job-setup-in-the-app/specification.md) parts A and B (job file, stream format 6, live
`setup` state and Start), [kthx](../kthx-test-harness-scenario-dump-faults/specification.md) part A (settings sent before a sender
connects, rejected-setting error).

## Goal

The customer picks a real machine (a Sienci AltMill 4x8, a Genmitsu 3018, a FoxAlien) from the open machine database
([curvyo/machine-database](https://github.com/curvyo/machine-database), CC0) instead of writing a machine file. The simulator
takes the machine's work area, Z travel and speeds from the vendor's documents, fills what the database does not know with
values it marks as assumed, configures the simulated controller to match, and shows for every value where it comes from:
"vendor" (with the document and the page) or "assumed". It works offline: the database is a pinned copy inside the program.

## Users

- A maker who owns one of the listed machines and wants the simulation to have its size and speed without reading a manual.
- A Curvyo developer who pins `--machine db:<id>` in a connector test, so the simulated grblHAL has that machine's `$` settings.

## The database today (pinned snapshot)

Commit `a8e705bb07ca36c5ee27db0b011db4afbdaf98e9` (2026-12-14), no tags yet. 23 entries, all valid by the database's own
`scripts/check.py`: 14 `cnc`, 9 `laser`; controller `grbl` 20, `grblhal` 3 (the three Sienci AltMills). Every entry has `kind`,
`controller` and `work_area`; `max_speed` 13, `homing` 13 (true 9, false 4), `[cnc] z_travel` on all 14 mills, `[settings]` on 5
(exactly `$110`, `$111`, `$112`, `$130`, `$131`, `$132`: the three LongMills and the two FoxAliens), `[tool_change]` on none.
No entry states steps per mm, acceleration, a tool changer, a tool setter or a Z travel for a laser: schema 1 has no key for
most of them, and "a value the vendor does not state is left out, never guessed" (its `SCHEMA.md`).

## Parts (each is a demo; build in this order)

- **Part A: snapshot, reader and mapping** (`machsim-core`, scripts, CI; headless). The vendored snapshot with `SOURCE.toml`, the
  sync script, the CI check, `machsim_core::catalog` (schema 1 reader, mapping to the machine model with assumed values, the list).
  Demo: `cargo nextest run --workspace -E 'package(machsim-core)'` shows the 23 entries parsed and the counts; a hand-edited entry
  makes `scripts/check_catalog.py` fail.
- **Part B: server and command line.** `--machine db:<id>` on `machsim-server` and `machsim-ctl`, `machsim-ctl machines`,
  `Configure` and job files with `db:<id>`, the grblHAL setup lines from the entry, stream format 7 (`Catalog`,
  `Hello.machine_facts`). Demo: `machsim-ctl run --machine db:sienci-altmill-4x8 --gcode tests/fixtures/grblhal-3axis.nc --dump
  out.json` and the dump's `firmware.settings` shows `$110=25000.000`.
- **Part C: app** (2026-12-14: built as part of s9ke parts B and C, whose start screen is the one machine picker; criteria 21
  to 24 map to s9ke criteria there, see the note above them). The machine picker with the database, the facts panel with vendor/assumed marks and the stand-in line. Demo: in
  the app pick "Sienci AltMill 4x8", the table becomes 1265 x 2460 mm, the facts panel says which values are the vendor's.

## Scope

In:

- **Snapshot** (ADR 9vs7 option B): `machsim-core/data/machine-database/` holds `data/machines/*.toml`, `SCHEMA.md`, `LICENSE`
  and `scripts/check.py` exactly as at the pinned commit, plus `SOURCE.toml`: `repository`, `commit` (40 hex characters), `tag`
  (or absent), `commit_date` (the commit's date, ISO 8601), and one `[[file]]` per copied file with `path` and `sha256`. Nothing
  in the folder is edited by hand.
- **Sync script** `scripts/sync_machine_database.py <commit-or-tag>` (Python 3.11 standard library plus `git`): clones the
  database into a temporary directory, checks out the commit, runs its `check.py` and stops on a problem, replaces the snapshot
  folder's copied files (removed entries disappear), writes `SOURCE.toml` and `machsim-core/src/catalog/snapshot.rs` (the sorted
  list of `(id, include_str!(..))`), and prints the counts by kind and controller. It is the only part of this spec that uses the
  network, and only when a person runs it. Running it twice with the same commit changes no file.
- **CI check** `scripts/check_catalog.py` (standard library, offline), run in `ci.yml`: the copied files are exactly the files of
  `SOURCE.toml` with their hashes, `snapshot.rs` is what the sync script writes for them, and the copied `check.py` reports
  "0 problems" over the copied entries. The golden tests of Part A run in `cargo nextest` as every test does.
- **Reader** `machsim_core::catalog` (pure: takes the file stem and the text, no I/O): schema 1 as `SCHEMA.md` and `check.py` define
  it. Top-level keys `schema`, `id`, `name`, `vendor`, `[[sources]]`, `[machine]`, `[laser]`, `[cnc]`, `[connection]`,
  `[tool_change]`, `[settings]`; every value below the tables is exactly `{ v, src, at }`, `src` names a source of the entry, `at`
  is not blank; the value rules of `check.py` (kinds `laser`/`cnc`, controllers `grbl`/`grblhal`, `work_area` two numbers above 0,
  `max_speed` above 0, `homing` and `air_assist` booleans, `z_travel` above 0, `spindle_rpm` two numbers min <= max, transport
  `usb-serial`/`tcp`/`wifi`, `baud` an integer above 0, `[tool_change] scenario` `manual`/`sensor`/`plate`/`changer`, `sensor`
  three numbers, settings keys `$` and 1 to 3 digits with a number of 0 or more). `[laser]` only for a laser, `[cnc]` and
  `[tool_change]` only for a mill. `schema` other than 1, an unknown table or key, a missing required key or a broken rule is an
  error `<id>.toml:<line>:<column>: <message>` (the `ConfigError` of spec ed3f), the line of the offending key, the first error
  only; nothing of the entry is used.
- **Mapping** of an entry to the machine model (`MachineConfig` of spec ed3f plus facts), each value with its origin: `vendor`
  (source id, title, URL, `at`), `own` (the database's source `own`: the maintainer's own measurement) or `assumed` (the name of
  the constant). Values (Proposal):

  | What | From the entry | Otherwise (assumed, named constant) |
  |---|---|---|
  | Kind, controller | `machine.kind`, `machine.controller` | (required) |
  | X, Y travel | `0..work_area[0]`, `0..work_area[1]` mm | (required) |
  | Z travel | mill: `-z_travel..0` mm | laser: `-50..0` mm (`LASER_Z_TRAVEL`) |
  | Steps per mm, X Y Z | never in schema 1 | 250 (`STEPS_PER_MM`, the grblHAL simulator's default and `generic-3axis`) |
  | Max rate X, Y | `settings.$110`/`$111`, else `machine.max_speed` (one value for both) | 3000 mm/min (`MAX_RATE_XY`) |
  | Max rate Z | `settings.$112` | 1000 mm/min (`MAX_RATE_Z`) |
  | Acceleration X, Y / Z | never in schema 1 | 500 / 200 mm/s² (`ACCELERATION_XY`, `ACCELERATION_Z`) |
  | Tool changer | (`[tool_change]` is read, not applied yet) | manual, change time 0 s (`CHANGER`) |
  | Tool setter, touch plate | | none (`NO_SETTER`, `NO_PLATE`) |
  | Limit switches | `machine.homing` shown | not simulated (spec anjs adds switches); `$22` stays off. *(2026-12-21, anjs part A1: a mill with `homing = true` gets assumed home switches at X -1, Y -1, Z +1 mm (`HOME_SWITCHES`, row `switch_positions`) and the setup lines `$22=9`, `$23=3`, `$27=1.000` after the twelve derived ones; everything else stays as written. A machine without switches gets the one line `$22=0` after its own `[settings]`, the customer's answer to Frage 8jfp. 2026-12-22, anjs part A2: a laser with `homing = true` gets X and Y home switches only and `$44=3`, `$45=0`, `$46=0` after `$27=1.000`.)* |
  | Spindle, laser, connection | shown as the vendor states them | "not stated" when absent; never a setting |

  The machine's name is the entry's `name` (the database's names already carry the brand: "Sienci AltMill 4x8").
- **Stand-in controller**: `grblhal` runs on the grblHAL simulator; `grbl` runs on the grblHAL simulator as the GRBL-family
  stand-in (GRBL 1.1 line protocol and the `$` numbers the database stores are the same), and the app and `machsim-ctl machines`
  say so (Frage dhmw of [controller coverage](../../docs/research/controller-coverage.md), default A; its option B, the real GRBL
  1.1 on an AVR emulator, would replace only the stand-in). No other controller of ours runs a database machine.
- **grblHAL setup lines** from the mapping (live runs only; a recorded run uses the travel only): `$100`, `$101`, `$102`, `$110`,
  `$111`, `$112`, `$120`, `$121`, `$122`, `$130`, `$131`, `$132` with three decimals (`$110=25000.000`), in this order, then the
  entry's own `[settings]` in key order, each replacing a derived line of the same number. They are sent before every other setup
  line: `machsim-server` at Start before `$341=0`; `machsim-ctl run` before the scenario's settings. A line the firmware rejects
  stops the run with `db:<id>: the firmware rejected `<line>`: error:<n>` and nothing stays running (as kthx criterion 3).
- **Names**: `db:<id>` is accepted wherever a machine name is: `--machine` of `machsim-server` and `machsim-ctl run`,
  `Configure { machine }`, the job file's `machine` key and the scenario's job. A name starting with `db:` is never looked up in
  `machines/`. Unknown id: `db:<id> is not in the machine database snapshot (<commit 7>, <date>); machsim-ctl machines lists the
  <n> machines`. A laser: `db:<id> is a laser; laser machines run once laser support is built (issue #71)`. With `--live` and a
  `--controller` other than `grblhal`: `db:<id> runs on grblhal (controller <grbl|grblhal>), not <name>`. (2026-12-14: this refusal holds until s9ke part B; with s9ke Frage z7h6 answered A it goes there, the twelve
  lines are then sent to grblHAL only and another controller runs the entry as it runs a machine file (ed3f known limit);
  answered B it stays for every controller outside the GRBL family.)
- **`machsim-ctl machines`**: one line per entry, sorted by id: `db:<id>`, kind, controller and stand-in, work area, and
  `needs issue #71` for a laser; a last line with the snapshot's commit (7 characters), date and the counts.
- **Stream format 7** (planned: 95sn part B is the first of 95sn, s9ke and qrdr to change the stream; the number is taken at
  merge, [specs/README.md](../README.md)):
  - Server message `Catalog`, sent once per connection right after the first `Hello` and its `Program` lines: `snapshot`
    (`commit`, `date`) and
    `entries`, one per entry sorted by id: `id` (`db:<id>`), `name`, `vendor`, `kind`, `controller`, `stand_in`
    (`grblhal`), `work_area` (`[x, y]` mm), `sources` (`id`, `title`, `url` or null), `runnable` (false for a laser) and `why_not`
    (the laser text, or null), `facts` (the rows `Hello.machine_facts` would carry for that entry, same shape; 2026-12-14, so
    s9ke's start screen shows every value with its origin before anything is opened).
  - `Hello.machine_facts`: null for a machine file or the built-in machine; for `db:<id>` the id, the stand-in line and `facts`,
    one row per value of the mapping table in its order: `key`, `value` (text with unit), `origin` (`vendor`, `own`, `assumed`,
    `unstated`), and for `vendor`/`own` the source `title`, `url` and `at`, for `assumed` the constant's name.
  - `Hello.config.machine` is `db:<id>`; `Hello.available.machines` keeps listing only the files.
- Docs: a "Machine database" section in `docs/config-formats.md` (names, mapping table, assumed values, setup lines, updating the
  snapshot), the README's list of what the simulator reads.

Out:

- Writing a database machine as a local machine file to edit (Frage xfdn, default A: not now).
- Laser simulation (issue #71); applying `[tool_change]` (no entry has it; its `sensor` is in the vendor's machine coordinates,
  whose origin schema 1 does not say); limit switches from `homing` (after spec anjs); `$30`/`$31` from `spindle_rpm` (the rpm
  does not reach the simulator yet, ADR aafb open problem 3).
- Controllers outside schema 1 (LinuxCNC, FluidNC, g2core, Masso and others): a schema 2 of the database first (Frage ge7s).
- Downloading or updating the catalog from the app or at run time (ADR 9vs7 option C); contributing entries back to the database.
- Parsing per-axis speeds out of `at` prose (the AltMill's "16,000 X, 6,000 Z" stays text).

## Acceptance criteria

Expected values come from this spec and the snapshot's files, not from the code. Fixtures in `machsim-core/tests/fixtures/catalog/`.

Part A: snapshot, reader and mapping (`machsim-core`, scripts, CI)

1. Given the pinned snapshot, then every one of its 23 entries parses without error, the list has 23 entries sorted by id, 14 of
   kind `cnc` and 9 of kind `laser`, 20 with controller `grbl` and 3 with `grblhal`, and the snapshot reports commit
   `a8e705bb07ca36c5ee27db0b011db4afbdaf98e9` and date 2026-12-14.
2. Given the snapshot, then the X max rate is `vendor` on 15 entries (13 from `max_speed`, 2 from `$110`: the FoxAliens) and
   `assumed` on 8; the Z max rate is `vendor` on 5 (the `$112` entries) and `assumed` on 18; steps per mm and acceleration are
   `assumed` on all 23; the Z travel is `vendor` on 14 and `assumed` on the 9 lasers.
3. Given `sienci-altmill-4x8`, then the machine has X 0..1265, Y 0..2460, Z -210..0 mm (all `vendor`, source `specs`, with the `at`
   text of the file), 250 steps/mm on every axis (`assumed`, `STEPS_PER_MM`), X and Y max rate 25000 mm/min (`vendor`, from
   `max_speed`), Z 1000 mm/min (`assumed`), controller `grblhal` running on `grblhal` directly, homing true (`vendor`), a manual
   changer with change time 0 (`assumed`), no setter and no plate.
4. Given `sienci-longmill-mk2-30x30`, then X and Y max rate are 4000 and Z 3000 mm/min, each `vendor` from the `eeprom` source's
   `$110`/`$111`/`$112` (not from `max_speed`); travel X 0..810, Y 0..855, Z -120..0; the spindle fact is "15000..25000 rpm"
   (`vendor`); the controller `grbl` runs on `grblhal` as the GRBL-family stand-in.
5. Given `sainsmart-genmitsu-3020-pro-max`, then X and Y max rate are 3000 mm/min (`assumed`, `MAX_RATE_XY`), Z 1000 (`assumed`),
   Z travel -72..0 (`vendor`) and the connection facts are `unstated`. Given `ortur-laser-master-3`, then the controller fact has
   origin `own` with the source title "Own measurements (Curvyo maintainer's Ortur Laser Master 3)" and no URL, the X max rate is
   20000 (`vendor`), the Z travel -50..0 (`assumed`, `LASER_Z_TRAVEL`), `s_max` 1000 (`vendor`), and the entry is not runnable
   with the issue #71 text. Given `xtool-d1-pro`, then baud 230400 is a `vendor` fact and the power and wavelength are `unstated`.
6. Given one fixture per case, then the reader returns exactly one error `<id>.toml:<line>:<column>: <message>` with the line of the
   offending key (written by hand), naming the key: a TOML syntax error; `schema = 2` (the message says this build reads schema 1);
   no `schema`; an unknown top-level key; an unknown key in `[machine]`; a bare value (`kind = "cnc"`); a value with a fourth key;
   a `src` that names no source; a blank `at`; an `id` that differs from the file stem; an `id` with an upper-case letter; an
   empty `name`; no `[[sources]]`; a duplicate source id; a source without an `https://` URL whose id is not `own`; kind `lathe`;
   controller `masso`; a `work_area` of three numbers and one with a 0; `[laser]` on a mill; `[cnc]` on a laser; `[tool_change]`
   on a laser; a missing `machine.work_area`; a settings key `$abc`; a negative settings value; `baud = 0`; transport `bluetooth`
   (27 fixtures). The four examples of the database's `tests/bad/` are among the fixtures, and for every fixture the
   copied `check.py` reports at least one problem too.
7. Given `full-cnc.toml` and `full-laser.toml` (fixtures that use every schema 1 key their kind allows, `[tool_change]` with
   `sensor` included), then both parse; the `[tool_change]` values appear as `vendor` facts and the changer is still the assumed
   manual one.
8. Given the mapping of any snapshot entry, then the grblHAL setup lines are the twelve derived lines in the order of the scope
   with three decimals, and an entry with `[settings]` has its own values in their place: for `sienci-altmill-4x8` exactly
   `$100=250.000`, `$101=250.000`, `$102=250.000`, `$110=25000.000`, `$111=25000.000`, `$112=1000.000`, `$120=500.000`,
   `$121=500.000`, `$122=200.000`, `$130=1265.000`, `$131=2460.000`, `$132=210.000`; for `foxalien-masuter-pro` the `$110`,
   `$111`, `$112`, `$130`, `$131`, `$132` values are 2000, 2000, 500, 380, 380, 50.
9. Given the same entry parsed twice, then the results are equal; `machsim-core` gets no new dependency, reads no file at run time,
   builds for `wasm32-unknown-unknown` with the snapshot inside and keeps `#![forbid(unsafe_code)]`.
10. Given the committed snapshot, then `python3 -I scripts/check_catalog.py` exits 0 and prints the counts of criterion 1; given a
    copy of the tree with one byte of one entry changed, an entry removed, an extra `.toml` added, or `snapshot.rs` missing an entry,
    then it exits 1 with one line per problem naming the file. CI runs it on every code pull request.
11. Given `scripts/sync_machine_database.py a8e705bb07ca36c5ee27db0b011db4afbdaf98e9` on the committed tree, then no file changes
    (`git status` clean); given a commit whose entries `check.py` refuses, then it stops with the database's problem lines and
    changes nothing. (Needs the network: run by the tester by hand, not in CI.)

Part B: server and command line (`machsim-server`, `machsim-ctl`, `machsim-core::stream`; the grblHAL stand-in of
`tests/stand-in/` unless a criterion says the built grblHAL)

12. Given `machsim-server --events tests/fixtures/3axis-lines.events.txt.gz --machine db:sienci-altmill-4x8`, then `Hello` has the
    travel of criterion 3, `config.machine` `db:sienci-altmill-4x8`, `machine_facts` with the rows of criterion 3 in the table's
    order, and the run plays to `Ended`; `Catalog` follows the first `Hello` once, with 23 entries and the snapshot of criterion 1,
    and is not sent again after a `Configure`; the AltMill entry's `facts` equal those `machine_facts` rows.
13. Given `Configure { machine: "db:sainsmart-genmitsu-3018-prover-v2" }` on a recorded run, then the server restarts the run as
    ed3f criterion 18 does with that machine; `Configure { machine: "db:nothing-here" }` gives `Error config` with the unknown-id
    text and the old machine keeps working; `Configure { machine: "db:xtool-d1-pro" }` gives `Error config` with the laser text.
14. Given a job file with `machine = "db:sienci-longmill-mk2-30x30"`, then `--job` loads it with that machine; saving the job from
    the app writes the same value back; a job naming an unknown `db:` id fails with the unknown-id text at the `machine` key's line.
15. Given `machsim-server --live --gcode tests/fixtures/grblhal-3axis.nc --machine db:sienci-altmill-4x8` and `Start`, then the
    stand-in receives the twelve lines of criterion 8 first, then `$341=0` and the rest of the hzak setup lines, then the program.
    Given `machsim-ctl run --machine db:foxalien-masuter-pro --scenario <file>` with a scenario of only `settings = ["$110=5000"]`
    (no job), then the firmware receives the entry's twelve lines, then `$110=5000` (so the scenario's value wins).
16. Given the built grblHAL (nightly) and `machsim-ctl run --machine db:sienci-altmill-4x8 --gcode tests/fixtures/grblhal-3axis.nc
    --dump out.json`, then `firmware.settings.values` has `"110": "25000.000"`, `"120": "500.000"` and `"130": "1265.000"`.
17. Given a stand-in that answers `error:3` to `$122=200.000`, then the run stops with `db:sienci-altmill-4x8: the firmware rejected
    `$122=200.000`: error:3`, exits non-zero and leaves no firmware process, socket or pty.
18. Given `--machine db:xtool-d1-pro`, `--machine db:nothing-here`, or `--live --controller linuxcnc --machine db:sienci-altmill-4x8`,
    then `machsim-server` and `machsim-ctl run` exit non-zero with the laser, unknown-id or controller text of the scope and start
    nothing.
19. Given `machsim-ctl machines`, then it prints 24 lines: the 23 entries sorted by id (for example `db:sienci-altmill-4x8 cnc
    grblhal 1265 x 2460 mm` and `db:xtool-d1-pro laser grbl (on grblhal) 430 x 400 mm needs issue #71`) and the line `snapshot
    a8e705b 2026-12-14: 23 machines, 14 cnc, 9 laser`.
20. Given every format 7 message including `Catalog` and `Hello` with `machine_facts` (null and filled), when encoded and decoded,
    then the result equals the original, one line each; a format 6 `Hello` to this decoder fails naming both versions.

Part C: app (`machsim-app`; Bevy `MinimalPlugins`, no window, no GPU)

Note (architect, 2026-12-14): built and tested in s9ke, not as a separate drop-down. Criterion 21 is s9ke 26 and 29 (rows from
`Catalog`, a row with `runnable` false disabled, its `why_not` as tooltip; from a run, choosing sends one `Configure { machine:
"db:<id>" }`, s9ke 38); 22 is s9ke 27 and 28 (search by words over name, vendor and id; kind by the Kind filter); 23 is s9ke 30
and 31 (the details show the entry's `facts` with s9ke's tags: the source id for `vendor` and `own`, `assumed`, "-" for
`unstated`; the stand-in label "grblHAL (for GRBL)"); 24 holds for the start screen (the last `Catalog` kept, marked
"Disconnected") and its screenshot is s9ke 36. The texts below stay as the intent.

21. Given `Catalog` with 23 entries, then the Machine drop-down lists the local machine files first, then a group "Machine database"
    with 23 rows, each the entry's name with kind, work area and controller; the 9 lasers are disabled with the tooltip "needs laser
    support (issue #71)"; choosing an enabled row sends exactly one `Configure { machine: "db:<id>" }`.
22. Given the filter text "altmill", then only the 3 AltMills remain; "laser" (matched against kind) leaves the 9 lasers; an empty
    filter shows all; the filter matches vendor, name, id and kind, ignoring case.
23. Given `Hello.machine_facts` for `sienci-altmill-4x8`, then the facts panel shows one row per fact with its value and a mark
    "vendor", "own", "assumed" or "not stated"; hovering a vendor row shows the source title and the `at` text; the line "GRBL
    machine, simulated with grblHAL (GRBL-family stand-in)" shows for a `grbl` entry and not for an AltMill; for a machine file the
    panel is hidden.
24. Given the server goes away, then the picker keeps its last catalog marked "Disconnected" (ed3f criterion 28); a screenshot test
    (`#[ignore]`, nightly) with the facts panel open is viewed by the tester.

## UX notes (Proposal; a UX engineer may refine before Part C)

Superseded on 2026-12-14 by [s9ke's ux-notes](../s9ke-one-start-and-machine-picker/ux-notes.md) (the start screen, its details
and tags); kept for the intent.

- The Machine drop-down in Setup → Files gets a filter field at its top (focus on open, Esc clears) and the database group below the
  files, headed "Machine database · 23 · 2026-12-14" (snapshot date, so a stale copy shows). Rows: name in normal weight, a muted
  second column "CNC · 1265 × 2460 mm · grblHAL". Lasers greyed, not hidden: the customer sees they exist.
- The facts panel is a collapsible "Machine" section under Files, open after a database machine is chosen. Marks are small chips:
  vendor (neutral), own (neutral, other label), assumed (the warning colour, so a value to check stands out), not stated (muted).
  A vendor row's URL is shown as text and opens the browser only on click (the user asks; nothing is fetched by the app).
- The stand-in line sits under the machine name in the readout's status line too, so it is visible without opening Setup.

## Fragen

**Frage xfdn (COPY)**: Should the app turn a database machine into a local machine file that the customer can edit (for example to
put in the real steps per mm or acceleration)? A: not now; a database machine is used as it is, and a custom machine is a hand-written
file as today (recommended: smallest step, the database values stay clearly the vendor's, nothing is written into `config/`). B: a
"Copy to my machines" button writes `config/machines/<id>.toml` with the mapped and assumed values (the origins are lost in the file,
since the machine format has no place for them). C: B plus an origin comment per line. Default: A.

**Frage ge7s (CONTROLLERS)**: The database can only say `grbl` or `grblhal`; LinuxCNC, FluidNC, g2core, Masso and other controllers
need a schema 2 there (unknown values are errors, the format grows only by raising `schema`). A: keep schema 1; propose schema 2 in
`curvyo/machine-database` when the first LinuxCNC machine is wanted, LinuxCNC first per the priority (recommended: no entry for these
controllers exists yet, and every reader of the database must learn schema 2). B: propose schema 2 now with `linuxcnc`, `fluidnc`,
`g2core` (we can simulate them) and `masso` (listed only: closed firmware we cannot run). Default: A.

Decided as **(Proposal)**, vetoable at the demo: the vendored snapshot embedded at compile time, `db:` names, the assumed values and
their constants, `max_speed` for both X and Y, the travel origin at X 0 Y 0 and Z top 0, lasers listed but refused, `--controller`
conflicts are errors, the setup lines before all other setup lines with the entry's `[settings]` winning, `machsim-ctl machines`,
`Catalog` once per connection, the facts panel and the picker layout.

## Links

ADRs: [adrs.md](adrs.md). Issue: #70; laser: #71. Database: https://github.com/curvyo/machine-database (`SCHEMA.md`, CC0 1.0).
