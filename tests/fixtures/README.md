# Fixtures: recorded grblHAL Simulator runs

Recorded once by the spike of issue #2 (branch `spike/firmware-tap`, `spike/README.md`; never merged) on
2026-12-11. A fixture is replaced by hand with this README updated, never by a test (spec w51j).

- Simulator: [grblHAL Simulator](https://github.com/grblHAL/Simulator) `63fd410`, core `ed377fe`, with
  `firmware-patches/grblhal-sim-event-tap.patch` (the spike's `-E` tap, unchanged).
- Event line: `<tick> S <step_bits> <dir_bits>`, `<tick> M <on> <ccw> <rpm>`, `<tick> C <flood> <mist>`,
  `<tick> T <tool>`, `<tick> I <0|1>` (idle marker, spec yq50; none of the fixtures below has it), `<tick> P <0|1>` (probe input, spec n030; only the tool-length fixtures have it), `<tick> L <line>` (program line, spec 8s5x; only `3axis-lines` has it) and `0 G <n> <text>` (line `n` of the program, tick 0 before every other event; only `3axis-lines` has it); 16 MHz tick; bit 0 = X, 1 = Y, 2 = Z; direction bit set = negative.
- Expected values in the tests are written by hand from the spike's `summary.txt` and the `?` replies
  in the `*.transcript.txt` files here (default machine: 250 steps/mm).

| Fixture | G-code input | How it was run | Expected |
|---|---|---|---|
| `stdin-min.events.txt` | `stdin-min.input.txt` (`G1X10F600`, `G1X0`) | stdin, `-n -t 0 -E` | 5000 steps (2500 each way, all X), 6 coolant/spindle lines, final X 0 |
| `3axis-fast-a.events.txt.gz`, `3axis-fast-b.events.txt.gz` | `grblhal-3axis.nc` | TCP sender, `-t 0` (as fast as possible), two runs, rebased (`machsim-ctl run --rebased`, gap 1 s, issue 37; total 54.9 s) | 71 983 steps; X 33 000, Y 20 498, Z 19 250; final `MPos:0.000,0.000,5.000`; tools T1, T2 (transcript: `3axis-fast-a.transcript.txt`) |
| `3axis-realtime.events.txt.gz` | `grblhal-3axis.nc` | TCP sender, `-t 1` (real time), rebased as above | same steps and directions as `a` and `b`; the same rebased stream (transcript: `3axis-realtime.transcript.txt`) |
| `probe-and-hold.events.txt` | `probe.nc` then `hold.nc` | TCP sender, probe pin toggled on stdin, `!` and `~` | 10 600 steps (X 10 000 out and back, Z 600 down); final `MPos:0.000,0.000,-2.400` (transcript: `probe-and-hold.transcript.txt`) |

## LinuxCNC (spec td2h), recorded 2026-12-12

LinuxCNC 2.9.9 (`v2.9.9`, `633d470`), config `firmware-configs/linuxcnc/machsim-3axis` revision 1, base period 25 000 ns
(`halsampler -c 0 -t`, one row per base period: tag, `step0 dir0 step1 dir1 step2 dir2 spindle-on spindle-reverse flood mist`,
spindle speed, tool number, `motion.in-position`). Events are in the same format as above (idle markers `I` included,
16 MHz ticks = sample index x 400). Replaced by hand with this README updated, never by a test.

| Fixture | Input | Expected |
|---|---|---|
| `linuxcnc-3axis.events.txt.gz` | `grblhal-3axis.nc` over `linuxcncrsh`, converted | steps X 33 000, Y 20 488, Z 19 250; final 0, 0, 1250 steps (5.000 mm); spindle `M 1 0 12000`, flood on and off, tools T1 and T2 |
| `linuxcnc-3axis.transcript.txt` | the same run | the `linuxcncrsh` dialogue, final `ABS_ACT_POS 0 0 5`, 0 overruns, 27.3 s wall, CPU ticks |
| `linuxcnc-min.nc`, `linuxcnc-min.halsampler.txt.gz`, `linuxcnc-min.events.txt` | a 1 000-step program (T1 M6, M3 S12000, M8, `G1 X2`, `G1 X0`, M9, M5) | the converter turns the recorded `halsampler` output into the events file byte for byte (gate test) |

Dialect: `grblhal-3axis.nc` ran unchanged on LinuxCNC; no line needed a change. The differences that show are in the
numbers: grblHAL took 20 498 Y steps and LinuxCNC 20 488 for the same path (both end at Y 0), and Y reaches 6 249 steps on
grblHAL and 6 250 on LinuxCNC.

## Tool length (spec n030), recorded 2026-12-12

grblHAL Simulator `63fd410`, core `ed377fe`, with the tap patch of this repository (`-P` contact rules, built with
`NGC_EXPRESSIONS_ENABLE`), `$341=0`, run with `machsim-ctl run --config config --machine probe-router --tools probe-tools
--material pine-probe --rebased` and a TCP sender that answers `T<n> M6` with `~`. Events are rebased (gap 1 s). The
transcripts hold the probe results (`[PRB:...]`), the work offset and tool length offset of `$#` and the final status.
Replaced by hand with this README updated, never by a test.

| Fixture | Input | Expected |
|---|---|---|
| `tool-length.events.txt.gz`, `tool-length.transcript.txt` | `tool-length.nc`, config as shipped | PRB -10.000 (plate), -30.000 (T1 setter), -37.500 (T2 setter); TLO -7.500; G54 Z -20.000; six `P` lines; stock cut 2.000 mm along Y 40 and 1.000 mm along Y 50 |
| `tool-length-t2-35.5.events.txt.gz`, `tool-length-t2-35.5.transcript.txt` | `tool-length.nc`, `probe-tools` with T2 `gauge_length = 35.5` | T2 setter PRB -34.500, TLO -4.500; cut 2 still 1.000 mm deep |
| `tool-length-fixed.events.txt.gz`, `tool-length-fixed.transcript.txt` | `tool-length-fixed.nc`, config as shipped | PRB -10.000, -30.000; TLO -7.500 (given); the same stock as `tool-length` cell for cell; with T2 at 35.5 cut 2 is 4.000 mm deep |

## Program lines (spec 8s5x), recorded 2026-12-12

grblHAL Simulator `63fd410`, core `ed377fe`, with the tap patch of this repository (`L` event, `-E` opened for appending,
`st_block_t.line_number` in the core), run with `machsim-ctl run --gcode tests/fixtures/grblhal-3axis.nc --speed 0
--setup '$341=0' --rebased` (the sender numbers every line `N<physical line>`, the event file starts with the program
block). Rebased (gap 1 s). Replaced by hand with this README updated, never by a test.

| Fixture | Input | Expected |
|---|---|---|
| `3axis-lines.events.txt.gz` | `grblhal-3axis.nc` | 37 `0 G <i> <text>` lines equal to the file, then the tap's `0 I 1`; 20 `L` lines `7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 27, 28, 29, 30, 35`, each on the tick of the `S` line after it; 71 983 steps as `3axis-fast-a` (X 33 000, Y 20 498, Z 19 250), final `MPos:0.000,0.000,5.000` |
| `3axis-lines.transcript.txt` | the same program, sent by a script that numbers like the sender | the numbered lines and replies, the `~` after each `M6`, the final status `<Idle|MPos:0.000,0.000,5.000|...|Ln:37|...>` (the firmware's `Ln:` is the physical line, not the program's own `N` word) |
