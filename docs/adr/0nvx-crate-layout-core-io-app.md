# ADR 0nvx: Crate layout, core and io split

**Status:** Proposed

## Context

Curvyo's rule (CLAUDE.md §6 there): domain logic in `*-core` crates with no I/O, platform code in
`-io` and `-app` crates. The simulation has the same shape: a deterministic model fed by streams,
and a lot of process, socket and GPU code around it.

## Options considered

- **A. One crate.** Fast to start, no boundary, tests of the model need processes and a GPU.
- **B. Three crates by dependency direction** (below). Slightly more ceremony, tests of the model are
  fast and deterministic.
- **C. A crate per firmware family from the start.** Premature; split when the second adapter
  exists.

## Decision (Proposal)

B. No crate exists yet; each is added by the spec slice that needs it (CLAUDE.md §5: no new crate
without an ADR, this ADR is it for these three).

| Crate | Responsibility | May depend on |
|---|---|---|
| `machsim-core` | step events, units, machine model and kinematics, tool table and changer, material and stock removal, machine/tool/material config types | no I/O, no UI |
| `machsim-firmware-io` | build/start firmware processes, tap adapters, virtual serial (pty) and TCP front ends | `machsim-core` |
| `machsim-server` | the headless simulation process, serves the state stream | `machsim-core`, `machsim-firmware-io` |
| `machsim-app` | 3D UI, panels, file dialogs; a client of the stream | `machsim-core` only |

**Machine and UI are separate processes** (customer 2026-12-11): `machsim-server` runs the
simulation headless (firmware adapters, core, stock) and serves a state stream (step events, tool
position, tool changes, stock changes) over a local socket; `machsim-app` is a client of that
stream, as is `machsim-ctl`. The wire messages are types in `machsim-core`. This is also what
"run alone" means, lets the UI be replaced (a web client later), and keeps Bevy out of the
server. The server is a binary crate (`anyhow` allowed there).

A `machsim-ctl` command line (headless runs, CI) is added with the first slice that needs it.

## Consequences

- The model is tested with recorded step transcripts, without starting any firmware.
- Headless runs (CI, "run alone") are `machsim-server` plus `machsim-ctl`, without `machsim-app`.
- The state stream is a format we write: it needs `format_version` from its first slice.
