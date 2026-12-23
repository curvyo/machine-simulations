# ADRs for "Edit the tool library in the app and save it for the machine"

No new ADR file: no new crate, no platform, licence,
simulation model or firmware change. One new direct dependency, `toml_edit` for Frage w9dg B, is recorded in the dated notes below
(2026-12-22, lead). The stream change is format 17 for part A and, unless another spec's bump merges in between,
the same number for parts B and C ("next free at merge", [specs/README.md](../README.md)). All of it is a **(Proposal)**,
reversible in one PR.

- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): **kept, with one clarification.** The app is a client of the stream and
  depends on `machsim-core` only; it writes no configuration file. Every write under the config folder is a stream message
  that `machsim-server` carries out (as `SaveJob` and `SaveSetup`); the app's own files (recent list, screenshots) stay as they
  are. In `machsim-core` (pure): `tools_toml`, the shared validation, `parse_machine_tools`/`machine_tools_toml`, the memory key of a
  machine, the one function that resolves the library from flag, job, request and memory, the stream types. In `machsim-server`:
  reading and writing the files, temporary file and rename, the working copy and its `dirty` flag, the warnings. In
  `machsim-ctl`: reads the memory through the core function; writes nothing. In `machsim-app`: the Tools tab, the preview, the
  history. The clarification belongs in 0nvx's table row for `machsim-app` ("panels, file dialogs") when it is next edited: the
  app has no file dialog for configuration.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): **extended.** Option A (files are the truth, the machine file
  describes hardware) holds. A tool library is now written by the app; `machines/` and `materials/` are still never written.
  The memory file (`machine-tools/`) is a fourth optional layer next to the job: what *this* machine uses by default.
  Options for where a machine remembers its library: (A) a per-machine file in the config folder (chosen: works for machine
  files, the built-in and `db:<id>` alike, leaves the hand-edited machine file alone, and is the same format everywhere); (B) a
  `tools = "..."` key in the machine file (rewrites hand-edited TOML, no home for a catalog machine); (C) the app's own settings
  (invisible to `machsim-server --machine ...` and to CI, so "matching the mill" would hold in one front end only); (D) the job
  (a job is one setup, the start screen has none). A catalog machine's variant combinations share one file because the tools
  belong to the mill, not to its laser module or extension.
- [hzak](../hzak-job-setup-in-the-app/adrs.md): **extended.** Its rules for the server writing files hold for `tools/` and
  `machine-tools/`: a restricted name (`[a-z0-9][a-z0-9_-]{0,63}`), a temporary file and a rename, nothing outside the folder.
  Whole values per message (`SetJob`'s reasoning applies to `SetTools` and `SetSlots`), the same restart rules, the same undo
  (own history per tab). Its out-of-scope line "editing machine, tool library or material files from the app" is narrowed to
  machine and material files; a dated note is added to its `specification.md`.
- [2vw2](../2vw2-sender-mode-and-server-file/adrs.md): **precedent reused.** `SaveTools { name, replace }` answers an existing
  file with `Error save` ending in "the file exists" (the `SETUP_EXISTS` text, one constant for both) and the app's "Replace?"
  row; `SaveJob` and `SaveSetup` refuse while the library is unsaved because they name a file that would not hold what the run
  uses.
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): the scenario format gains no key (`tools` already exists);
  the effective library now comes from one core function, so `--print-scenario` prints what the memory chose. New warning kinds
  (`remembered_tools_missing`, `remembered_file_invalid`, `remembered_slot_unknown`) keep the dump's `format_version` 1.
- [9vs7](../../docs/adr/9vs7-machine-catalog-from-the-open-machine-database.md): unchanged. The snapshot stays read-only and
  compiled in; the memory file is keyed by the entry id, so a database update that keeps ids keeps every memory.
- Specs: [ed3f](../ed3f-configuration-files-and-tool-changer/adrs.md) (the format and its limits; the validation function now has
  three callers), [n030](../n030-tool-length-sensor/adrs.md) (gauge line: the preview moves the tip by the gauge length),
  [s9ke](../s9ke-one-start-and-machine-picker/adrs.md) (`Open` gains `tools`), [95sn](../95sn-machine-catalog-from-the-open-database/adrs.md)
  and [mr92](../mr92-table-travel-and-database-update/adrs.md) (`db:` names and combinations).

## Dated notes (2026-12-22, product owner, Proposal; each reversible in one PR)

- **A library file is written whole, canonically.** Options: (A) one function writes the values (comments lost; Frage w9dg A);
  (B) a format-preserving editor patches the text. A is testable by round trip and golden file; B is the better manners and the
  bigger code. The app says before replacing a file that had comments.
- **The server holds the working copy.** Options: (A) the server keeps the library values and `dirty`, the client sends whole
  values (chosen, as jobs); (B) the client keeps the draft and sends it only at Save (the run would not show the edit, and the
  3D view would need a second tool model). With A the run, the stock and the rule file are always those of the values on screen.
- **A stale memory never blocks a machine.** A missing library or a broken memory file is a warning. Failing the machine for a
  file the customer cannot see in the machine list would make "choose the machine" the thing that breaks.
- **Precedence puts the memory below every explicit name.** A flag, a job or a scenario that names a library is a statement of
  the customer or of CI; a memory is a default. `machsim-ctl` reads the memory too: a CI run that wants no surprise pins `--tools`.
- **No delete of library files from the app.** `ForgetTools` removes only the memory file (a file the app made for the customer's
  own choice); deleting a library is the file manager's job and a mistake there is the customer's, not undoable here.

## Dated notes (2026-12-22, lead, Proposal; each reversible in one PR)

- **w9dg B was chosen, and it adds `toml_edit` to `machsim-core`.** This supersedes "A library file is written whole,
  canonically" above: `tools_toml_into` edits the text of a file that exists (its comments, blank lines and key order stay) and
  `tools_toml` is only the text for a new file and the safeguard when the edit cannot be read back as the values. Options for the
  edit: (A) `toml_edit` 0.25, MIT OR Apache-2.0, `default-features = false, features = ["parse", "display"]`, pure (no I/O, no
  threads), builds for `wasm32-unknown-unknown`, already in `Cargo.lock` through the Bevy tree, passes `cargo deny`; (B) patching
  the text by hand with line scanning (no dependency, but every TOML corner of a hand-edited file becomes our bug); (C) writing
  whole, option A of w9dg (rejected by the customer). Chosen: A. The `*-core` rule holds: the crate still has no I/O; the
  caller reads and writes the file. A deleted tool takes only the comment lines directly above its table; a comment set apart
  by a blank line belongs to the file and moves to the next table.
- **The order of the tools is not a value.** A file lists its tables in any order and the app sends them in number order; the
  working copy, `dirty`, "nothing to send", "title only" and the read-back safeguard of a save compare the tools sorted by
  number (`LibraryValues::same_tools`/`same_as`). Without it every edit of a hand-ordered file would rewrite it canonically.
- **`SetTools` payload (spec gap).** The keys are `{"t":"SetTools","library":{"name":<title>,"tools":[<tool>...]}}`; a tool has
  the keys of `ToolInfo` (`number`, `kind`, `diameter`, `angle`, `name`, `flutes`, `length`, `gauge_length`). Criterion 5's
  "values" means this object.
- **A job that names no file is not dirty after `SaveTools` as a new name.** Criterion 10 says the job "becomes dirty" when it
  names the saved library; a run with no job file and no edited job values has no job that could differ from a file, so the
  server's `Job` has `name: null, dirty: false` and only `tools` changes. The check stays on the case that has a job.
- **A job that names another library drops the working copy.** `SetJob` with a `tools` name other than the library in force
  reads that library's file; while the working copy is unsaved the server refuses with the text of criterion 10 (the app asks
  "Discard changes?" before any other choice), else the copy is dropped.
- **Criterion 22 is about configuration files, not about every write.** The point is that no configuration file is written by the
  app. The app has always written two other kinds of files: the private folder and the log of the server it starts with
  `--serve` (`server_child.rs`, `server_host.rs`, `server_log.rs`, spec s9ke). The criterion's "none outside `recent_file.rs` and
  `screenshot*.rs`" is amended to: none outside those and the three server-child files, and none of those writes under the config
  folder. Moving the calls was rejected: they belong with the code that owns the child. The test says so.

## Dated notes (2026-12-22, lead, Proposal; open points for the product owner, each reversible in one PR)

- **Open, needs the product owner and the customer: criterion 22.** The amendment above (the three server-child files may write,
  none under the config folder) is a lead Proposal and is not accepted. The test now pins the exact write calls of those three
  files (a new one fails and goes to the lead) besides the "no config" check. If the customer wants the criterion as written,
  the calls move out of `machsim-app/src` first.
- **Open, needs the product owner: criterion 10 against "no job file".** The note "A job that names no file is not dirty after
  `SaveTools` as a new name" above is now a test (`c8_save_writes_the_file_from_the_working_copy_and_lists_it`). The criterion's
  "the job becomes dirty" is tested for a job that has a file (`c10_save_job_and_save_setup_wait_...`). If the product owner
  wants it dirty without a file, `SaveJob` would have to be allowed to create the file from nothing; that is a scope change.
- **Open, needs the product owner: `SetJob` naming another library while the working copy is unsaved** answers `Error job` with
  the text of criterion 10 (new behaviour, not in the spec). The alternative is to drop the copy silently, which loses an edit.
  `library::unsaved` now returns the reading error of the setup (as `Error job`, `Error save`) instead of taking an unreadable
  setup for a saved library (`c10_a_setup_that_cannot_be_read_...`).
- **Criterion 4 gauge values are testable on `hobby-router`, not on the default machine.** On the default machine the table top is
  at Z -20, so a 40 mm gauge puts the tip below the table and the cut is clamped; `hobby-router` has the table at -60 and the
  test uses the spec's 40 to 45 mm with a tolerance of one micrometre (the stream's unit).
- **`toml_edit` has no ADR file, deliberately.** The spec does not ask for one: no new crate, a permissive dependency that passes
  `cargo deny` is the lead's decision (CLAUDE.md section 3), and the decision with its options is the dated note above. The
  architect review of the dependency and of `tools_toml_into` is still open.

## Dated notes (2026-12-23, lead)

- **(2026-12-23, lead) Criterion 22:** the app's files besides `recent_file.rs` and `screenshot*.rs` are those of spec s9ke part A:
  the private run folder and the server log (`server_child.rs`, `server_host.rs`, `server_log.rs`); none is under the config
  folder, which only `machsim-server` writes. The test's list is the criterion.
- **(2026-12-23, lead) Criterion 4:** it runs on `hobby-router`. On the default machine the table top is at Z -20, so a gauge of
  40 or 45 mm puts the tip below the table and the table clamps it; on `hobby-router` (table at Z -60) the tip stays above the
  table. The test also asserts the absolute tip height (drill Z -3 minus the gauge length 45, within 0.001 mm).
- **(2026-12-23, lead) Criterion 10:** decided as the spec says: after Save as under another name the job's `tools` is that name and
  the job is `dirty`, also for a run without a job file. This replaces the earlier open note on criterion 10 against "no job file".
- **(2026-12-23, lead) `toml_edit`** is an external dependency (CLAUDE.md section 3: permissive, passes `cargo deny`, justified in
  the PR), not a new workspace crate, so section 5's "no new crate without an ADR" does not apply; it is a direct dependency of
  `machsim-core` only.
- **(2026-12-23, lead) `SetJob` naming another library while the working copy is unsaved:** decided: the server refuses with
  `Error job` and changes nothing, and the app asks "Discard changes?" before it sends such a `SetJob` (criterion 20's row).
  The server refusal is tested by `c10_another_library_named_by_set_job_is_refused_while_the_working_copy_is_unsaved`.

## Dated notes (2026-12-23, implementer, Proposal; parts B and C, each reversible in one PR)

- **Where the memory is applied.** `Setup::load` adopts the machine's library when the request names none (flag, job, `Configure`
  and `Open` all count as naming one); `choose` (`Configure`, `Open`) clears a library that was only chosen so far when the new
  machine remembers one, unless a flag pinned it (`Request.tools_pinned`), the request names one, or the job's values name one.
  All three ask `machsim_core::config::resolve_tools`; `machsim-ctl` asks it too and reads the file through the same reader.
  Options: (A) one place, `Setup::load` (chosen: a library chosen by hand has to survive a later machine without a memory, which
  only `choose` can tell); (B) writing the remembered name into the request at every choice (the name is then indistinguishable
  from the customer's and a flag-pinned run cannot be told from a remembered one).
- **The job's values never carry a remembered name.** `Setup.values.tools` is what a flag, a job file or an edit named; a library
  that came from the memory is in `Hello.config.tools` and `Hello.library` only. Otherwise a job edit (`SetJob`) would pin the
  remembered library of the machine it was made on, and `Save job` would write it into the job file.
- **`Hello.machine_tools` and `MachineTools`.** `{ key, tools, slots, slots_dirty }`; `slots` is the magazine as the machine
  remembers it (the machine file's slots with the remembered ones laid over), `slots_dirty` is true while the magazine in force
  differs. `MachineTools` carries the same object and the refreshed `Available.machine_tools`; `UseTools` and `ForgetTools` answer
  with it and restart nothing. `ForgetTools` keeps the library and the slots in force (as unsaved values); the next `Reload` drops
  them.
- **`SetSlots` is an overlay.** The list is laid over the machine file's slots (a whole assignment is the normal case); a slot the
  magazine lacks, a tool outside 1 to 99 and a slot given twice answer `Error tools` naming the slot. An assignment equal to the one
  in force is not an edit (no message, no restart), as `SetTools` with equal values.
- **The reference case** is a server acceptance test: `volksfraese-vf1` and `db:unclephil-volksfraese-vf1` each remember their own
  library and each machine choice brings its own back.
- **Criterion 34's `T5 M6`.** The recorded fixtures have changes to T1 and T2 only (`3axis-fast-a`), so the test moves T2 to slot 3
  (T5 to slot 2) and checks that `T2 M6` gives `ToolChange.slot` 3 and no `not_in_magazine`; the overlay does not depend on the number.
- **The start screen had no Tools drop-down.** s9ke part B kept tools off it. This part adds one row to the setup column of a mill
  that can be opened (a laser and a placeholder have none): it shows the library the Open will use and lets the customer pick
  another for that Open; the details get the row "Tools  <library>  saved" only for a machine that remembers one. No new column
  and no new button, as the UX notes say.
- **A combination of a mill.** The snapshot has no mill with variants (the one entry with variants is a laser), so "a combination
  shares its entry's file" is tested by the key function and by the server (`db:<id>--<v1>--<v2>` names the entry's file); the
  start screen's lookup uses the same rule.

## Dated notes (2026-12-23, lead proposal after tester and review; parts B and C, each reversible in one PR)

- **A library the memory names that does not read is as good as missing.** `remembered_tools_missing` also covers a library file with
  a syntax or validation error; the machine opens without it (the scope's "a memory never stops a machine"). `machsim-ctl` does the
  same. The warning is given whenever the memory's library is unusable, also when a flag, the job or the library chosen so far is in
  use, so the start screen's `Open` of a machine whose library is gone says so. Criterion 27 names a missing library; this extends
  it to a broken one.
- **`NewTools` keeps the memory out.** A working copy that was never saved (`NewTools`) is not the remembered library, so the memory
  is not applied to it: `Hello.library.name` is null (criterion 7) and Save is Save as. The memory applies again after a Reload.
- **`Hello.machine_tools.tools_from`** (`flag`, `job`, `chosen`, `memory`, null) is a new field of format 18 (unmerged). The start
  screen needs it to show the library an `Open` of another machine keeps (a flag or the job outranks the memory), and the Tools tab
  uses it for the second MACHINE line ("this run uses ... (from --tools or the scenario)"). A laser has no `machine_tools`, so a
  library pinned on a laser is not known to the start screen; accepted, a laser has no tools.
- **A mill whose file name is not plain ASCII cannot remember tools.** The memory file is named by the machine file's stem and
  `memory_key` accepts only `[A-Za-z0-9._-]` (path safety). Widening it to Unicode letters was not done; instead the listing uses the
  same function (no stray row) and `UseTools` says the file name is the reason, not "a laser has no tools".
- **The start screen's details row stays "saved".** It tells what the machine remembers (a fact); only the drop-down shows what the
  `Open` uses, as the earlier note says. A remembered library that is not in `tools/` is shown in neither.
