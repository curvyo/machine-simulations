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
