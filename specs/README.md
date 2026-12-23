# Feature specs

One folder per feature: `specs/<id>-<slug>/`, `<id>` a random 4-character id from
`scripts/new_id.py`. Files: `specification.md` (product owner), `adrs.md` (architect), `ux-notes.md`
(UX, if UI), `plan.md` (implementer). Same convention as Curvyo's `specs/README.md`.

## Status values

The `Status:` line in a spec's own `specification.md` is the only place where its status is
recorded; there is no feature list. The first words are one of:

- `Draft`: written, waiting for the customer to schedule it.
- `Ready`: specification, ADRs and UX notes exist, open questions have defaults.
- `In progress`: work has started.
- `Done`: finished and accepted.
- `Slice n Done`, `Part A Done`, `Stage n Done`: a feature built in steps; the rest of the line
  says what is open.

`scripts/check_docs.py` checks the first words, unique ids, the ADR index and relative links.

## Stream `format_version` (2026-12-14)

A spec that changes the stream between server and clients does not own a number when it is written: its first part that
changes the stream sets `FORMAT_VERSION` in `machsim-core/src/stream/mod.rs` to the number on `main` plus one when it merges
("next free at merge"). Later parts of the same spec add to that number while no other spec's bump has merged in between,
otherwise they bump again. A spec names its planned number and the order it assumes; criteria like "a format 6 `Hello`
fails" mean the previous number.

2026-12-16: the stream numbers taken so far: 7 (95sn), 8 (2vw2 part A), 9 (s9ke part B), 10 (2vw2 part C), 11 (qrdr parts A
and B: `Spindle.s` in thousandths, `Power`, `MachineInfo.kind`, `laser` and `phantom_z`, `Available.laser_machines`), 12 (qrdr parts C and D: `Hello.sheet`, `DoseDelta`, `Meter`, the warnings `beam_on_still`, `beam_outside_sheet`, `cut_without_air`, `cell_coarser_than_kerf`).

2026-12-18: 13 (mr92 part A: `Catalog` items for placeholders and combinations), 14 (mr92 part B: `MachineInfo.table`, the warnings `tool_in_table` and `stock_in_table`).

2026-12-21: 15 (anjs part A1: `MachineInfo.switches`, `Switch`, `Firmware`, `Homing`, `Homed`, `Alarm`, the warnings `homing_without_switch` and `switches_not_simulated`); 2026-12-22: 16 (anjs part A2: `switches[].kind` and `contact`, `PowerCut`).

2026-12-22: 17 (a9j7 part A: `Hello.library`, `SetTools`, `NewTools`, `SaveTools`, `Library`, `Error tools`).

2026-12-23: 18 (a9j7 parts B and C: `Hello.machine_tools`, `Available.machine_tools`, `Open.tools`, `SaveTools.use_for_machine`, `UseTools`, `ForgetTools`, `SetSlots`, `MachineTools`, the warnings `remembered_tools_missing`, `remembered_file_invalid`, `remembered_slot_unknown`).

## Specification template

```text
# Title
Status: Draft
## Goal / Users / Scope (in, out)
## Acceptance criteria   (numbered, each testable: Given ..., then ...)
## Fragen               (`**Frage <id> (<KURZ>)**: ...`, options, recommendation, default)
```
