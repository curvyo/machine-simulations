# Machine Simulations

Run CNC controller firmware and software without a machine, tap its stepper outputs, and watch the
machine, tools and cut material in 3D. Rust. A sibling of [Curvyo](https://github.com/curvyo/curvyo).

**Status: planning.** No code yet. The plan is in
[`specs/mw9q-machine-simulator/`](specs/mw9q-machine-simulator/specification.md).

## Idea

- Reuse the real firmware: GRBL, grblHAL and LinuxCNC already build and run on a PC. We run them
  as separate processes and read their step pulses (ADR [aafb](docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md)).
- Everything after the step pulses is ours and the same for every controller: machine model,
  tools and tool changer, material removal, a 3D view.
- Serial and TCP front ends, so existing G-code senders connect as to a real machine.

Existing projects and what we take from them: [`docs/research/existing-solutions.md`](docs/research/existing-solutions.md).

## Working method

Spec-driven, with the same roles and rules as Curvyo: see [`CLAUDE.md`](CLAUDE.md), `specs/`,
`docs/adr/`. Contributing: [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Licence

AGPL-3.0-or-later (proposed, ADR [ad4v](docs/adr/ad4v-licence-and-firmware-boundary.md)); see `LICENSE`.
