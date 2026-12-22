# Edit the tool library in the app and save it for the machine

Status: In progress (part A; Ready for parts B and C; Fragen answered by the customer 2026-12-22: w9dg B, h1pd A, 9mjm A, svgd A; stream format 17 planned, "next free at merge")
Priority: Should
Origin: Customer (issue #85, 2026-12-17: "Is it planned that the tool library can be edited from the app? It would have to be
saved somehow, matching the mill."). Proposals: the field list and labels, `SetTools` as a whole-library message, the canonical
file written by Save, the preview rule, the memory file `machine-tools/<key>.toml` and its keys and precedence, `UseTools` and
`ForgetTools`, the slot overlay, the reload rules, the keys

Issue: https://github.com/curvyo/machine-simulations/issues/85. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on (all Done): [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (tool library format and its
validation, changer slots, `Configure`/`Reload`), [n030](../n030-tool-length-sensor/specification.md) (`gauge_length`, the tip is
machine Z minus it), [hzak](../hzak-job-setup-in-the-app/specification.md) (job save through a temporary file and a rename, whole
values per `SetJob`, undo, the Tools tab, restart rules), [2vw2](../2vw2-sender-mode-and-server-file/specification.md) part C
(`SaveSetup { name, replace }`, "Replace?"), [s9ke](../s9ke-one-start-and-machine-picker/specification.md) part B (`Open`, the
start screen), [95sn](../95sn-machine-catalog-from-the-open-database/specification.md) and
[mr92](../mr92-table-travel-and-database-update/specification.md) (`db:<id>` machines, combinations).
Decisions: [adrs.md](adrs.md). UX: [ux-notes.md](ux-notes.md).

## Goal

The customer fixes a tool without leaving the app: the 6 mm cutter turns out to be 8 mm, T2 sticks out 35 mm and not 32.5, a V-bit
is missing. He changes the numbers in the Tools tab, sees the cutter in the 3D view change as he types, and presses Save. The file
`<config>/tools/<name>.toml` is written by the server, as jobs and setups are. The library then belongs to his machine: the next
time he picks "Uncle Phil Volksfräse VF1" (or a machine file) on the start screen, its tools are there, and so are the slots of its
magazine.

## Users

- A maker whose mill has tools that differ from the shipped examples and who does not want to hand-edit TOML.
- A Curvyo developer who pins a library by name in CI; nothing he pins changes (files, flags and jobs win over what a machine remembers).

## What exists today (read from the code and docs on `main`, a3e3958; not run)

- A library is `tools/<name>.toml` (`format_version = 1`, `name`, `[[tool]]` with `number`, `name`, `kind`, `diameter`, `angle`,
  `flutes`, `length` (cutting length), `gauge_length`; `machsim-core::config::tools::parse_tools`, limits in the file's constants).
  The Tools tab (`L`) lists the tools read-only (`machsim-app/src/ui/tool_list.rs`) and the magazine's slots; the Setup drop-down
  picks a library by name (`Configure { tools }`), `R` reloads.
- A library is named by a flag, a job (`tools`) or a scenario; a machine file has no library. `db:<id>` machines are compiled in
  (spec 95sn), have a manual changer and no library. Nothing remembers "this machine uses these tools".
- The server writes `jobs/<name>.toml` (`SaveJob`) and `scenarios/<name>.toml` (`SaveSetup { name, replace }`), both through a
  temporary file and a rename; the app writes nothing into the config folder. Spec hzak lists editing machine, tool library
  or material files from the app as out of scope; this spec lifts that for tool libraries only.
- The stream is format 16 (`FORMAT_VERSION`, `machsim-core/src/stream/mod.rs`).

## Parts (each is a demo; build in this order)

- **Part A: edit and save a library.** Tools tab with add, copy, remove, the fields, validation, the cutter as preview, undo, Save
  and Save as with "Replace?". Messages `SetTools`, `NewTools`, `SaveTools`, `Library`, `Error tools`; stream format 17. Demo:
  `machsim-server --events tests/fixtures/3axis-lines.events.txt.gz --machine hobby-router --tools hobby-tools`, `machsim-app`,
  Tools tab, select T2, change the diameter 3 to 4 (the cutter grows while typing, the cut in the stock is wider after Enter), Save as
  `my-tools`, then `config/tools/my-tools.toml` has the 4 mm tool and `--tools my-tools` loads it.
- **Part B: the machine remembers its library.** The memory file `machine-tools/<key>.toml`, the precedence, `UseTools`,
  `ForgetTools`, `SaveTools { use_for_machine }`, `Open.tools`, the start screen. Demo: save `my-tools` for the VF1 (a `db:` machine),
  stop the server, start `machsim-app`, pick the VF1 on the start screen: the Tools drop-down says `my-tools`, Open, the tab lists
  its tools.
- **Part C: the changer's slots.** Slot assignment of a magazine machine, edited in the Tools tab and remembered in the same file.
  Demo: `atc-router`, slot 3 gets T5, Use for this machine, restart, the rack shows T5 in slot 3 and `T5 M6` goes to slot 3.

## Scope

In:

- **Fields** (Proposal; the file's keys, nothing new): Number (`number`), Name (`name`), Kind (`kind`: flat, ball, V), Diameter
  (`diameter`), Angle (`angle`, V only), Flutes (`flutes`, optional), **Flute length** (`length`, the cutting length, optional,
  shown not simulated), **Gauge length** (`gauge_length`, default 0). The customer's "total length" is the gauge length: the length
  from the spindle's gauge line to the tip, the one number that moves the tip in the simulation (spec n030). A separate overall
  length would be a new key that nothing uses (Frage svgd, default: none). The library's own name (`name`, the title in the
  panel) is editable too.
- **Validation** is ed3f's, one function in `machsim-core::config::tools` used by the file reader, by the server for `SetTools`
  and by the app for its fields: number 1 to 99 each once; diameter above 0 and at most 100 mm; angle 10 to 170 degrees, V only and
  then required; flutes 1 to 20; flute length above 0 and at most 500 mm; gauge length 0 to 500 mm; at least one tool. Added by this
  spec (Proposal, stricter than ed3f for what the app writes): a tool name is 1 to 64 characters without control characters, the
  library title likewise. The texts are ed3f's, without file and line: `T<n> <key>: <what is wrong>`. The server validates again
  and answers `Error tools` with the same text.
- **Whole library per `SetTools`.** As `SetJob`: the client sends all values, the server validates and answers with the effect;
  the server holds the working copy and its `dirty` flag. The file on disk changes only at `SaveTools`.
- **Reload rules** (Proposal): the working copy drives the run before it is saved.
  - Recorded run: a change restarts the playback at 0 with the same recorded path and fresh stock (as `SetJob`); the path never
    moves, so a longer gauge cuts deeper along the same path and a wider tool cuts wider.
  - Live run in `setup`, `ended` or no run: the firmware restarts with the new rule file (gauge lengths) and fresh stock, as
    `SetJob` does in `setup`.
  - Live run `running` or `held`: `Error running` "stop the run to change the tools" and the tab is read-only (Frage h1pd,
    default A); a library can still be copied with Save as.
  - `Configure`, `Reload`, `Open` and `NewJob` replace the working copy by what the files say; the app asks "Discard changes?"
    first when `dirty`. Nothing watches the files (ed3f); a file edited in a text editor is read by `Reload` only.
  - `SaveJob` and `SaveSetup` refuse while the library is `dirty` or never saved: `Error save` "the tool library has unsaved
    changes: save it first", because the file they would name does not hold what the run uses.
  - Slots and a job's `start_tool` and mounts name tool numbers, not tools; changing or removing a number does not renumber them
    (the existing warnings `unknown_slot_tool` and `unknown_tool` show what no longer matches).
- **Save** (`SaveTools { name, replace, use_for_machine }`): `<config>/tools/<name>.toml` through a temporary file and a rename,
  name rules of jobs (`[a-z0-9][a-z0-9_-]{0,63}`), no path leaves the folder. The file is written by one function in
  `machsim-core` from the values: `format_version = 1`, `name`, tools in number order, keys in the order of
  `docs/config-formats.md`, optional keys only when set, `gauge_length` only when above 0. Comments and the layout of a
  hand-edited file are not kept (Frage w9dg, default A: the app says so before replacing a file that had comments).
  (2026-12-22, lead: the customer answered Frage w9dg **B**. Save keeps the comments and the layout of the file it replaces: it
  edits that file's document with a format-preserving TOML editor (`toml_edit`, MIT OR Apache-2.0, already a dependency of
  `toml`), changing only the keys whose values changed, adding new tools and removing deleted ones; a file that did not exist is
  written canonically as above. The writer stays one function in `machsim-core`, given the old text and the values.)
  `replace: false` creates the file with create-new semantics and answers `Error save` ending in "the file exists" when it is
  there, also when it appeared after the app's last `Hello`; the app then asks "Replace?" (the same row as for a name its
  `available.tools` already holds). Save on the library's own file sends `replace: true` without a question.
- **Preview**: while the Tools tab is shown, a row is selected and the run is not moving (recorded and paused, or live `setup`,
  `ended`, no run), the 3D view shows the selected tool as the spindle's tool, drawn as the run draws a tool and marked "Preview";
  typing in a field changes it per keystroke when the value is valid; nothing is sent until the field commits.
- **Undo**: Ctrl+Z and Ctrl+Shift+Z (Ctrl+Y) on the shown tab's values, own history of at most 50 steps, one `SetTools` per step.
- **The library belongs to the machine** (part B): the memory file, below. **Slots** (part C).
- **The memory file** (Proposal; `format_version = 1`, additive keys later; the machine file stays untouched):

  ```toml
  format_version = 1
  tools = "my-tools"          # a name in tools/ (required)

  [[slot]]                    # part C, optional; only slots the customer changed from the machine file
  slot = 3
  tool = 5
  ```

  Where: `<config>/machine-tools/<stem>.toml` for `machines/<stem>.toml`; `<config>/machine-tools/generic-3axis.toml` for the
  built-in machine; `<config>/machine-tools/db/<id>.toml` for `db:<id>`, where `<id>` is the entry id, so every variant combination
  `db:<id>--<v1>--<v2>` of an entry shares one file (the tools stay when the module changes). A laser has no tools and no file.
  Errors are one line `<file>:<line>:<column>: <what is wrong>` as in every file. A memory file never stops a machine from
  opening: a broken file or a missing library is a warning and the machine runs as if nothing was remembered.
- **Precedence of the library** (Proposal): `--tools` flag, then the job's `tools`, then what `Configure`/`Open` named, then the
  machine's remembered library, then (today's behaviour) the library chosen so far, then the built-in (no library). A flag, a job
  or a scenario that names a library is never overridden, so pinned CI runs are unchanged. The scenario's order (flags, file,
  job's names, built-ins) gets the memory before the built-ins.
- **Docs**: `docs/config-formats.md` ("Tool library": written by the app, the canonical form; new section "Machine tools"; the
  precedence line), `README.md` (the Tools tab), the sentence in hzak's out-of-scope list is answered by a dated note in
  hzak's `specification.md`.

Out:

- Editing machine files (travel, changer kind, rack, setter, plate), material files and jobs' tool-change mounts here; a new machine
  from the app; a tool in the catalog's database (`machine-database` has no tools).
- Tool data the simulation does not use (holder, material, feeds and speeds, wear, a tool picture), a tool's total length as a new key
  (Frage svgd), importing a library from Fusion 360, Carbide Create or LinuxCNC `tool.tbl`, exporting one.
- Preserving comments of a hand-edited file (Frage w9dg), detecting that a file changed on disk since it was loaded (jobs have the same
  window), a file watcher, editing while a live run runs (Frage h1pd), a different library per variant of a catalog machine, a
  library per material or per job in the app (a job still names its own).
- Deleting or renaming library files from the app (`ForgetTools` deletes only a memory file), a slot count or a rack position change.

## Acceptance criteria

Expected values come from this spec, ed3f, n030 and hzak, not from the code. Server tests use the grblHAL stand-in where a live run
is needed; app tests run headless as in b9zd. Fixtures: `tests/fixtures/tool-library/` (valid and invalid libraries, the written
files as goldens, memory files). Waits are at most 200 ms for a message the server answers without a restart.

Part A: edit and save a library

1. Given `hobby-tools` loaded on a recorded run, then `Hello.library` is `{ name: "hobby-tools", title: "Hobby tools", dirty:
   false, comments: false }`; given `probe-tools` (its file has a `#` line) `comments` is true; given no library it is null. Every
   format 17 message of this spec round-trips (one line each), and a format 16 `Hello` fails naming 17 and 16 (b9zd criterion 2).
2. Given the values of `hobby-tools`, `atc-tools`, `probe-tools` and a V-bit with every key, when `tools_toml` writes them and
   `parse_tools` reads the text, then the values are equal; the text starts `format_version = 1`, has the tools in number order, the
   keys in the order of `docs/config-formats.md`, `angle` only on a V, an unset optional key absent and `gauge_length` only above 0;
   the three shipped files' written forms equal the goldens in `tests/fixtures/tool-library/`.
3. Given a table of cases, each fed once to `parse_tools` (as a file) and once to `SetTools`: number 0, 100 and a duplicate;
   diameter 0 and 100.5; V without angle; angle 9, 171 and on a flat tool; flutes 0 and 21; flute length 0 and 500.1; gauge length -1
   and 500.1; no tool; a tool name empty, of 65 characters and with a line break; a title empty and of 65 characters; then both name
   the same key and the same limit, `SetTools` answers `Error tools` with `T<n> <key>: <what is wrong>` (title: `name: ...`), and
   the working copy and the run stay as they were (the next `Hello` is unchanged).
4. Given a recorded run on `3axis-lines` with `hobby-tools` and `SetTools` that changes T1's diameter 6 to 10, then the server sends
   `Hello` (`library.dirty` true, T1 10 mm), `Reset`, a whole-grid `StockDelta` and `State` paused at 0, and playing to the end
   removes more material than the unchanged library did; given gauge length 40 to 45, the tip is 5 mm lower (machine Z minus 45,
   within 0.001 mm) and the cut is deeper by that amount.
5. Given `SetTools` that differs from the working copy only in the library title, then the server sends one `Library` message
   (`dirty` true) and no `Reset`; given values equal to the working copy, then it sends nothing.
6. Given a live run in `setup` and `SetTools` with T2's gauge length 35, then the firmware restarts, the rule file has 35 for T2
   (n030), `Hello` has fresh stock; in `running` and `held` `SetTools` and `NewTools` answer `Error running` ("stop the run to change
   the tools") and nothing changes (Frage h1pd, default A); in `ended` it works as in `setup`.
7. Given `NewTools`, then the working copy is one tool, T1 flat 6 mm named "Flat end mill 6 mm", title "New library", `library.name`
   null, `dirty` true, and the run restarts as in criterion 4; with no library loaded (built-in), `NewTools` is the only way to
   start editing and `SetTools` before it answers `Error tools` "no library: start one with New".
8. Given `SaveTools { name: "my-tools", replace: false }` with no such file, then `<config>/tools/my-tools.toml` exists with the
   text of criterion 2, no temporary file is left, the server sends `Library` (name `my-tools`, `dirty` false, `comments` false)
   with `available.tools` sorted and listing it, no `Reset` follows, and `Configure { tools: "my-tools" }` loads equal values;
   given the names `../x`, `My Tools`, an empty name and 65 characters, then `Error save` names the rule and no file is written;
   given an unwritable folder, then `Error save` with the system's reason and the copy stays dirty.
9. Given `my-tools.toml` exists, then `SaveTools { name: "my-tools", replace: false }` answers `Error save` ending in "the file
   exists" and the file is byte for byte unchanged, also when the file was created after the last `Hello` (the test creates it
   in between); `replace: true` writes the new text; Save under the library's own name sends `replace: true`.
10. Given the working copy is `dirty` or has no name, then `SaveJob` and `SaveSetup` answer `Error save` "the tool library has
    unsaved changes: save it first" and write nothing; given it is saved and a job names a library, then `SaveJob` writes the job
    with `tools = "<name>"`; given Save as another name, the job's `tools` becomes that name and the job is `dirty` (hzak).
11. Given a `dirty` copy and `Reload`, `Configure` or `Open`, then the working copy is what the files say and `dirty` is false.
12. Given a Tools tab with `Hello` of criterion 1, then the list has one row per tool in number order (silhouette, number, size, name as
    today) and the selected row opens the form under the list: Number, Name, Kind (flat, ball, V with silhouettes), Diameter,
    Angle (only for V), Flutes, Flute length, Gauge length, each with its unit (mm, degrees); numbers in the shortest form up to 3
    decimals; an unset optional field is empty; the header has the library choice, New, Save and Save as.
13. Given a field edit and Enter or leaving the field, then exactly one `SetTools` is sent with the whole library; Esc restores
    the field; given an invalid value, then the field shows the limit text in the error colour, nothing is sent and no other field
    changes; given a number that another tool has, then "T3 exists" and nothing is sent; given a new number, then the row moves to its
    place in the order and stays selected.
14. Given Kind changed to V, then Angle appears with 60 and the same `SetTools` carries it; given V changed to flat or ball, then the
    angle is dropped; given an unset Flutes field edited to 3, then the tool has `flutes` 3, and emptied again it has none.
15. Given Add (button or `Insert`), then a flat 6 mm tool named "Flat end mill 6 mm" gets the lowest free number from 1 and is
    selected; Copy (button or Ctrl+D) copies the selected tool to the lowest free number with " copy" appended to the name
    (cut to 64 characters); Remove (button or `Delete`) removes the selected tool and selects its neighbour; Remove is disabled
    for the only tool ("a library needs a tool"); Add and Copy are disabled with 99 tools ("all 99 numbers are used"); each is one
    `SetTools` and one undo step.
16. Given the Tools tab shown, a row selected and the run paused at 0 (recorded) or in `setup` (live), then the 3D view's spindle tool
    is the selected tool drawn like a run's tool, with the chip "Preview T<n>"; given the diameter field with the text `8` typed and
    not committed, then the preview already has 8 mm and no message was sent; given `8x`, the preview keeps 8 mm and the field is
    red; given a Gauge length typed 40 to 45, then the drawn tip is 5 mm lower (within 0.01 mm) before any message; given Esc in
    the list, another tab or no selection, then the preview is gone; given the run playing, `running` or `held`, then there is
    no preview and the cutter is the run's tool.
17. Given three edits, then Ctrl+Z three times sends three `SetTools` that restore the earlier values in turn, Ctrl+Shift+Z or
    Ctrl+Y redoes, a new edit clears the redo steps, the history holds 50 steps, and `Configure`, `Reload`, `Open` and `NewTools`
    clear it; undo acts on the tab that is shown (Tools: the library, Job: the job, as hzak criterion 19) and not while a field
    has focus.
18. Given Save (Ctrl+S, Tools tab shown) with a named library, then one `SaveTools` with `replace: true` is sent; Save as
    (Ctrl+Shift+S) opens an inline name field (Enter saves, Esc cancels, the rule under the field only when the name breaks it);
    given a name that `available.tools` holds, or `Error save` ending in "the file exists", then the row "Replace `my-tools`?"
    [Replace] [Cancel] and nothing is written before Replace; given a library without a name, Save behaves as Save as; the library
    choice shows a dot after the name while `dirty`; Save is disabled while clean.
19. Given `library.comments` true and Save, then the row says "Comments in the file are not kept" before the write and Save
    needs one click on Replace (Frage w9dg, default A).
    (2026-12-22, lead: replaced by the customer's answer B. Given the shipped `probe-tools.toml` with its comment, one tool's
    diameter changed and Save, then the written file differs from the old one only in that value's text: every comment, blank
    line and key order is the same; given a new tool, then it is appended after the last tool in the file's style; given a deleted
    tool, then its table and only the comments directly above it go. No "Comments are not kept" row; `library.comments` is not
    needed.)
20. Given a `dirty` library and a choice of another library, New, `R`, Open or another machine, then an inline "Discard changes?"
    [Discard] [Cancel] appears and nothing is sent until Discard; Esc cancels. Given a live run `running` or `held` or a
    `SaveJob` refused as in criterion 10, then the form fields are disabled with the tooltip "stop the run to change the tools" or the
    refusal text with a [Save library] button that saves and then sends the refused request again.
21. Given `docs/config-formats.md`, then the Tool library section says the app writes the file and how, and the test of ed3f
    criterion 1 (every documented key occurs in a shipped file or a fixture) still passes.
22. Given the workspace, then `tools_toml`, the validation and every other new type of this spec live in `machsim-core` without I/O
    and build for `wasm32-unknown-unknown`; `machsim-server` is the only crate that writes under the config folder; a test lists the
    `std::fs` write calls of `machsim-app/src` and finds none outside `recent_file.rs` and `screenshot*.rs`.
23. Given a recorded run at `Speed max` with a library of 99 tools, then streaming takes at most the thread CPU time ceiling of
    ed3f criterion 22 (the library costs a lookup per tool change, nothing per event).

Part B: the machine remembers its library

24. Given the memory file of the Scope, then `parse_machine_tools` returns `tools` and the slots; given one fixture each for
    a missing `tools`, a library name that breaks the name rule, an unknown key, a wrong type, `format_version = 2` and a syntax error,
    then exactly one error `<file>:<line>:<column>: <what is wrong>` with the line of the key (of the table header for a missing key);
    `machine_tools_toml` writes the text and the reader returns equal values.
25. Given `machines/hobby-router.toml`, `db:sienci-longmill-mk2-30x30`, a mill combination `db:<id>--<v1>--<v2>` (a catalog fixture),
    the built-in machine and a laser, then the memory files are `machine-tools/hobby-router.toml`,
    `machine-tools/db/sienci-longmill-mk2-30x30.toml`, `machine-tools/db/<id>.toml` (the combination shares its entry's file),
    `machine-tools/generic-3axis.toml`, and none for the laser (`Hello.machine_tools` null; `UseTools` answers `Error unsupported` "a
    laser has no tools"); no machine name can make a path leave the folder.
26. Given `machine-tools/hobby-router.toml` with `tools = "hobby-tools"`, then: `--machine hobby-router` alone uses `hobby-tools`;
    `--tools probe-tools` wins; a job with `tools = "atc-tools"` wins; `Configure { machine: "hobby-router" }` from another machine
    brings `hobby-tools`, `Configure { machine, tools: "probe-tools" }` brings `probe-tools`; a machine without a memory file keeps the
    library chosen so far (today's behaviour); a scenario with `machine = "hobby-router"` and no `tools` uses `hobby-tools`; and
    `--print-scenario` prints `tools = "hobby-tools"` so the printed file gives the same `Hello`. `machsim-ctl run` and
    `machsim-server` give the same result for the same arguments (one function in `machsim-core`, this table is its test).
27. Given a memory file that names a library `gone` that does not exist, then the machine opens with no library from the memory and
    `Hello.warnings` has `remembered_tools_missing` naming the memory file and `gone`; given a memory file with a syntax error,
    then it is ignored and `Hello.warnings` has `remembered_file_invalid` with the one-line error of criterion 24; neither stops
    `--machine`, `Configure` or `Open`; the dump's `warnings` may carry both kinds (kjrm, `format_version` stays 1).
28. Given a saved, clean library `my-tools` in use on `db:sienci-longmill-mk2-30x30` and `UseTools`, then
    `machine-tools/db/sienci-longmill-mk2-30x30.toml` exists (folders created, temporary file and rename), the server sends
    `MachineTools` (key, `tools` `my-tools`) and no `Reset`, and a fresh server with `Open { machine }` of that machine has `my-tools`;
    given a `dirty` or never saved library, then `Error save` "save the tool library first"; given no library, then `Error save` "no
    tool library to remember"; given an unwritable folder, `Error save` with the system's reason.
29. Given `ForgetTools` with a memory file, then it is deleted and `MachineTools` carries null; without a file it answers the same
    and no error; no other file is touched.
30. Given `SaveTools { name, replace, use_for_machine: true }`, then the library file and the memory file are both written, in that
    order, `Library` and `MachineTools` follow; given the library write fails, then no memory file is written; given the memory write
    fails, then the library stays saved and `Error save` says "the library was saved; remembering it failed: <reason>".
31. Given the memory files `hobby-router`, `db/sienci-longmill-mk2-30x30`, then `Available.machine_tools` lists `{ machine:
    "hobby-router", tools: "hobby-tools" }` and `{ machine: "db:sienci-longmill-mk2-30x30", tools: "my-tools" }` sorted by machine;
    a file with an error is left out.
32. Given the start screen with `Available.machine_tools` and the row `hobby-router` selected, then the Tools drop-down shows
    `hobby-tools` and the details have the row "Tools  hobby-tools  `saved`"; given a row of an entry with variants, then its entry's
    library; given a machine without memory, then the drop-down shows the current choice as today and no Tools row; given a laser,
    neither; given another library picked in the drop-down, then Open carries `tools` of that pick, otherwise `Open` carries none and
    the server applies criterion 26; `Open { tools: "nope" }` answers `Error config` (as `Configure`) and the old run stays.
33. Given the Tools tab of a mill, then the header line says "VF1 library: `my-tools` (remembered)" or "not remembered" and shows
    [Use for this machine] (enabled when the library is saved, clean and not the remembered one) and [Forget] (when remembered);
    the Save as row has the check box "Use for this machine", checked (Frage 9mjm, default A), not shown for a laser; each button
    sends one message; the line follows `MachineTools`.

Part C: the changer's slots

34. Given a memory file with `[[slot]] slot = 3, tool = 5` and `atc-router`, then `Hello.changer.slots` has slot 3 with tool 5 and
    the other five as the machine file has them; the rack's slot 3 marker shows the tool shape and diameter of T5 (ed3f criterion
    25); `T5 M6` gives `ToolChange.slot` 3 and no `not_in_magazine`.
35. Given `[[slot]]` entries with a slot twice, slot 0 or 100, or tool 0 or 100, then criterion 24's errors; given a `slot` the
    machine's magazine does not have (slot 9, or any slot on a manual machine), then the warning `remembered_slot_unknown` names
    the file and the slot, that entry is ignored and the machine opens.
36. Given `SetSlots { slots }` (the whole assignment of the magazine), then the working copy of the assignment changes and the run
    restarts as in criterion 4 (a live run in `running` or `held`: `Error running`); `Hello.machine_tools.slots_dirty` is true
    while it differs from what was loaded; a slot the magazine lacks or a tool outside 1 to 99 answers `Error tools` naming it; a tool
    that the library lacks is accepted and `unknown_slot_tool` shows (ed3f criterion 5).
37. Given a magazine machine, then the Tools tab's Magazine section lists each slot with a tool drop-down (number, size, name of the
    library's tools); choosing one sends one `SetSlots`; a tool the library lacks shows "T9 not in library" in the warning colour;
    Ctrl+Z and Ctrl+Shift+Z undo and redo slot edits in the same history as the library edits; a manual machine has no section.
38. Given a changed assignment and `UseTools`, then the memory file has `[[slot]]` for the slots that differ from the machine file and
    none for the others, `slots_dirty` is false afterwards and `ForgetTools` removes them with the library; given an assignment equal
    to the machine file's, then no `[[slot]]` is written. `Configure`, `Reload` and `Open` of another machine drop an unsaved
    assignment (the app asks as in criterion 20).
39. Given `docs/config-formats.md`, then "Machine tools" documents the file, its place, the keys, the precedence and the warnings, and
    the keys test of criterion 21 covers them.

## Fragen

**Frage w9dg (COMMENTS)**: Save writes a canonical file; a hand-edited library loses its `#` comments (the shipped
`probe-tools.toml` has one) and its layout. Options: A) canonical rewrite; the app says "Comments in the file are not kept" and asks
once before replacing a file that had comments; B) keep comments and layout with a format-preserving TOML editor (`toml_edit`,
MIT/Apache-2.0; more code, harder tests, unchanged keys keep their text). Recommendation A (hzak chose the same for jobs and
rejected rewriting hand-edited TOML for machine and material files). Default: A.
**Answer (customer, 2026-12-22): B.** Comments and layout are kept (see Save and criterion 19).

**Frage h1pd (RUNNING)**: A live run in `running` or `held` has written the tool lengths to the firmware's rule file. Options:
A) the tab is read-only until Stop or the end of the run (as `SetJob`); B) edits are allowed and apply at the next Start or `Open`
(the run keeps the old values; the tab shows "applies at next start"). Recommendation A (one rule for every setup value; B needs a
second copy of the library for the run). Default: A.
**Answer (customer, 2026-12-22): A.**

**Frage 9mjm (REMEMBER)**: Should "Use for this machine" be checked when the customer saves a library with Save as? Options: A)
checked (a library saved while a machine is open is usually that machine's; one click does both); B) unchecked (the memory is only
written by the explicit button). Recommendation A. Default: A (one click; the line in the Tools tab shows what is remembered and
Forget undoes it).
**Answer (customer, 2026-12-22): A.**

**Frage svgd (TOTAL LENGTH)**: The customer's wish lists "flute and total length". The file has the flute length (`length`) and the
gauge length (`gauge_length`, spindle gauge line to tip). Options: A) no new key; the gauge length is the total length that matters
and the form labels the two "Flute length" and "Gauge length"; B) add an optional `overall_length` (shown, not simulated, like the
flute length; a format change of the library file, still `format_version = 1` as it is optional). Recommendation A (a number nothing
uses is a trap: it will be taken for the tool length offset). Default: A.
**Answer (customer, 2026-12-22): A.**

## UX notes

In [ux-notes.md](ux-notes.md) (ux-engineer, 2026-12-22).

## Links

Requirements: [docs/config-formats.md](../../docs/config-formats.md), [docs/design-system.md](../../docs/design-system.md).
Issue: #85. PR: (not yet).
