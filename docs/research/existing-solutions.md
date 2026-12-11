# Existing solutions (research of 2026-12-11)

What exists that we can run, tap or learn from. Facts come from the linked pages; anything marked
**to verify** is a spike question (specs/mw9q-machine-simulator/specification.md, slice 1).

## Controller firmware and software that runs without a machine

| Project | What it gives us | Licence / language | Notes |
|---|---|---|---|
| [grblHAL Simulator](https://github.com/grblHAL/Simulator) | The grblHAL core compiled for a PC (CMake). `-p <port>` starts a raw telnet server instead of stdin/stdout; on Linux a pty via `socat` gives a fake serial port. | GPL (to verify per file), C | Experimental; runs in approximate real time; G-code that needs input (probing) does not work without simulated events. Stdin stays free for simulated hardware events (feed hold, limits). **To verify:** where its simulated stepper driver exposes step/dir pulses. |
| [grbl/grbl-sim](https://github.com/grbl/grbl-sim) | Original GRBL 0.9/1.1 on a PC, simulating the ATmega in a thread. | GPL-3.0, C | Last pushed 2022; stdin/stdout, bridge with `socat`. |
| [vgerber/grblHAL-sim](https://github.com/vgerber/grblHAL-sim) | A fork of the grblHAL simulator. | to verify | Check whether it adds step output. |
| [LinuxCNC](https://linuxcnc.org/) sim configs | The full controller with `configs/sim/axis/*.ini`, HAL `stepgen` components and simulated hardware; Vismach models draw machines in 3D. StepConf can create "simulated hardware". | GPL, C/C++/Python | The real controller, no real-time kernel needed in sim mode (**to verify**). The tap is HAL: `stepgen.N` outputs, or `halcmd`/a custom HAL component streaming pin values. |
| FluidNC (ESP32) | Grbl-compatible protocol with YAML machine config. | GPL-3.0, C++ | No PC build found; to verify. Same protocol as GRBL, so a GRBL-family front end covers the protocol side. |
| Marlin (native simulator board), Smoothieware, g2core, RepRapFirmware | Possible later targets. | various | **To verify** whether a PC build exists for each. |
| Mach3/Mach4 | Closed source (customer 2026-12-11). | closed | Out of scope. |
| Remora | Firmware that connects LinuxCNC to a microcontroller. | to verify | Covered by the LinuxCNC target. |

## Material removal and 3D views

| Project | What it gives us | Notes |
|---|---|---|
| [CAMotics](https://github.com/KimK/CAMotics) | Mature 3-axis G-code simulator with stock removal (C++). GPL-2.0-or-later. | A reference for results, not a dependency; it simulates G-code, not a controller. |
| GSim-RS ([write-up](https://dev.to/navrajkalsi/volumetric-simulation-of-g-code-3ik7)) | Rust voxel stock simulation driven by G-code and tool diameter. | Repository and licence to verify. |
| [PureCut CNC](https://purecutcnc.github.io/) | Browser app, voxel material removal replay. | Idea source only. |
| [cnccoder](https://github.com/tirithen/cnccoder) | Rust crate that writes G-code and CAMotics projects. | Useful to produce test programs. |
| [gcodekit5](https://github.com/thawkins/gcodekit5) | Rust CNC controller UI with a 2D toolpath view. | Idea source only. |

## What this means

Nobody found offers *controller firmware in the loop, tapped at the stepper pulses, with a 3D
machine, tool changer and stock*. The pieces exist: firmware that builds for a PC (grbl-sim,
grblHAL Simulator, LinuxCNC sim) and stock-removal algorithms (CAMotics, voxel/dexel papers). The
new work is the tap, the machine model and the 3D view. See ADR aafb.
