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
edits, undo and the stream sync. `stock_edit.rs` (517), `model.rs` (656) and `machsim-server/src/setup.rs` (570) grew by the
tools routing, the library state and the library in `Hello`; each already had one responsibility and splitting them mid-spec
would move code the other specs of the same files are changing, so the move is left to the refactorer after the merge.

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
- The server text of a validation error is `T<n> <key>: is <value>; allowed: <rule>`, the file reader's text stays as ed3f has it.
