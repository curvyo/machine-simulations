# Plan: edit the tool library in the app and save it (part A)

Spec: [specification.md](specification.md), part A only (criteria 1 to 23, each with its dated note of 2026-12-22). Parts B and C are not built; nothing here blocks
them (the working copy, `Library` and the history are whole-library values, `SetSlots` and the memory file can sit next to them). Branch `issue-85a-tool-library-editor`.
Fragen answered 2026-12-22: w9dg B (Save keeps comments, blank lines, key order), h1pd A (read-only while running or held), 9mjm A and svgd A (nothing in part A).

## Affected crates

- `machsim-core`: `config/tool_check.rs` (the one validation function), `config/tools.rs` (reader built on it), `config/tool_out.rs` (`tools_toml`, `tools_toml_into`),
  `stream` (`LibraryValues`, `LibraryInfo`, `SetTools`, `NewTools`, `SaveTools`, `Library`, `Error tools`, `Hello.library`, format 17), `playback` (library in `Hello`).
- `machsim-server`: `library.rs` (working copy, `dirty`, writing under `tools/`), `change.rs` (`SetTools`, `NewTools`, `SaveTools`), `setup.rs` (the working copy replaces the file).
- `machsim-app`: `tools_edit.rs` (state, history, intents), `ui/tool_form.rs`, `ui/tool_library.rs`, the preview (`tool_preview.rs`), screenshot steps.
- Docs: `docs/config-formats.md`, `README.md`, `docs/design-system.md` (keyboard rows), hzak's dated note, specs/README.md (format 17).

## Dependency (justification, goes into the PR)

`toml_edit` 0.25 (MIT OR Apache-2.0), `default-features = false, features = ["parse", "display"]`, workspace dependency used by `machsim-core` only. It is already in
`Cargo.lock` (`toml` and Bevy's tree), is pure (no I/O, no threads) and builds for `wasm32-unknown-unknown`; `cargo deny check` and the wasm build are part of the gate.
The library writer stays one function in `machsim-core`: it is given the old text and the values, and returns the new text (Frage w9dg B).

## Module sizes (CLAUDE.md section 5, justification for the PR)

`machsim-app/src/tools_edit.rs` was 637 lines and is split: the requests about files (Save, Save as, Replace?, Discard, New,
Load, Reload and the guard of other requests) are in `tools_edit/files.rs`; what stays (~500) is the tab's state, selection,
edits, undo and the stream sync. `stock_edit.rs` (517), `model.rs` (656) and `machsim-server/src/setup.rs` (597) grew by the
tools routing, the library state and the library in `Hello`; each already had one responsibility and splitting them mid-spec
would move code the other specs of the same files are changing, so the move is left to the refactorer after the merge.
Parts B and C: `change.rs` is back to ~420 lines (`choose` and its helpers moved to `change_choose.rs`, the memory resolution
to `setup_memory.rs`), `machsim-ctl/src/plan.rs` stays under 500 (`pick_names` moved to `remembered.rs`). `machsim-app/src/ui/setup_column.rs`
(522, was 477) grew by the start screen's Tools drop-down; it is one column of the start screen and the 22 lines over are the
row itself, so it is justified here and left to the refactorer after the merge.

## Tasks

- [x] 1. Validation: `check_library` / `check_tool` in `machsim-core::config`; `parse_tools` is rebuilt on it, so the reader, `SetTools` and the app fields share it. Tests first: the table of criterion 3 through both paths. (3)
- [x] 2. Writer: `tools_toml` (canonical, goldens in `tests/fixtures/tool-library/`) and `tools_toml_into` (format-preserving; golden on the shipped `probe-tools.toml`: one value changed, one tool added, one deleted with the comments directly above it). (2, 19)
- [x] 3. Stream format 17: `LibraryValues`, `LibraryInfo`, the messages, `Error tools`, `Hello.library`, round trips, the format 16 `Hello` failing naming 17 and 16. (1)
- [x] 4. Server working copy: `request.library`, `dirty`, `SetTools` (restart, `Library` only for a title change, nothing for equal values), `NewTools`, the live rules (`Error running` in `running` and `held`). (4, 5, 6, 7, 11)
- [x] 5. Server `SaveTools`: name rule, create-new for `replace: false`, temporary file and rename, `Library` with `available.tools`; `SaveJob` and `SaveSetup` refuse a dirty library, a job follows the new name. (8, 9, 10)
- [x] 6. App state: `ToolsUi` (selection, fields, history of 50, Save, Save as, Replace?, Discard changes?), pure and headless-tested. (12, 13, 14, 15, 17, 18, 20)
- [x] 7. App preview: the selected tool as the spindle's tool with the chip "Preview T<n>", per keystroke, tip lowered by the typed gauge length. (16)
- [x] 8. App UI: the Tools tab (header, list with Add/Copy/Remove, form, errors, read-only state), keys, the dot on the tab label. (12 to 18, 20)
- [x] 9. Guards and cost: the `std::fs` write scan of `machsim-app/src`, wasm build, CPU-time test with 99 tools. (22, 23)
- [x] 10. Docs and screenshots: `docs/config-formats.md` (keys test still passes), README, design-system keys; the PNGs listed in the report. (21)

## Validation approach

Core logic test-first (table tests, golden files, round trips); server tests against the recorded run and the grblHAL stand-in; app logic headless as in b9zd;
the ignored screenshot suite for the pictures. Full gate once as is and once with `firmware/` moved away (the CI runner has no built firmware).

## Proposals (vetoable at the demo)

- `Hello.library.comments` is dropped: Frage w9dg B made it unnecessary (criterion 19, dated note).
- `LibraryValues` reuses `ToolInfo` for a tool (same keys as the file); a tool name is `Option<String>` on the wire and required by the check.
- Criterion 22 as built: the scan of `machsim-app/src` allows the app's own files besides `recent_file.rs` and `screenshot*.rs`: the private run folder and
  the log of the server the app starts (`server_child.rs`, `server_host.rs`, `server_log.rs`, spec s9ke part A) write files today; none of them is the config folder.
- Criterion 4's gauge example (40 to 45) is tested with `hobby-tools` from 0 to 5 mm: with `probe-tools` the lowered tip is cut off by the bottom of the default stock
  and the depth cannot be seen; the 5 mm difference and the rule file (T2 625 steps higher at 250 steps per mm) are checked.
- Criterion 6's rule-file test reads two runs of the live stand-in (before and after `SetTools`) instead of a hand-written rule file.
- The screenshot of the read-only tab is a live run held at its first tool change (`m0-change.nc`): the stand-in finishes a `running` program before the software
  renderer is idle, so a picture of `running` is not reproducible; `running` and `held` are the same read-only state (headless test).
- The Discard changes? row of a request from the start screen or the machine choice is drawn in the Tools tab (the tab is shown when it is asked).
  (2026-12-23, s9ke part C: the guard for the start screen's Open never ran, the start plugin consumes that request first; the question for
  an Open or a machine switch is now drawn in the start screen's footer, the sheet covers the Tools tab.)
- The server text of a validation error is `T<n> <key>: is <value>; allowed: <rule>`, the file reader's text stays as ed3f has it.

# Plan: the machine remembers its library and its slots (parts B and C)

Spec: [specification.md](specification.md), parts B (criteria 24 to 33) and C (criteria 34 to 39), each with its dated notes. Branch `issue-85bc-machine-tools`.
Part A is merged (PR #99, stream format 17). Fragen: 9mjm A (answered 2026-12-22, "Use for this machine" is checked by default). Stream format 18
("next free at merge", `specs/README.md`): `Hello.machine_tools`, `Available.machine_tools`, `Open.tools`, `SaveTools.use_for_machine`, `UseTools`,
`ForgetTools`, `SetSlots`, `MachineTools`, the warnings `remembered_tools_missing`, `remembered_file_invalid`, `remembered_slot_unknown`.

## Affected crates

- `machsim-core`: `config/machine_tools.rs` (file reader and writer, the key of a machine, the one function `resolve_tools`), `changer.rs` (the slot overlay),
  `stream` (types, messages, format 18), the warning codes.
- `machsim-server`: `memory.rs` (read, write, delete, list the memory files), `setup.rs` (the memory in `Setup::load`: names, changer, warnings, `Hello.machine_tools`),
  `change.rs` (`choose` brings the machine's library), `change_tools.rs` (`SaveTools.use_for_machine`, `UseTools`, `ForgetTools`, `SetSlots`), `open.rs` (`Open.tools`),
  `args.rs` and `scenario.rs` (`--print-scenario` and `SaveSetup` print what the memory chose).
- `machsim-ctl`: `plan.rs` (`pick_names` calls the same core function and reads the memory; writes nothing).
- `machsim-app`: `model.rs` (fold), `tools_edit.rs` and `tools_edit/files.rs` (use, forget, check box, slots in the same history), `ui/tool_machine.rs`
  (the MACHINE section and the magazine rows), `ui/tool_library.rs` (the check box), the start screen (Tools row, Tools drop-down, `Open.tools`), screenshot steps.
- Docs: `docs/config-formats.md` ("Machine tools"), `README.md` (Tools tab), `docs/design-system.md` (nothing new), `specs/README.md` (format 18), hzak/a9j7 notes.

No new dependency (`cargo tree --color never` of the app is unchanged; `toml_edit` was added in part A).

## Tasks

- [x] 1. Core: `parse_machine_tools`, `machine_tools_toml`, the six error fixtures with line and column, `memory_key` for file, built-in, `db:` entry and combination, a laser and path-escaping names; `resolve_tools` with the precedence table. (24, 25, 26)
- [x] 2. Core: the slot overlay on `Changer` (`with_slots`, `slots_differing`), the slot limits of the reader. (34, 35, 38)
- [x] 3. Stream format 18: the types and messages, round trips, a format 17 `Hello` failing naming 18 and 17. (1 of part A as the format rule; 28 to 33, 36)
- [x] 4. Server memory files: read (`valid`, `invalid`, `absent`), write (folders, temporary file, rename), delete, list; `Hello.machine_tools`, `Available.machine_tools`, the three warnings. (25, 27, 31, 35)
- [x] 5. Server precedence: `Setup::load` and `choose` apply `resolve_tools`; `--machine`, `Configure`, `Open`, scenario, `--print-scenario`, `SaveSetup`; the job values do not carry the remembered name. (26, 32 server side)
- [x] 6. `machsim-ctl run` uses the same function, equality table with the server. (26)
- [x] 7. Server `UseTools`, `ForgetTools`, `SaveTools.use_for_machine`, `Open.tools`. (28, 29, 30, 32)
- [x] 8. Server `SetSlots`, the slots in the memory file (`[[slot]]` only for the differing ones), the reload rules. (34, 36, 38)
- [x] 9. App model and `ToolsUi`: fold, Use, Forget, the check box (checked), slot edits in the history of library edits, Discard for slots. (33, 37)
- [x] 10. App UI: the MACHINE section, the Save as check box, the Magazine rows with the drop-down, the start screen's Tools row and drop-down, `Open.tools`. (32, 33, 37)
- [x] 11. Reference case: `volksfraese-vf1` and `db:unclephil-volksfraese-vf1` each remember their own library (server acceptance test). (25, 26, 28)
- [x] 12. Docs: `docs/config-formats.md` "Machine tools" (the keys test), README, specs/README (18), spec status; screenshots listed in the report. (39)
- [x] 13. Gate: green once as is and once with `firmware/` moved away (2121 tests each); the ignored suite with `--no-fail-fast`: 296 passed.

## Validation approach

Core logic test-first (reader table of the six faults, key table, precedence table, overlay); server tests against recorded runs (no firmware needed) in a temporary config folder;
app logic headless as in part A; the ignored screenshot suite for the pictures, each looked at against the UX notes.

## Proposals (vetoable at the demo)

- `Hello.machine_tools` is `{ key, tools, slots, slots_dirty }`: `key` is the memory file's key (`hobby-router`, `db/<id>`, `generic-3axis`), `tools` the remembered library or null, `slots`
  the remembered assignment of the magazine (the machine file's slots with the remembered ones laid over; empty for a manual machine), `slots_dirty` true while the assignment in force differs from it.
- `MachineTools { machine_tools, available }` carries the same object and the refreshed `Available.machine_tools`.
- A memory is applied at three places that are one function: `Setup::load` (the library of a request that names none), `choose` (a machine change drops a library that was only chosen so far when the new
  machine remembers one), and the server and `machsim-ctl` start (the flag pins). A request pins a library when the flag or the scenario named it (`Request.tools_pinned`).
- The edited job values never carry a remembered name: `job.values.tools` is what a flag, a job file or an edit named, so a job saved from a remembered library does not pin it.
- The start screen has no Tools drop-down today (s9ke part B left tools to the Job tab); this part adds one row to the setup column, for a mill, that shows the library the Open will use and lets the customer pick another for this Open.
- Forget and Use do not restart the run. After Forget the assignment in force stays as it is and shows as unsaved (`slots_dirty`) when it differs from the machine file.
- A `[[slot]]` entry of the memory file for a slot the magazine lacks is a warning (`remembered_slot_unknown`) and is dropped when the file is written again.

