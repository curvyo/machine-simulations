# Machine simulator (epic)

Status: Draft (customer request 2026-12-11; Fragen answered the same day; waits for the result of slice 1)

## Goal

One program that runs real CNC controller firmware or software without a machine, taps its stepper
outputs, and shows the machine, its tools and the cut material in 3D. Configurable machines, tool
changer, tools and materials. It runs on its own (headless or with the UI) and talks to the same
senders as a real machine (serial and TCP). Curvyo's connector and the CNC output of Curvyo can be
tested against it.

## Users

- A maker who wants to see what a G-code job does before it runs on the machine.
- A Curvyo developer who needs a "machine" in CI.
- Later: someone who compares two controllers or configurations.

## Scope of the epic

In: GRBL family (GRBL, grblHAL, FluidNC protocol), LinuxCNC, a step-event model, a 3D machine view,
configurable machine/tools/materials, tool changer, stock removal, serial (pty) and TCP front ends.
Out for now: Mach3/Mach4 (closed source), real-time force/chip-load simulation, collision checking
beyond stock and machine limits, hardware-in-the-loop (kept possible by the step-event interface).

## Slices (the rough plan; each becomes its own `specs/<id>-<slug>/`)

| # | Slice | Delivers | Needs |
|---|---|---|---|
| 1 | Firmware tap spike | Build grblHAL Simulator (and grbl-sim); run a G-code file through it; capture step/dir/spindle events with timestamps; answer: where do the pulses come out, how fast does it run, what does a patch cost. Result into ADR aafb. | nothing |
| 2 | Core: step events to machine position | `machsim-core`: units, `StepEvent`, machine limits, position over simulated time, deterministic; golden transcripts from slice 1. | 1 |
| 3 | 3D view of a generic 3-axis machine | `machsim-server` serves the state stream, `machsim-app` (a client of it): window, camera, machine model (glTF), tool at the live position, playback of a transcript. | 2, ADR p789 |
| 4 | Stock removal (3-axis) | `Stock` (heightmap), tools (end mill, ball, V), live cutting in the view. Spec: [m585](../m585-stock-removal-3axis/specification.md). | 3, ADR whf1 |
| 5 | Configuration | `machines/*.toml`, `tools/*.toml`, `materials/*.toml`, tool table, magazine and changer (M6 event), UI panels to pick them. Spec: [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md). | 4 |
| 6 | Front ends | Virtual serial port (pty) and TCP port for GRBL-family firmware; run alone (`machsim-ctl`); a sender (Curvyo connector, ioSender, UGS) connects and runs a job. | 1 |
| 7 | LinuxCNC target | LinuxCNC in sim mode with a HAL tap on `stepgen` outputs, same event stream, same view. Spec: [td2h](../td2h-linuxcnc-target/specification.md). | 2, spike |
| 8 | More controllers | FluidNC protocol check, Marlin native, Smoothieware, g2core, RepRapFirmware: one spike each, in the order the customer picks. | 6 |
| 9 | Curvyo integration | Curvyo's CNC output and connector run in CI against slice 6. | 6, Curvyo specs |
| 10 | Firmware images in QEMU | Run an unmodified firmware binary (AVR GRBL, STM32/ESP32 grblHAL/FluidNC) in QEMU and tap the pin outputs into the same step stream (customer idea 2026-12-11; the spike of slice 1 says how far QEMU gets). | 2, spike |
| 11 | 4/5-axis and lathe | Kinematics enum, dexel stock. | 4, new spec |

The customer's order: slices 1 to 6 (GRBL family), then LinuxCNC (7) directly. Slices 1 and 6 can run in parallel to 2 to 4 once slice 1's result is in. Slices 7 and 8 need only the
step-event interface of slice 2.

## Acceptance criteria (epic level; slice specs refine them)

1. Given a G-code file and a GRBL-family firmware, then the simulator runs it to the end and the
   final tool position equals the one the firmware reports (`?` status) within one step.
2. Given the same input twice, then the step-event stream and the final position are identical
   (determinism of the core).
3. Given a 3-axis job, then the 3D view shows the tool moving and the stock being cut, at a
   playback speed from 0.1x to as fast as possible.
4. Given a machine, a tool table and a material from the config files, then changing a file and
   reloading changes what the view shows, without recompiling.
5. Given a program with a tool change (M6) and a configured changer, then the view swaps the tool
   and the simulation continues after the configured change time.
6. Given a sender connected to the serial or TCP port, then the sender sees the firmware's own
   replies, line by line, as with a real machine.
7. Given LinuxCNC (slice 7), then the same program produces the same final position within the
   machine's tolerance, with the same view.

## Fragen

**Frage 32hw (UI)** (answered A, 2026-12-11): 3D UI framework. A: Bevy with `bevy_egui` (recommended, ADR p789). B: `wgpu` +
`egui` directly. C: Tauri + three.js like Curvyo. Default if unanswered: A.

**Frage 64nm (LIZENZ)** (answered A, 2026-12-11): Licence of this repo. A: AGPL-3.0-or-later like Curvyo, firmware only as
separate processes (recommended, ADR ad4v). B: GPL-3.0-or-later. C: MIT/Apache-2.0. Default: A.

**Frage vv2z (REIHENFOLGE)** (answered: A, LinuxCNC directly after, 2026-12-11): What comes first end to end. A: GRBL family, 3 axes, view and stock
(slices 1 to 6; recommended: smallest, firmware reuse proven early). B: LinuxCNC first (slices 1,
2, 7, 3). Default: A.

**Frage fce1 (CURVYO)** (unanswered, default A applies): May this repo depend on Curvyo's CNC crates and material data
(`curvyo-cnc-core`) or must it stay independent? A: independent, import Curvyo data later
(recommended, ADR whf1). B: depend on `curvyo-cnc-core` by git tag. Default: A.
