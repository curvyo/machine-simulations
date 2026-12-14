# ADR 9vs7: Machine catalog from the open machine database

**Status:** Proposed (no data leaves the machine, no copyleft, no new crate, so not `needs-customer`; the customer asked
for the database in issue #70 and left the way in to the factory)

## Context

Issue #70: the machines of [curvyo/machine-database](https://github.com/curvyo/machine-database) (CC0 1.0, one TOML file per
machine, `schema = 1`, every value `{ v, src, at }`) should be the machines of the simulator. On 2026-12-14 it holds 23 entries
(14 cnc, 9 laser; controllers `grbl` 20, `grblhal` 3) at commit `a8e705bb07ca36c5ee27db0b011db4afbdaf98e9`; it has no tags yet
("Releases will be tags `v1`, `v2`, ...; pin one in your build", its README). Its `SCHEMA.md`: an unknown table or key is an
error and the format grows only by raising `schema`; a value the vendor does not state is left out, never guessed.

This adds an external data source and a format we read. What must hold:

- **Offline.** The simulator runs without a network; nothing leaves the machine unless the user asks (Curvyo rule, factory rule).
- **Reproducible tests.** A test run gives the same answer today and in a year; CI never depends on another repository's `main`.
- **Licence.** CC0 allows copying, bundling and changing without credit (its README: "Fork it, vendor it, ... You don't need to
  ask, credit us or tell us"). It is not firmware, so the "never vendored" rule of ADR [ad4v](ad4v-licence-and-firmware-boundary.md)
  (GPL firmware runs as a separate process) does not apply.
- **The core stays pure** (ADR [0nvx](0nvx-crate-layout-core-io-app.md)): no filesystem or network in `machsim-core`.

## Options considered

- **A. Git submodule pinned to a commit** (`machine-database/` at the root). Exact provenance, an update is one pointer bump. But
  every clone needs `--recurse-submodules` and every CI job `submodules: true`; a plain `git clone` builds a server that has no
  machines (or does not build, if the data is embedded); the diff of an update shows only two hashes, so a reviewer never sees
  which machine changed. The repository has no submodule today; the firmware is fetched by build scripts instead.
- **B. Vendored snapshot copied by a sync script, with the source commit recorded.** `scripts/sync_machine_database.py <commit>`
  copies the entries, `SCHEMA.md`, `LICENSE` and the database's own `scripts/check.py` into
  `machsim-core/data/machine-database/` and writes `SOURCE.toml` (repository URL, full commit, commit date, one SHA-256 per
  copied file). Works from a plain clone and offline; an update is a normal reviewable diff of TOML files; the recorded commit and
  hashes make a hand edit visible. Costs: about 30 KB of data in the tree (grows with the database), and the copy can fall behind
  upstream until someone runs the script.
- **C. Download at run time** (from GitHub or curvyo.org/machines). Always current, nothing in the tree. But the simulator would
  talk to the network unasked (an IP address and a time leave the machine), fail offline, and give tests a moving target. A later
  "update the catalog" action the user starts could fetch, but that is a feature of its own, not the base.
- **D. Depend on Curvyo's reader of the same database.** One parser for both programs. Couples this repository to Curvyo's
  monorepo, which ADR [whf1](whf1-machine-config-and-stock-model.md) option B and Frage fce1 (default A, independent) rejected;
  the database's own `check.py` is the shared rule set instead.

## Decision (Proposal)

**B.** The snapshot is embedded into the binaries at compile time: the sync script also writes
`machsim-core/src/catalog/snapshot.rs`, a list of `(id, include_str!(...))`, so `machsim-server` and `machsim-ctl` find the
machines from any working directory and `machsim-core` still reads no file at run time (it builds for `wasm32-unknown-unknown`
with the data inside). The snapshot is pinned to a full commit today and to a tag once the database has tags.

- **Reading the format.** `machsim_core::catalog` parses schema 1 exactly as `SCHEMA.md` and the database's `check.py` define it:
  a `schema` other than 1, an unknown table or key, a bare value or a `src` that names no source is an error for that entry, with
  file, line and column like the configuration files (spec ed3f). The built-in snapshot never holds an entry that fails: the sync
  script refuses one, and the golden test fails on one. A schema 2 in the database therefore stops an update until the parser
  learns it (a spec of its own); the pinned snapshot keeps working meanwhile.
- **What is ours.** Every value the simulation needs and the entry lacks (steps per mm, acceleration, a missing speed, the tool
  changer, setter and plate, the Z travel of a laser) is a named constant in `machsim_core::catalog` and stays marked as assumed
  all the way to the app; nothing assumed is ever written back into the snapshot or reported as the vendor's.
- **Updating.** A person (the lead, on the customer's wish or when the database announces a release) runs the script with a commit
  or tag; the network is used only then. The same pull request updates the golden counts by hand from the database's own
  `check.py` output.
- **CI** (`ci.yml`, every code pull request): `scripts/check_catalog.py` checks that the files and their hashes equal
  `SOURCE.toml` and that `snapshot.rs` is what the script would write, runs the copied `check.py` over the copied entries, and the
  golden test in `cargo nextest` parses every entry with our parser. All offline.

## Consequences

- Machine ids from the database are written `db:<id>` wherever a machine name is accepted (`--machine`, `Configure`, job files);
  a local file whose stem starts with `db:` is never looked up.
- The app gets the catalog through the stream (the app never reads files, spec ed3f), not from the snapshot directly.
- `grbl` entries run on the grblHAL simulator as the GRBL-family stand-in (same line protocol and `$` numbering for the settings
  the database stores), and the app says so; `grblhal` entries run on it directly. Controllers outside schema 1 (LinuxCNC,
  FluidNC, g2core, others) need a schema 2 of the database first.
- Laser entries are listed but cannot run until laser support (issue #71) exists.
- The snapshot can be stale; the app shows the snapshot's commit date, so a user sees how old it is.
