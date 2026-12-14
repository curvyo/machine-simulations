# Controller coverage (research of 2026-12-14)

The customer asked by voice: "how do we stand with Masso, 'Redline' and other machines". This page answers per
controller family: who uses it, whether firmware source or a PC build exists, the protocol, what we can do under
the customer's rule, and our status. It extends [existing-solutions.md](existing-solutions.md), which holds the
spike results for the firmware we already run.

**The rule** (customer 2026-12-13, Frage phj5, [ADR vy7t](../adr/vy7t-mcu-emulation-for-firmware-without-a-pc-build.md)):
real firmware or nothing. A protocol emulator proves nothing more than checking the G-code. So a controller counts
only if its own firmware runs here (a PC build, or the shipped image on an emulated MCU) and we can tap its steps.

**Status words:** *done* (a target in this repo), *on hold* (feasible, waits for the customer's go,
[factory.md](../factory.md) "Priority"), *not possible* (closed firmware, no build, no image we may run),
*unknown* (source exists, nobody tried).

**Sources:** every claim carries its URL. *(unverified)* marks what was not confirmed on a primary source in this
research; "not found" means a search of the vendor's pages found nothing, which is not proof of absence. Repository
facts (licence, folders) were read from the GitHub API on 2026-12-14.

## "Redline": which reading

Two readings were checked.

- **Onefinity Redline (used here as the main reading).** A controller of that name exists: Onefinity announced the
  "Redline CNC Controller" on 2025-08-12, "designed in conjunction with Redline"
  (<https://www.onefinitycnc.com/post/introducing-the-redline-cnc-controller>), and sells Redline upgrade kits for
  every Onefinity machine, "Buildbotics or Masso Controller"
  (<https://www.onefinitycnc.com/post/redline-upgrade-kits-for-all-onefinity-cnc-machines-are-here>, 2025-11-20).
  MASSO is the controller of Onefinity's Elite series
  (<https://forum.onefinitycnc.com/t/about-the-firmware-masso-category/16760>). "Masso, Redline" are therefore the two
  current Onefinity controllers, named in one breath: this is most likely what was said.
- **Ruida (the dictation-error reading).** Ruida RDC644x are the common DSP controllers of CO2 lasers. Covered below
  as well, because the customer asked for laser support in the same message.

No separate machine maker called "RedLine CNC" was found beyond Onefinity's partner Redline (redlinecnc.com, named on
the pages above). **The reading needs the customer's confirmation** (Frage 49sr below); both are documented, so
nothing waits on the answer.

## Controller families

### Open firmware that runs here or could

| Family | Who uses it | Source / PC build | Protocol | Under the rule | Status |
|---|---|---|---|---|---|
| grblHAL | Sienci AltMill and SuperLongBoard (Sienci builds its own fork, <https://github.com/Sienci-Labs/sienciHAL>); many retrofit boards *(other brands unverified)* | Open, GPL-3.0; PC build: <https://github.com/grblHAL/Simulator> | Grbl 1.1 serial protocol with extensions, documented upstream | Real core on a simulated clock, tapped at `stepperPulseStart` ([existing-solutions.md](existing-solutions.md)). A vendor fork (sienciHAL with its plugins) is not what we run. | **done** (first priority) |
| GRBL 1.1 (AVR) | Shapeoko and Nomad (<https://carbide3d.com/blog/our-future-with-grbl-and-a-new-product>; board runs grbl 1.1h on an ATmega328 per <https://community.carbide3d.com/t/shapeoko-3-firmware-source/43443>), Sienci LongBoard, Genmitsu, FoxAlien (machine database), most diode lasers by name | Open, GPL-3.0 (<https://github.com/gnea/grbl>); PC build <https://github.com/grbl/grbl-sim> (last push 2022-04) | Grbl 1.1 serial, documented | grbl-sim runs the real source but in real time and not reproducibly, so it is not a target (ADR aafb). The shipped `.hex` on an AVR emulator (<https://github.com/buserror/simavr>, GPL-3.0) is untried. grblHAL accepts the same G-code and `$` protocol but is a different firmware (planner and stepper code have diverged). | **unknown** for the real firmware; grblHAL stands in (Frage dhmw) |
| Carbide Motion (Shapeoko, Nomad) | Carbide 3D | Carbide Motion is the closed PC sender; the board runs GRBL 1.1 with Carbide's compile options (<https://carbide3d.com/blog/grbl-1-dot-1-update>, <https://community.carbide3d.com/t/grbl-1-1-changes-from-stock/4559>) | Grbl 1.1 serial | Same as the GRBL 1.1 row. Carbide's exact build is a `.hex`, source of their options *(unverified)*. | as GRBL 1.1 |
| FluidNC | ESP32 boards for routers, lasers, pen plotters *(brands unverified)* | Open, GPL-3.0; upstream POSIX build (<https://github.com/bdring/FluidNC>) | Grbl-compatible serial, telnet, WebSocket; YAML config | Real firmware with our `Tap` stepping engine | **done** (PR #49) |
| g2core | Synthetos TinyG successors, some Shapeoko/X-Carve retrofits *(brands unverified)* | Open, GPL-2.0 with exception; upstream `sim/` host build (<https://github.com/synthetos/g2>) | g2core JSON and text over serial | Real motion code, `--steps` output, no patch | **done** (PR #52; file input only, Frage bmbm open) |
| LinuxCNC | Tormach PathPilot is built on it (<https://www.tormach.com/pathpilot/>); Mesa-card retrofits; Remora boards | Open, GPL-2.0 (<https://github.com/LinuxCNC/linuxcnc>); runs on a PC by design | NML/`linuxcncrsh` text, HAL pins | Real controller, tap on `stepgen` pins via `halsampler` | **done** (PR #24; issue #57 open). PathPilot itself is Tormach's build and is not what we run. |
| Marlin | 3D printers; some diode lasers and MPCNC routers *(brands unverified)* | Open, GPL-3.0; LINUX HAL and `NATIVE_SIM` (<https://github.com/MarlinFirmware/Marlin>) | Marlin G-code over serial, documented | LINUX HAL steps but on the wall clock, not reproducible; `NATIVE_SIM` untried ([existing-solutions.md](existing-solutions.md)) | **on hold** (issue #31) |
| Snapmaker (Marlin fork) | Snapmaker 2.0 (3D print, laser, CNC modules) | Open, GPL-3.0: <https://github.com/Snapmaker/Snapmaker2-Controller>, "builds on the codebase of Marlin 2.0" on FreeRTOS with CAN-bus modules. Its `Marlin/src/HAL` holds only `HAL_GD32F1`: no PC build. Artisan, J1 and Ray firmware *(unverified)*. | Marlin G-code plus Snapmaker's own packet protocol to the touch screen (SSTP, per the README) | Only as the image on an emulated GD32F105/STM32F1 with emulated CAN tool heads; no such platform checked. | **unknown** (not planned) |
| Smoothieware V2 | Smoothieboard V2 (STM32H745) | Open, GPL-3.0 (<https://github.com/Smoothieware/SmoothieV2>); no PC build | Smoothie G-code over serial/USB/network | Release image steps on Renode with two fixes (ADR vy7t) | **on hold** (issue #64) |
| Smoothieware v1 | Smoothieboard, Cohesion3D boards in K40 and CO2 laser retrofits, MKS SBASE *(brands unverified)* | Open, GPL-3.0 (<https://github.com/Smoothieware/Smoothieware>); no PC build | Smoothie G-code | LPC1769 has no Renode platform; about 1.5-2 weeks of models (ADR vy7t, estimate) | **on hold**, not scheduled |
| Duet / RepRapFirmware | Duet 2/3 boards in 3D printers and CNC conversions; STM32 ports by TeamGloomy | Open, GPL-3.0 (<https://github.com/Duet3D/RepRapFirmware>); no PC build | RRF G-code over USB, HTTP, telnet | STM32H7 port runs on Renode but shows nothing yet; stock Duet boards need new peripheral models (ADR vy7t) | **on hold** (spike, issue #65) |
| Buildbotics / Onefinity original | Buildbotics controller; Onefinity Original and Pro series ("BB controller") | Open: <https://github.com/buildbotics/bbctrl-firmware> (LICENSE file: CERN-OHL-S v2) and <https://github.com/OneFinityCNC/onefinity-firmware> (same layout). A Raspberry Pi runs a Python app with a CAMotics-based planner; an ATxmega192 generates steps. `src/avr/emu/Makefile` builds the AVR firmware source for a PC as `bbemu`. | Web UI and WebSocket on the Pi; an internal serial protocol between Pi and AVR | A candidate: planner (Python, C++) and `bbemu` could run here. Never built or run by us; timing behaviour of `bbemu` unknown. | **unknown** (not planned; the only Onefinity controller with source) |

### Closed controllers

| Family | Who uses it | Source / PC build | Protocol | Under the rule | Status |
|---|---|---|---|---|---|
| MASSO G3 / G3 Touch | Onefinity Elite series (<https://forum.onefinitycnc.com/t/about-the-firmware-masso-category/16760>); sold alone for retrofits of mills, lathes, plasma and laser machines (<https://www.masso.com.au/masso-controllers/>, quick-start guides at <https://docs.masso.com.au/>) | Closed. "PC-less" controller with its own hardware; firmware loaded from a USB stick. No source, no PC simulator found. | No documented control protocol. G-code arrives by USB stick or over Wi-Fi with MASSO Link, which "sends G-code files from your computer to MASSO" (<https://docs.masso.com.au/getting-started-guides/machining-with-masso/wi-fi-connectivity/masso_link>). No start/stop/status API found. Lua scripting runs on the controller. | Nothing to run. What can be checked without the vendor is the G-code file itself against MASSO's documented G-code list. | **not possible** |
| Onefinity Redline (RealTime CNC) | Onefinity machines from late 2025 and as an upgrade kit for all older ones (URLs above). Maker of the electronics: RealTime CNC, "partnered with Redline CNC and OneFinity CNC" (<https://realtimecnc.com/>). | Closed (an EULA is part of the manual, <https://docs.realtimecnc.com/>). The controller runs "a highly customized real-time operating system" on ARM (<https://realtimecnc.com/>); G-code parsing and motion planning happen on the controller. The UI is "RTS-X", on the Redline HMI screen (Raspberry Pi) or on Windows, macOS, Linux (<https://forum.onefinitycnc.com/t/realtime-windows-mac-linux-controller-software-download-links-faq/37706>). No source, no simulator or demo mode found. | Not documented. USB to the controller; firmware updates over network or USB (<https://forum.onefinitycnc.com/t/how-to-update-firmware-on-the-redline-controller/36060>); remote view by IP address. G-code dialect: a "Supported Codes" page exists in the manual, not read. | Nothing to run. Whether RTS-X can run without a controller is *unverified*. | **not possible** |
| Ruida (RDC6442, RDC6445, RDC6332 ...) | Most CO2 lasers "in a metal case with an LCD display" (<https://docs.lightburnsoftware.com/2.1/Explainers/LaserTypes/>); seen in sources: Monport MP-570 (<https://github.com/meerk40t/meerk40t/tree/main/meerk40t/ruida>), Cormak, BRM (LightBurn forum). OMTech, Thunder, Boss *(unverified)*. | Closed DSP firmware. No source, no PC build. | Proprietary binary, scrambled per model ("swizzle", magic 0x88/0x11/0x38), UDP port 50200 or USB serial. **Reverse-engineered**, not documented by the vendor: <https://edutechwiki.unige.ch/en/Ruida>, <https://github.com/jnweiger/ruida-laser>, <https://github.com/meerk40t/meerk40t> (MIT; `ruida/emulator.py` pretends to be a controller for RDWorks and LightBurn; its README calls much of the module untested). LightBurn's support is "reverse engineered from RDWorks data captures" (<https://forum.lightburnsoftware.com/t/what-data-format-does-lb-use-to-talk-to-ruida/57848>). | A protocol emulator is possible (MeerK40t has one) and is exactly what the rule excludes: it would show that we encode an `.rd` job as the open decoders expect, not what the controller does with it. | **not possible** (emulator excluded by the rule) |
| Trocen (AWC708, AWC608, TL-3120) | CO2 lasers *(brands unverified)* | Closed | Proprietary; supported by LightBurn (<https://docs.lightburnsoftware.com/2.1/Explainers/LaserTypes/>); no open reverse-engineering project found | Nothing to run, nothing open to learn from | **not possible** |
| TopWisdom (TL-410C ...) | CO2 lasers *(brands unverified)* | Closed | Proprietary; supported by LightBurn (same page); no open project found | as Trocen | **not possible** |
| Lihuiyu M2/M3 Nano (K40) | The cheap "K40" CO2 lasers | Closed firmware on the board | "LHYMicro-GL" over a CH341 USB bridge, **reverse-engineered**: <https://github.com/meerk40t/meerk40t/tree/main/meerk40t/lihuiyu> (parser, generator and emulation), K40 Whisperer | Emulator only | **not possible** |
| xTool | D1, D1 Pro and S1 talk a GRBL-like G-code over serial: LightBurn lists "xTool" as its own G-code controller type and added "native support for xTool Devices that use serial communication like the D1, D1 Pro, and S1" in 1.7.00; the same LightBurn statement excludes F1 and P2 (<https://forum.lightburnsoftware.com/t/lightburn-and-xtool-s1/159222/4>, <https://docs.lightburnsoftware.com/2.1/Explainers/LaserTypes/>). M1 and newer models *(unverified)*. | Closed firmware (Makeblock). No source found. | D1 family: G-code with vendor commands, not documented by the vendor *(unverified)*; network models: proprietary, driven by xTool Creative Space | Nothing to run. A D1 Pro "runs" on grblHAL only in the sense that its G-code parses there. | **not possible** |
| Glowforge | Glowforge Basic/Plus/Pro and later | The machine runs Linux; Glowforge published kernel and GPL parts only (<https://github.com/Glowforge>, <https://glowforge.com/latest-improvements/publishing-our-firmware>). Motion planning is in Glowforge's cloud; the machine receives finished step waveforms ("puls" files) *(forum reports, unverified: <https://community.glowforge.com/t/extreme-hacks/130969>)*. OpenGlow (<https://github.com/openglow-org>) reverse-engineered parts and is dormant. | Cloud only | The controller is the vendor's cloud service. | **not possible** |
| Mach3 / Mach4 | Avid CNC and many retrofits *(brands unverified)* | Closed Windows software plus a motion board (SmoothStepper, PoKeys, ...). Mach4 is reported to ship a simulation motion device *(unverified)*. | Plugin API on the PC; board protocols are the board makers' | The real control software could run on Windows without hardware, but it is closed, licensed and has no step output we may tap. | **not possible** (out of scope, customer 2026-12-11) |
| UCCNC | CNCdrive UC100/UC300/UC400; Stepcraft machines (<https://stepcraft-systems.com/forum/software2/2725-uccnc-demo-mode-license-issue>) | Closed Windows software. Demo mode: it "does not connect to the motion controller at all, and it emulates everything on the computer" (<https://forum.cncdrive.com/viewtopic.php?p=34733>) | Closed protocol to the UC boards | as Mach4 | **not possible** |
| Centroid Acorn (CNC12) | Retrofit kits; Avid CNC option *(unverified)* | Closed Windows software plus the Acorn board. An "offline" package exists; users report it holds only the conversational programmer, not the full control (<https://forum.avidcnc.com/t/cnc12-install-without-machine-connection/4761>) | Closed, Ethernet to the board | Nothing to run | **not possible** |
| PlanetCNC (TNG, Mk3 boards) | DIY and small OEM routers *(unverified)* | Closed PC software (Windows, Linux, macOS, Raspberry Pi *(unverified)*) plus the board; simulation without a board *(unverified)* | Closed | as Mach4 | **not possible** |
| Eding CNC | Sorotec and BZT machines *(unverified)* | Closed Windows software plus CPU5 boards; a simulation mode *(unverified, nothing found)* | Closed | as Mach4 | **not possible** |
| KinetiC-NC | CNC-STEP (High-Z, T-Rex) | Closed Windows software plus a controller box. The manual has a "Demo mode" with 3D simulation (<https://faq.cnc-step.com/>) | Closed | as Mach4 | **not possible** |
| DDCS standalone (V3.1, V4.1, Expert) | Digital Dream; sold under many reseller names, in Chinese routers and retrofits | Closed firmware; G-code from a USB stick, no PC (<https://cdn.shopify.com/s/files/1/0596/8370/0902/files/DDCS_Expert_User_s_Manual_V1.pdf>). A hobby replacement firmware for the V4.1 exists (<https://github.com/JSFrouws/ddcs-4.1-Sea-Otter>), which is not the vendor's firmware. | None to a PC *(unverified)* | Nothing to run | **not possible** |
| Siemens, Fanuc, Heidenhain | Industrial machines | Closed; the vendors sell their own PC simulators (SinuTrain, FANUC CNC Guide, HEIDENHAIN programming station) *(unverified, named from memory)* | Vendor | Only with the vendor's product | **not possible** (out of scope) |

## Controllers in the machine database today

`curvyo/machine-database` (CC0), 23 entries on 2026-12-14. Its schema allows only `grbl` and `grblhal` for
`controller`, and the value is the dialect the vendor's document names, not a firmware identity.

| `controller` | Kind | Machines | What the board really runs |
|---|---|---|---|
| `grblhal` (3) | CNC | Sienci AltMill 2x4, 4x4, 4x8 | grblHAL on the SLB-EXT, Sienci's fork (<https://github.com/Sienci-Labs/sienciHAL>) |
| `grbl` (11) | CNC | Sienci LongMill MK2 12x30, 30x30, 48x30; SainSmart Genmitsu 3018-PROVer V2, 3020-PRO MAX, 3020-PRO MAX V2, 4040-PRO, PROVerXL 4030, PROVerXL 4030 V2; FoxAlien Masuter Pro, 4040-XE | "GRBL 1.1f/1.1h" per the vendor manuals cited in the entries. Whether each is stock GRBL on an AVR or a vendor port to a 32-bit MCU is *unverified*. |
| `grbl` (9) | Laser | Atomstack A5 Pro; Creality Falcon2 12W, 22W, 40W; NEJE Master 2S Max; Ortur Laser Master 3; Sculpfun S10; Two Trees TTS-55 Pro; xTool D1 Pro | A GRBL dialect. xTool's firmware is proprietary (row above); the others are vendor builds whose source and MCU are *unverified*. |

No entry names MASSO, Redline, Ruida or any other closed controller yet; the schema would have to grow first.

## What this means

- **Runs today on a real-firmware simulator:** the three AltMill entries (grblHAL), with the caveat that we run
  upstream grblHAL, not Sienci's fork. Outside the database: anything on FluidNC, g2core or LinuxCNC.
- **Runs today only as "same dialect":** the 20 `grbl` entries. The grblHAL simulator accepts their G-code and `$`
  settings, which is the kind of proof the rule calls too weak if it is sold as "your machine". For the 11 mills the
  real GRBL 1.1h could be reached with an AVR emulator (untried). For the 9 lasers the simulator also still lacks
  laser support (issue #71).
- **Could run with on-hold work:** Smoothieware V2 (#64), RepRapFirmware on STM32H7 (#65), Marlin (#31). Unplanned
  but open source: Buildbotics/Onefinity original, Snapmaker.
- **Never without the vendor:** MASSO, Onefinity Redline (RealTime CNC), Ruida, Trocen, TopWisdom, Lihuiyu, xTool,
  Glowforge, Mach3/4, UCCNC, Centroid, PlanetCNC, Eding CNC, KinetiC-NC, DDCS, Siemens/Fanuc/Heidenhain. For these
  only two things exist: checking the G-code (or job file) against the vendor's documented dialect, and, for Ruida
  and Lihuiyu, the open decoders of MeerK40t as a format check. Neither is a simulation.
- **For Onefinity owners** the honest answer is: the old Buildbotics-based controller is the only one with source;
  MASSO and Redline are closed boxes that take a G-code file.

## Fragen

**Frage 49sr (REDLINE)** (answered A by the customer, 2026-12-15: the Onefinity Redline controller was meant; closed, so no work follows): Which "Redline" was meant?
A: the Onefinity Redline controller (RealTime CNC).
B: Ruida laser controllers.
C: both matter.
Recommendation A (it stands next to MASSO in Onefinity's line-up). Default C: both stay documented here; no work
follows from either, since both are closed.

**Frage dhmw (GRBL11)**: 20 of 23 database machines say "GRBL 1.1". Is the grblHAL simulator enough for them?
A: yes, grblHAL stands in for the dialect; the app says "grblHAL (not this machine's own firmware)".
B: no; spike the real GRBL 1.1h `.hex` on an AVR emulator (simavr, GPL-3.0, run as a separate process like the other
firmware; about 2 days, not measured) after the grblHAL and LinuxCNC priority.
C: A now, B when the priority work is done.
Recommendation C. Default A.
(2026-12-14, architect: with A the app's wording is the one of specs 95sn and s9ke, "grblHAL (for GRBL)" in the
controller row and "GRBL machine, simulated with grblHAL (GRBL-family stand-in)" in the details; the wording in option A above
is the idea, not the label.)

**Frage hgr9 (VENDOR)**: Closed controllers (MASSO, Redline/RealTime CNC, Ruida): ask the vendors?
A: no; they stay "not possible", and Curvyo only writes their G-code or job files.
B: the customer asks Onefinity/RealTime CNC and MASSO whether a simulator or offline build of their control exists
that we may run (a contact outside the project, so the customer's step).
Recommendation A until a user asks for one of them. Default A.

## Open points

- RealTime CNC's "Supported Codes" page and EULA were not read (the page address was not found); the G-code dialect
  of the Redline controller is unknown.
- Which MCU and build the "GRBL 1.1" boards of Genmitsu, FoxAlien and the diode lasers carry.
- Machine brands marked *(unverified)* come from general knowledge, not from a vendor page.
- `bbemu` (Buildbotics) and simavr were read about, not built.
