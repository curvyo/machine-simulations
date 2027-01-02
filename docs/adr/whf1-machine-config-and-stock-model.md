# ADR whf1: Machine and tool configuration, stock model

**Status:** Proposed

## Context

A simulation is only useful if the machine, its tools, the tool changer and the material are
configurable. The stock model decides what can be shown (3-axis pocketing versus undercuts and
5-axis).

## Options considered

Configuration format:
- **A. One TOML file per machine, tool library and material library** (`machines/*.toml`,
  `tools/*.toml`, `materials/*.toml`), versioned (`format_version`).
- **B. Reuse Curvyo's CNC material and machine profile data** (`curvyo-cnc-core`,
  `docs/cnc-materials.md`) by depending on it. Couples this repo to Curvyo's monorepo; ask first
  (Frage fce1).

Stock model:
- **C. Heightmap (2.5D).** Simple, fast, exact enough for 3-axis top-down work; no undercuts.
- **D. Dexel / tri-dexel (ray columns).** Handles undercuts and 4/5-axis; more memory, meshing
  needed for display.
- **E. Voxels.** Simple to reason about, memory-heavy at fine resolution.

## Decision (Proposal)

A for the formats (own, small, documented; import from Curvyo later if wanted). For stock: C in
the first slice (3-axis), behind one `Stock` type with a `remove(tool, from, to)` operation, so D
can replace it when 4/5-axis or undercuts are in scope. Tool changer and tools are data: tool
table (number, kind, diameter, length, flutes), magazine slots, change time, and the controller's
own tool-change event (M6) triggers the swap.

## Consequences

- Machine kinematics start as Cartesian gantry (3 axes); a kinematics enum is added when a second
  kind (rotary A, lathe) is specified.
- Material properties (hardness, chip load) are not simulated; stock colour and name only, until a
  spec asks for forces or feeds.

## Dated notes

- 2026-12-21 (architect, spec [anjs](../../specs/anjs-limit-home-door-estop-inputs/specification.md) "Amendment
  2026-12-21"; Proposal): the axis tables gain the optional keys `start`, `limit_min`, `limit_max`, `limit_contact` (part A1)
  and `stop_min`, `stop_max` (part A2), same `format_version` 1, every existing file keeps its meaning. A switch may lie up to
  10 mm beyond the travel's end; between the travel and such a switch an axis is not out of travel. Catalog mills with
  `homing = true` get assumed home switches from the mapping.
- 2026-12-22 (implementer, spec anjs part A2; Proposal): `stop_min` and `stop_max` (shut-off switches, the same range rules as
  `limit_min` and `limit_max`) and `limit_contact = "nc"` (an axis with a limit switch) are in; a shut-off switch and a limit
  switch may not share an end of an axis. `config/machines/volksfraese-vf1.toml` is the customer's machine as a file.
- 2027-01-02 (architect, spec [ds2m](../../specs/ds2m-lost-steps-rate-and-acceleration-limits/adrs.md), issue #59; Proposal): the
  axis tables gain the optional keys `max_rate`, `max_accel`, `lost_plus`, `lost_minus` (part A) and `mirror` (part B), same
  `format_version` 1. They say what the machine can do, not what the firmware is set to; the catalog never sets them.
