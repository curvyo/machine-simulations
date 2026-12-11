# ADR p789: 3D UI framework

**Status:** Accepted (customer 2026-12-11: Frage 32hw A; the UI is a client of the simulation server, ADR 0nvx)

## Context

The customer wants a Rust simulation with a 3D UI that shows a machine, moving tool and cut
material, with panels for configuration. Curvyo uses Tauri + React for 2D; this tool is 3D-first.

## Options considered

- **A. Bevy (ECS, wgpu) with `bevy_egui` for panels.** Scene graph, camera, meshes, picking and an
  asset pipeline exist; one language; native first, web possible. Costs: frequent breaking releases
  (pin a version), a large dependency tree, ECS style.
- **B. `wgpu` + `egui` (eframe) directly.** Smaller, fully ours, stable API; we write the camera,
  scene, mesh and picking code, the stock rendering is ours anyway.
- **C. Web UI (Tauri + three.js/WebGL) like Curvyo.** Reuses Curvyo's tooling and look; the 3D and
  the stock mesh then live in TypeScript, away from the Rust core.

## Decision (Proposal)

A, pinned to one Bevy version and bumped on purpose. The stock surface is a dynamic mesh or a
height/dexel texture owned by `machsim-core` and uploaded by the app. If the spike for slice 3
shows the dynamic stock mesh fights Bevy's renderer, fall back to B (the model code does not
change).

## Consequences

- `machsim-app` depends on Bevy; the other crates never do.
- Machine models are glTF files plus a kinematic description in the machine config (ADR whf1).
