# Fixtures: recorded grblHAL Simulator runs

Recorded once by the spike of issue #2 (branch `spike/firmware-tap`, `spike/README.md`; never merged) on
2026-12-11. A fixture is replaced by hand with this README updated, never by a test (spec w51j).

- Simulator: [grblHAL Simulator](https://github.com/grblHAL/Simulator) `63fd410`, core `ed377fe`, with
  `firmware-patches/grblhal-sim-event-tap.patch` (the spike's `-E` tap, unchanged).
- Event line: `<tick> S <step_bits> <dir_bits>`, `<tick> M <on> <ccw> <S>` (S with up to three decimals since spec qrdr: `12000.000`; the grblHAL recordings have three decimals, e.g. `M 1 0 1000.000`; `fluidnc-3axis`, `g2core-3axis`, `linuxcnc-3axis`, `table-dip` and `tool-length-t2-35.5` keep whole numbers and parse the same), `<tick> Q <S> <duty> <period>` (the power the stepper applies from the start of a segment, spec qrdr; none of the recorded files below has it), `<tick> C <flood> <mist>`,
  `<tick> T <tool>`, `<tick> U <tool>` (the tool the probe model measures with, spec zr2q part A-i; the `tool-change-*` recordings have it), `<tick> I <0|1>` (idle marker, spec yq50; `door-open`, `estop-alarm`, `linuxcnc-3axis`, `linuxcnc-min`, `fluidnc-3axis` and `g2core-3axis` have it), `<tick> P <0|1>` (probe input, spec n030; the tool-length and `tool-change-*` (not `-box`) fixtures have it), `<tick> L <line>` (program line, spec 8s5x; `3axis-lines`, `grblhal-3axis-nog81`, the `laser-*` and the `tool-change-mode3` and `tool-change-probe-*` recordings have it), `<tick> A <code>` (the firmware raised an alarm, spec kthx part A; `estop-alarm` and `tool-change-probe-*` have it), `<tick> F <n>` (the simulated clock stopped at fault point `n`, spec kthx part D; `door-open`, `estop-alarm` and `tool-change-probe-*` have it), `<tick> W <text>` (a `[MSG:...]` line of the firmware, spec zr2q part A-iii; only the `tool-change-mode*` and `tool-change-probe-*` recordings have it) and `0 G <n> <text>` (line `n` of the program, tick 0 before every other event; `3axis-lines`, `fluidnc-3axis`, `g2core-3axis`, `grblhal-3axis-nog81`, the `laser-*`, `tool-change-mode3` and `tool-change-probe-*` recordings have it); 16 MHz tick; bit 0 = X, 1 = Y, 2 = Z; direction bit set = negative.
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

## FluidNC (spec 08pf), recorded 2026-12-13

FluidNC `166deb8` (`166deb85f01554be0a7fe7994489117870aaa2e3`) with the five patches `firmware-patches/fluidnc-*.patch`
(`scripts/build_fluidnc.sh`), config `firmware-configs/fluidnc/machsim-3axis/config.yaml` revision 1, program
`fluidnc-3axis.nc`, run with `machsim-ctl run --controller fluidnc --gcode tests/fixtures/fluidnc-3axis.nc --events <file>
--tap <file>` (the sender numbers every line `N<physical line>`, `ok` handshake, no tool hold). The tap file is on FluidNC's
1 MHz simulated clock (`<tick> S <step_bits> <dir_bits>`, `I 0|1` timer markers, `G <pin> <level>`, `P <pin> <duty>`, `D <ms>`,
`T <tool>`); the event file is on the 16 MHz clock of every other fixture (ticks x 16), starts with the program block and the
tap's `0 I 1`, and is not rebased (FluidNC's clock holds no host time). Replaced by hand with this README updated, never by a
test.

`fluidnc-3axis.nc` is `grblhal-3axis.nc` without the drill cycle (the comment line, `G98 G81 X5 Y20 Z-3 R2 F200`, `X10`, `X15`,
`G80`: FluidNC answers `error:20`) and with a new first comment line; nothing else changed.

| Fixture | Input | Expected |
|---|---|---|
| `fluidnc-3axis.tap.txt.gz` | `fluidnc-3axis.nc` | 55 730 lines: 55 422 step groups, 282 `I` lines (141 drained buffers), the pin writes and `T` lines; the converter turns it into the events file below byte for byte (gate test) |
| `fluidnc-3axis.events.txt.gz` | the same run | 32 `0 G` lines, then 55 431 events; steps X 33 000, Y 20 500, Z 7 250; final 0, 0, 1 250 (5.000 mm); `M 1 0 11880` for S12000 and `M 1 0 7920` for S8000 (PWM duty 99 and 66 of 200: one duty step under the program's value), flood on and off, tools T1 and T2; two runs byte-identical |
| `fluidnc-3axis.transcript.txt` | the same program over telnet, by a script that numbers like the sender | `$I`, `?`, 32 numbered lines each answered `ok` (`[MSG:INFO: Current T:-1 Selected T:1]` before the first `ok` of `T1 M6`), final `<Idle\|MPos:0.000,0.000,5.000\|...>`, then `G81` answered `[MSG:ERR: Bad GCode: ...]` and `error:20` |
| `grblhal-3axis-nog81.events.txt.gz` | `fluidnc-3axis.nc` on grblHAL (`--speed 0 --setup '$341=0' --rebased`, gap 1 s) | steps X 33 000, Y 20 498, Z 7 250; final 0, 0, 1 250 |

Comparison with grblHAL on the same file (steps, extremes in steps from the start; 250 steps/mm):

| | X | Y | Z | final |
|---|---|---|---|---|
| FluidNC steps | 33 000 | 20 500 | 7 250 | 0, 0, 1 250 |
| grblHAL steps | 33 000 | 20 498 | 7 250 | 0, 0, 1 250 |
| FluidNC min..max | 0..7 500 | 0..6 250 | -250..1 250 | |
| grblHAL min..max | 0..7 500 | 0..6 249 | -250..1 250 | |

Dialect differences (line, grblHAL meaning, FluidNC meaning):

| Line | grblHAL | FluidNC |
|---|---|---|
| `G98 G81 X5 Y20 Z-3 R2 F200`, `X10`, `X15`, `G80` | three drill holes, retract to R | `error:20` (unsupported G-code); removed from the file |
| `T1 M6` | `<Tool|...>` hold until the sender sends `~` | `ok` at once, no changer configured, logs `[MSG:INFO: Current T:-1 Selected T:1]` |
| `M3 S12000` | the spindle runs at 12 000 | PWM duty 99 of 200: 11 880 rpm in the stream |
| `M30` | program end | program end, `[MSG:INFO: Program End]` before `ok` |
| `?` | `<Idle\|MPos:...\|Bf:...\|FS:...>` | `<Idle\|MPos:...\|FS:...\|WCO:...\|Ov:...>` |

## g2core (spec avqf), recorded 2026-12-13

g2core `2007f9b` (`2007f9bd9b0d0a2509cceeb148203d284fac6809`), its upstream host simulator `g2core-sim` built by
`scripts/build_g2core.sh` (no patch), setup `firmware-configs/g2core/setup.gcode` revision 1 (motors 1-3 on X Y Z at 250
steps/mm; the spindle PWM duty on pin 6 is `S` / 24 000), program `fluidnc-3axis.nc` (g2core takes every line of it, so no
`g2core-3axis.nc` was derived), run with `machsim-ctl run --controller g2core --gcode tests/fixtures/fluidnc-3axis.nc --events
<file> --raw <dir>` (the launcher numbers every line `N<physical line>` and runs `g2core-sim program.nc --setup setup.gcode
--out recording.jsonl --steps steps.txt` in a fresh directory). The clock is g2core's DDA tick, 400 kHz; the event file is on
the 16 MHz clock of every other fixture (ticks x 40, exact), starts with the program block and `0 I 1`, and is not rebased.
Replaced by hand with this README updated, never by a test.

| Fixture | Input | Expected |
|---|---|---|
| `g2core-3axis.steps.txt.gz` | `fluidnc-3axis.nc` | 60 759 lines `<tick> <motor> <direction>` (direction 1 is negative): motor 0 33 001, motor 1 20 503, motor 2 7 255 pulses; none on motors 3 and 4 |
| `g2core-3axis.recording.jsonl.gz` | the same run | 18 534 JSON lines: header, 17 526 `seg`, 851 `out` (pins 4, 5, 6 only), 13 `cmd`, `pm`, `en`, `tx` (replies and status reports) and the `end` record with `pos` 1, 1, 1 251 and the per-motor hashes; two runs byte-identical |
| `g2core-3axis.events.txt.gz` | the same run, `machsim-ctl run --events` | the adapter's output byte for byte (gate test): 32 `0 G` lines, `0 I 1`, 53 433 `S` lines, 4 004 `M` lines, `T 1`, `T 2`, `C 1 0`, `C 0 0`; last step at 21.84 s on the unrebased clock (22.87 s simulated in 0.52 s wall); two runs byte-identical |

Comparison with grblHAL and FluidNC on the same program (steps, extremes in steps from the start; 250 steps/mm):

| | X | Y | Z | final |
|---|---|---|---|---|
| g2core steps | 33 001 | 20 503 | 7 255 | 1, 1, 1 251 |
| grblHAL steps (`grblhal-3axis-nog81.events.txt.gz`) | 33 000 | 20 498 | 7 250 | 0, 0, 1 250 |
| FluidNC steps (`fluidnc-3axis.events.txt.gz`) | 33 000 | 20 500 | 7 250 | 0, 0, 1 250 |
| g2core min..max | 0..7 501 | 0..6 251 | -250..1 251 | |
| grblHAL min..max | 0..7 500 | 0..6 249 | -250..1 250 | |
| FluidNC min..max | 0..7 500 | 0..6 250 | -250..1 250 | |

The final positions are one step (0.004 mm) apart, the extremes at most two steps (0.008 mm).

Findings (evidence in the ignored tests of `machsim-firmware-io/tests/all/g2core_live.rs`):

- **One step over (criterion 5).** The pulses of every axis end one step over on a positive move and exact on a negative
  one, and g2core's own last status report says X 0, Y 0, Z 5 mm while its `end.pos` says 1, 1, 1 251: it is g2core's own
  step generation, not our setup or the adapter. Single moves: `G1 X1` ends at 251 steps, `G1 X-1` at -250, `G1 X2.5` at 626,
  `G1 X1 Y1` at 250 and 250 (a diagonal is exact), `G1 X1` then `G1 X0` at 0, `G1 X-1` then `G1 X0` at 1. The planner's own sum
  of the `seg` steps is X 0.001, Y 0.001, Z 1 250.000003: the extra pulse comes from the float remainder (a hair above a whole
  step) that the DDA turns into a pulse and the following-error correction (`fe`, 0.999 at the end) has no later segment left
  to take back. The adapter keeps g2core's pulses unchanged; a run ends 0.004 mm over on every axis it moved positively.
- **Close pulses (criterion 6).** Minimum interval between two steps of one axis: X 62.5 us (25 DDA ticks), Y 2.5 us, Z 2.5 us
  (one tick). Pulses closer than 40 us (the program's feed limit is 48 us): X 0, Y 2, Z 1, three in all, of 17 526 segments.
  All three straddle the first tick of a new block (the ignored test c06 compares them with the `--meta` lifecycle records:
  blocks 6 to 7, 26 to 27 and 1 to 2): g2core's DDA writes an extra correction pulse when it loads a block. g2core's own
  behaviour; the adapter does not remove them (at most one per block boundary).
- **Spindle (criteria 8, 9).** Pin 4 is the enable (low while the spindle runs), pin 5 the direction (high is `M3`, low `M4`),
  pin 6 the PWM duty; with the shipped setup (`p1csl` 0, `p1csh` 24 000, `p1cpl` 0, `p1cph` 1) the duty is `S` / 24 000, so
  `S12000` is 0.5 and `S8000` 0.333. g2core ramps the duty 5 rpm per millisecond and holds the next block until the speed is
  reached (2.4 s for S12000, 1.6 s for S8000): the event file keeps the ramp, one `M` line per change (`M 1 0 5`, `M 1 0 10`,
  ... `M 1 0 12000`), 4 004 lines in this run.
- **Tool change (criterion 10).** g2core's simulator writes no tool event: `T1 M6` is two `cmd` records and no pin changes.
  The adapter writes `T <n>` from the program text (the last `T` word before an `M6`) at the tick of the line's first `cmd`
  record. It is held behind a dwell and behind the spindle ramp before it, because a command is prepared a little before it runs.
- **Coolant (criterion 8).** The host build has no coolant output (`FLOOD_ENABLE_OUTPUT_NUMBER` and `MIST_ENABLE_OUTPUT_NUMBER`
  default to 0 at compile time, there is no setting for them), so `M8` and `M9` leave no `out` record: the `C` lines come from
  the `cmd` records and the program text as for tools. `M2` and `M30` turn the coolant off in g2core (upstream finding 35 of
  its `sim/docs/simulator.md`) and so in the stream.
- **Program lines (criterion 11).** The `seg` records carry no program line (`k`, `v0`, `v1`, `st`, `fe`, `dt`); the `cmd`
  records carry the `N` word but only for synchronous commands, and the status reports (`line`) come every 100 ms. So there
  are no `L` lines: the G-code panel of 8s5x shows the program and does not follow it.
- **Idle (criterion 14).** Tick 0 is g2core's tick 0; its start-up (160 000 DDA ticks, 0.4 s) and the spindle ramp before the
  first move are plain time before the first step, which `--idle-gap` replaces by the gap. A dwell (`G4`) after the first
  step is plain time, one before it is a busy stretch inside the opening idle group (`I 0`, `I 1`), so it stays in a rebased
  file with any gap.

Dialect differences (line, grblHAL meaning, g2core meaning):

| Line | grblHAL | g2core |
|---|---|---|
| `G98 G81 X5 Y20 Z-3 R2 F200`, `X10`, `X15`, `G80` (`grblhal-3axis.nc`) | three drill holes | `G81` is answered with status 131 (Gcode command unsupported) and nothing is moved for it; `X10`, `X15` and `G80` are accepted and move nothing (the run of `grblhal-3axis.nc` has the same pulses as the run of `fluidnc-3axis.nc`); the stream has no holes |
| `T1 M6` | `<Tool>` hold until the sender sends `~` | accepted at once, no tool event in the recording: `T <n>` from the program text |
| `M3 S12000` | spindle at 12 000 at once | PWM ramp 5 rpm per millisecond, the next block waits for it |
| `M8`, `M9` | flood on and off | accepted, no output pin in the host build: `C` lines from the `cmd` records |
| `M30` | program end | program end, spindle and coolant off |
| `N<n>` words | a line number | the line number g2core puts in its `cmd` and status records (the launcher numbers every line) |

## Stream format 5 goldens (spec hzak criterion 5), written 2026-12-13

`stream5-<name>.txt.gz` hold every `Position`, `StockDelta`, `Tool` and `ToolChange` line (one per line) that a run played
at max speed produced with the code of commit e5168b6, the last one before stream format 6. `fast-a` and `lines` are the
recorded runs of the same names without stock, `fast-a-cut` is `fast-a` with the default stock (cell 0.5 mm, so
`StockDelta`), `changer` is two tool changes of 5 s on a manual changer. Scenarios: `format_5_scenarios` in
`machsim-core/tests/all/stream_hzak.rs`; the test compares byte for byte.

## Programs written for spec hzak (no recording)

| Fixture | Use |
|---|---|
| `long-wait.nc` | 3 000 comment lines and two moves: keeps the stand-in firmware busy for a few seconds, so that a test can act on a live run that is still running (Stop, `Error running`). |
| `tail-run.nc` | One move, then a `(run 30)` comment: the stand-in (and the LinuxCNC stand-in) keep reporting a running firmware for 30 s after the last `ok`, like a planner buffer that is still cutting. A Stop in that tail must still reach the firmware (criterion 24). |
| `fluidnc-dies-late.nc` | A move to X 5, then a long one to Y 100 with `(die)`: the FluidNC stand-in writes the long move to the tap file in one go and exits. The converter is still behind when the server sees the exit; the clients must get every step before `Error failed` (issue #63). |
| `dies-late.nc` | One move, then `(die)`: the stand-in exits after the move's events are written. The clients must get those events before `Error failed`. |
| `plate-at-job.nc` | `T1 M6`, then `G53 G0` to machine X 80 Y 40 and a `G91 G38.2 Z-60 F200` probe: finds the plate of `config/jobs/probe-demo.toml` where the job puts it (nightly, criterion 27). |
| `m0-change.nc` | `T1 M6`, a cut to X 30, `M5`, `M0` (line 9), a second cut to X 50: the program pause where the customer changes the tool by hand (hzak criterion 36, stand-in tests and screenshots). |
| `scenarios/*.toml` | Spec kthx part A: `settings.toml` (the job `probe-demo` and three axis speeds) and one file per scenario error of criteria 2 and 3 (`bad-*.toml`), the line and column of the error written by hand in `machsim-ctl/tests/acceptance_kthx.rs` and `machsim-core/tests/all/scenario_kthx.rs`. |
| `scenarios/golden-*.toml` | Spec 2vw2 part C: the text `scenario_toml` writes (`--print-scenario`, `SaveSetup`) for a sender with a tcp address and a pty, a pty alone, a program, a recording and the idle setup, byte for byte (`machsim-core/tests/all/scenario_2vw2.rs`). Rewrite them with `MACHSIM_WRITE_FIXTURES=1` on `c36_the_printed_text_of_each_shape_is_its_golden_file` when the writer changes on purpose. |
| `dump-3axis.json` | The end dump of `grblhal-3axis.nc` on the built grblHAL with `scenarios/settings.toml` and `--tcp 49713` (kthx criterion 8, byte for byte). Rewrite it with `MACHSIM_WRITE_FIXTURES=1` on the ignored test `c08_the_dump_of_the_spike_on_the_built_simulator_is_the_fixture` when the format version changes. |

## Laser (spec qrdr parts A and B), recorded 2026-12-16

grblHAL Simulator `63fd410`, core `ed377fe`, with the tap patch of this repository (the PWM path: `Q` events, `M` with three
decimals, `spindle_update_caps`), run with `machsim-ctl run --scenario tests/fixtures/scenarios/laser.toml --gcode <program>
--speed 0 --rebased <file> --dump <file>` (job `laser-demo`: `diode-laser-10w` with `$32=1`, `$30=1000`, `$31=0` and `$110=5000`
sent first). Rebased (gap 1 s). Replaced by hand with this README updated, never by a test.

| Fixture | G-code input | Expected |
|---|---|---|
| `laser-mode.nc` | the program of qrdr criterion 2 (no recording: the real-firmware tests run it) | `Q 500.000 100 200` before the first step of `G1 X1`; `M 1 0 250.000` after its last step; `Q 0.000` before `G0 X3`; `M 1 1 0.000` for `M4 S800` |
| `laser-square.events.txt.gz` | `config/programs/laser-square.nc` | 145 000 steps (X and Y only), 58.9 s; `M4 S500` square 5.0 to 24.9 s (the power rises to 500.000 and falls at the corners), beam off 24.9 to 30.74 s, `M3 S500` diagonal 30.74 to 37.06 s (its `M 1 0` line is at 29.74 s, the `Q 500.000` one second later, where the first step after the idle gap is), beam off to 42.09 s, `M3 S1000` line from 42.09 s (`M` at 41.09 s, `Q 1000.000` at 42.09 s); no `Q 0.000` after the last `G1` (`M5` switches the output off at 47.07 s); no warning |
| `laser-cnc-program.nc`, `laser-cnc-program.events.txt.gz` | a mill program on a laser: `M3 S300`, `G1 X30`, `T2 M6`, `G0 Z5`, `G1 X50` | `T 2` at 5.83 s (`tool_change_on_laser`), the first Z step at 6.83 s (`z_without_axis`), `Q 300.000 60 200` while `G1` is lit; the dump's `warnings` list both once |

## Laser dose map and framing (spec qrdr parts C and D), recorded 2026-12-17

grblHAL Simulator `63fd410` with the tap patch of this repository (the `Q` event), run with `machsim-ctl run --scenario
tests/fixtures/scenarios/<scenario>.toml --gcode <program> --events <file> --rebased <file> --exit-when-idle` as fast as
possible (speed 0), rebased (gap 1 s). `laser-dose` is the 10 W diode laser on the plywood sheet at the default speeds,
`laser-fast` sets `$110=$111=12000` and `$120=$121=2000` (F6000 is reached), `laser-curve` is `diode-laser-curve` with job
`laser-curve`. Replaced by hand with this README updated, never by a test. The `.nc` files have a first line that is a comment
without nested parentheses (grblHAL answers `error:93` to nested ones).

| Fixture | Program, scenario | Expected |
|---|---|---|
| `laser-line.events.txt.gz` | `laser-line.nc` (`M3 S1000`, `G0 X5 Y10.05`, `G1 X55 F300`), `laser-dose` | `Q 1000.000` about 3 ms before the first step of the line; no `Q 0.000` after it; the row Y 10.0 to 10.1 has 13.33 J/mm² for X 10 to 50 (criterion 19); no `M` or `I` event after the last step |
| `laser-line-2pass.events.txt.gz` | `laser-line-2pass.nc`, `laser-dose` | the line twice; the second pass cuts the row through (20.9 J/mm² and more) |
| `laser-line-m4.events.txt.gz` | `laser-line-m4.nc`, `laser-dose` | the same line at `M4`: the `Q` values rise with the speed (criterion 21) |
| `laser-raster.events.txt.gz` | `laser-raster.nc`, `laser-fast` | 101 lines of 20 mm every 0.1 mm at `M4 S1000 F6000`: 1.0 J/mm² for X 25 to 35, Y 22 to 28 (criterion 22); 3.6 MB |
| `laser-frame.events.txt.gz` | `laser-frame.nc`, `laser-fast` | a `G0` frame X 0 to 260, Y 0 to 180, the same frame at `M4 S10 F3000`, the raster, home: `travel` 0 to 260 x 0 to 180, `marked` the raster's box (criterion 29); 4.9 MB |
| `laser-power-grid.events.txt.gz` | `laser-power-grid.nc`, `laser-curve` | five 10 mm lines at `M3 F600`, S 100, 250, 500, 750, 1000, each about 2.0 s from its `Q` to the `Q 0.000` that ends it (criterion 26) |
| `laser-still.events.txt.gz` | `laser-still.nc`, `laser-dose` | `M 1 0 300.000` after the last step of `G1 X1` (criterion 31) |
| `laser-dwell.events.txt.gz` | `laser-dwell.nc`, `laser-dose` | a lit `G1 X2`, a dwell, `M 0 0 0.000` (criterion 31) |
| `laser-outside.events.txt.gz` | `laser-outside.nc`, `laser-dose` | a lit `G1 X20` at Y 205 (criterion 32) |
| `laser-engrave-cut.events.txt.gz` | `config/programs/laser-engrave-cut.nc`, `laser-fast` | a 20 x 10 mm raster at `M4 S600 F1500` and a circle of 30 mm in two passes at `M4 S1000 F300`: 8.76 mm² cut through on plywood; the screenshots of part C use it |

`stream12-dose.jsonl` holds one `DoseDelta`, one `Meter` and one `Warning` line, the golden of the format 12 messages (compared
by `machsim-core/tests/all/playback_dose_qrdr.rs`).

## Table and travel (spec mr92 part B)

| Fixture | What | Used by |
|---|---|---|
| `table-dip.events.txt.gz` | Made by hand (not recorded): T1, spindle on, the tip goes to X 100 Y 100, down to machine Z -70, up to -50, down to -65, moves to X 150 and up to 0, at 250 steps/mm and 250 microseconds a step. With `probe-router` (or the fixture config's `dip-router`) and `probe-tools` (T1: gauge length 40) the tip goes below the table top (-100) twice. | the screenshot tests of part B |
| `table-config/` | A config folder with `offset-router` (a `[table]` with a `size` and an `offset`), the material `pine-sunk` (its bottom 30 mm below that table) and copies of `dip-router` (the probe router without its pads), `probe-tools`, `pine-probe`, `pine`. | the screenshot tests of part B |

## Tool change with automatic touch-off (spec zr2q part A-i), recorded 2026-12-26

grblHAL Simulator `63fd410`, core `ed377fe`, with the tap patch of this repository (`on_probe_toolsetter` hook, the `U` line, the
`R tool` stretch), `$341=3`, run with `machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-mode3.toml --gcode
tests/fixtures/tool-change-mode3.nc --speed 0 --events <raw> --rebased <file> --dump <file>` (the built-in sender sends 0xA3
and `~`). Events are rebased (gap 1 s). Replaced by hand with this README updated, never by a test.

| Fixture | Input | Expected |
|---|---|---|
| `tool-change-mode3.events.txt.gz` | `tool-change-mode3.nc` | `$H`, a move to X 100 Y 60 Z -20, `T2 M6` (Z to its home, `R tool`), the touch-off at the setter (X 250 Y 150, G59.3 Z -40; `U 2` at the first probe's start, `P 1`, `P 0`, `P 1`, `P 0`), the return, `T 2` at X 100 Y 60 Z -20, `R idle`, then `G0 X120`; 237 099 lines |
| `tool-change-mode3.dump.json` | the same run | `states` `home`, `idle`, `tool`, `idle`; `$#` G59.3 250, 150, -40; PRB 250, 150, -57.5 (the setter's top -90 plus T2's gauge length 32.5); TLR -57.5; TLO 0 |

## The setter fails during a tool change (spec zr2q part A-ii), recorded 2026-12-27

Same firmware and tap as above plus the forced probe level (`input probe <on|off|auto>`), `$341=3`, run with `machsim-ctl run
--scenario tests/fixtures/scenarios/<scenario>.toml --gcode tests/fixtures/<program> --speed 0 --events <raw> --rebased <file> --dump <file>`
(the built-in sender sends 0xA3 and `~`; it stops at the alarm). Events are rebased (gap 1 s). Replaced by hand with this README
updated, never by a test.

| Fixture | Input | Expected |
|---|---|---|
| `tool-change-probe-closed.events.txt.gz`, `.dump.json` | `tool-change-probe-closed.toml`, `tool-change-fail.nc` | `T1 M6` touches off (`U 1`, two probes, `T 1`); the fault `F 0` (`P 1`) before `T2 M6`; `U 2`, `R alarm`, `A 4`, `U 1`; no `T 2`; the dump has `alarms` `[4]`, `tool` 1, `Pn:P` in the status |
| `tool-change-probe-open.events.txt.gz`, `.dump.json` | `tool-change-probe-open.toml`, `tool-change-fail.nc` | the same up to `F 0` (no `P 1`), then `U 2`, `R alarm`, `A 5` at Z -70 (G59.3 Z -40, `$342` 30), `U 1`; `$#` `[PRB:250.000,150.000,-70.000:0]` |
| `tool-change-probe-box.events.txt.gz`, `.dump.json` | `tool-change-probe-box.toml`, `tool-change-mode3.nc` | the fault fires in the box at the setter above the G59.3 Z, then `U 2`, `A 5`, `U 0` (no tool before); `tool` null |

## Messages and the manual touch-off modes (spec zr2q part A-iii), recorded 2026-12-27

Same firmware and tap as above plus the `W` line (the firmware's `[MSG:...]` lines in modes `$341` 1 to 3; adrs D5, D6).

`tool-change-mode3.*` was **re-recorded** with the command of the part A-i section; against the part A-i recording the event file has
the same lines except two new `W` lines (`W ` after `$H`, `W Reference tool length offset established` during the second probe; plan.md
shows the comparison), and the dump the same keys plus `messages`. `tool-change-probe-{closed,open,box}.*` were not re-recorded then;
the recording of issue 136 (below) did, and they have the `W` lines now. A recording without `W` lines is any file of a run with `$341=0`
(`tool-length`, `3axis-fast-a`).

`tool-change-mode1.*` and `tool-change-mode2.*` are recorded by `python3 tests/support/record_manual_tool_change.py <1|2>
tests/fixtures/tool-change-mode<1|2>` (needs `cargo build -p machsim-ctl` and the built simulator): a test sender over TCP with the
scenarios `tests/fixtures/scenarios/tool-change-mode{1,2}.toml`, `--speed 0`, the event file rebased (gap 1 s). Replaced by hand with
this README updated, never by a test. The two runs of the script are equal (event file and transcript, checked twice). The transcript
is every line the sender sent (`> text`) and every line the firmware wrote back (`< text`), the status lines left out except the ones
a wait ended on (shortened to state and `MPos:`).

| Fixture | Input | Expected |
|---|---|---|
| `tool-change-mode2.events.txt.gz`, `.dump.json`, `.transcript.txt` | `$H`, a move to X 100 Y 60 Z -20, `T2 M6`, 0xA3, `~` (too early), `$TPW`, `~` | `Tool` at the setter (X 250 Y 150 Z -40) from the `M6` on; `messages` `""`, `Warning: Perform a probe with $TPW first!`, `Press cycle start to continue.`, `""`; `U 2`, `P 1`, `P 0`, `P 1`, `P 0`, then `T 2`; `states` `home`, `idle`, `tool`, `idle` |
| `tool-change-mode1.events.txt.gz`, `.dump.json`, `.transcript.txt` | the same, with a `$TPW` that touches nothing (`error:47`) and two jogs to the setter before the probe | `Tool` over X 100 Y 60 at Z 0; `messages` `""`, the warning, `Probe failed, try again.`, `Remove any touch plate and press cycle start to continue.`, `""`; no `P` before the failed probe's message; no alarm |

## Recording again and the comparison with a fresh run (issue 136)

`machsim-ctl/tests/fixtures_136.rs` has one row per `*.events.txt[.gz]` file: the command that records it again, or the reason it
cannot be compared. The ignored test `a_fresh_run_of_every_reproducible_fixture_equals_the_committed_file` runs every command with the
built simulator (`scripts/build_grblhal.sh`; about 2 minutes, `--profile nightly`) and compares the rebased file line by line with the
committed one; every case is run once. The steps of a run are the same in every run, busy host or not (issue 139, the list below), and so is the order of
the lines within one tick (issue 140, the last entry below): nothing is sorted, a case that DIFFERS is a regression, not the load of the host. The test in the normal suite
fails for a fixture without a row. Neither writes a fixture: a file that differs is kept below `target/tmp/fixtures-136/` and replaced
by hand, with this README updated.

- **Recorded again on 2026-12-29 with the simulator of the patch of issue 135 (`38e0482acf3e757e`):** `laser-still`, `laser-outside`,
  `laser-square`, `laser-cnc-program`, `laser-engrave-cut`, `laser-frame`, `3axis-fast-a`, `3axis-fast-b`, `3axis-realtime`,
  `3axis-lines`, `grblhal-3axis-nog81`, `tool-length`, `tool-length-fixed` (and the copies of `3axis-fast-a` and `3axis-lines` in
  `config/programs/`). Why they differed: the `M`, `C` and `T` lines after a motion carried host latency in their tick until the grbl
  thread wrote the idle mark first (c397184) and checked and wrote it under the handler lock (75f58f4); `Q` after an idle gap sits on the
  first step after the gap since the rebase of d634d97; the `M` line has three decimals since 91cf33b; `tool-length-fixed` lacks the 1 s
  gap after a probe that the simulator writes since the idle mark of a probe. `3axis-fast-a`, `3axis-fast-b` and `3axis-realtime` are
  now the same file, as the rebase removes the pace of the sender. Their transcripts are of the first recording and stay.
- **`3axis-fast-a` and `3axis-lines` as of 2026-12-11** are kept as `stream5-input-fast-a.txt.gz` and `stream5-input-lines.txt.gz`: the
  goldens `stream5-*.txt.gz` were written by the code of e5168b6 from them, and a golden made from the new files would compare the code
  with itself.
- **Recorded again on 2026-12-30:** `tool-change-probe-closed`, `-open` and `-box`, with the table scenarios
  (`tool-change-probe-<name>.toml`; `tool-change-fail.nc` for closed and open, `tool-change-mode3.nc` for box) and the dump of the same
  run. They were kept old for a while because two tests wanted files without `W` lines; those tests read the mode-0 recordings
  (`tool-length`, `tool-length-fixed`, `3axis-fast-a`) now. The old files had the same two faults as the others (the `W` lines of 39b1dab
  were missing, and `M`, `C` and `R run` after the last motion stood 140 000 ticks, 8.8 ms, late: host latency, as in `tool-change-mode3`
  before it was recorded again); the new ones have the three lines of the last tick at 815335344, like `tool-change-mode3`. Two runs
  are the same file (the dump differs in the TCP port). The new files have the empty `W` after `$H` (all three) and `W Reference tool
  length offset established` (closed and open).
- **`old-3axis-fast-a.txt.gz`, `old-3axis-fast-b.txt.gz` and `old-3axis-realtime.txt.gz`** are the three recordings of 2026-12-11. They
  differ in the ticks of the `M`, `C` and `T` lines after a motion, and the tests that compare the three over what they share read
  these, as the committed `3axis-fast-a`, `-fast-b` and `-realtime` are one file now (a comparison of a file with itself shows nothing).
- **Cannot be compared:** `stdin-min`, `probe-and-hold`, `door-open`, `estop-alarm`, `tool-length-t2-35.5` (its config is not in the
  repository), the other controllers and `table-dip`; the reason of each is in the table.
- **Steps are the same in every run (issue 139):** `laser-raster`, `laser-frame`, `3axis-lines` and `3axis-realtime` shifted by a few ticks
  on a busy host (`planner_recalculate` recomputes the block in execution from the segment the preparation had reached, and in the
  simulator that depended on when the host ran the grbl thread). The simulator's stepper and clock now wait for the grbl thread where a
  controller's main loop would have run many times (`docs/guides/testing-a-sender.md`, the section on repeatable steps, has the list and
  the limits); no fixture had to be recorded again. The limits: a sender that answers later than 300 ms (`--speed 0`) or 50 ms (a
  speed-up) and a `?` poll every 20 ms or faster on a host with every core busy. **Was open until issue 140** (next entry): the order of `T`, `R idle`
  and the empty `W` on the last tick of `tool-change-mode1` and `-mode2` (31/9 and 24/13/2/1 of 40 runs) and of `F`, `R`, `N` at tick 0 of a held
  start. The comparison of the two modes ignored the order within one tick.
- **`tool-change-mode3` shifted by a constant from the first step on (issue 139, found by 7 of about 1600 runs):** the two delays
  of 50 ms that the homing cycle makes before its first step are 100 ms of busy time in the first idle group.
  When a SysTick polled between the grbl thread's call of the second delay and its start, the end of that delay was written into
  the stretch of the first and the delay then ran as a stretch of its own, so the rebased file had 2 to 50 ms (and some ticks) too
  much in that group: first difference at the first `S`, then a constant offset for the rest of the file (+10 790 ticks in the run
  of the report). The log of three such runs showed the order (`delay_ms`, the closing poll with the stretch open, a second
  stretch); the tap now learns of the delay together with its start (`driver_delay_ms`), and 800 runs beside eight busy loops gave
  the same first group every time (about 1 run in 100 before). No fixture was recorded again.
- **`tool-change-mode3` ended in `ALARM:8` (issue 139, 2 of 1135 runs at rest beside a host with a load of 12):** the homing cycle
  failed in the pull-off after the locate phase of Z, with the exit routine's 2 ms delay and no pull-off step, and the file ended
  there. The stepper interrupt had run on the segment buffer that the grbl thread had reset (the interrupt waits for the grbl thread
  between its timer and its handler, and the grbl thread stops the steppers after the switch) and set a cycle stop that the pull-off
  took for its own end. Shown by the hook `MACHSIM_TAP_STEPPER_LATE_US`, which gives the same trace in every run (before the fix:
  `A 8`, `H Z 0`); a timer that was stopped while its interrupt waited does not fire now.
- **The order of the lines of one tick is the same in every run (issue 140):** `tool-change-mode1.events.txt.gz` and
  `tool-change-mode2.events.txt.gz` were **recorded again** (`python3 tests/support/record_manual_tool_change.py <1|2> <prefix>`, the
  events file only; the dumps differ only in the TCP port and the transcripts not at all). In the old files the empty `W` of the last
  `M6` came after `T 2` (mode 1: `T 2`, `W`, `R idle`) or after `R idle` (mode 2), because the simulator thread wrote it when the last
  byte had left the simulated UART, about 9 byte slots after the grbl thread, which writes `T` and `R`, had put the message in its send
  buffer. The firmware's source says `W` first (`execute_restore` sends `Message_None`, then the state machine calls `gc_tool_changed`
  and goes idle), and the new files have `W`, `T 2`, `R idle` in the last tick; nothing else differs. `hold-start.events.txt.gz` is new
  (`tests/fixtures/hold-start.nc` with `scenarios/input-hold-start.toml`): `F`, `N S`, `R run`, `F`, `N -` at tick 0. The comparing
  test of issue 136 now compares the two modes line by line like the other rows. 100 runs each at rest and 100 beside 8 busy loops
  (shared host, load about 20 to 30) gave one file each, equal to the committed one (`hold-start`, `tool-change-mode1`, `-mode2`), and
  the other recordings compared equal at rest in the ignored suite. A third fault, found in review, is not in these fixtures: the message of a block in
  motion came after a different `S` line in 12 of 200 runs (test `order_140`, hook `MACHSIM_TAP_MESSAGE_LATE_PASSES`); the stepper waits for it now.
  The limits of the fix are in `docs/guides/testing-a-sender.md`.

## A macro changer (spec zr2q part B), recorded 2027-01-02

Same firmware and tap as above, `atc-router` (`[changer] macro`, `config/macros/atc-router/tc.macro`, a setter at X 420 Y 330 with its top
at Z -90), run with `machsim-ctl run --scenario tests/fixtures/scenarios/<scenario>.toml --gcode tests/fixtures/tool-change-macro.nc
--speed 0 --events <raw> --rebased <file> --dump <file> --exit-when-idle` (no `$341`; the harness sends the rack's parameter lines).
Events are rebased (gap 1 s). The run takes about a minute. Replaced by hand with this README updated, never by a test
(`machsim-ctl/tests/fixtures_136.rs` compares them with a fresh run). Re-recorded after the review of part B: the macro now saves and puts back the program's modal
state and probes with an absolute move, so its `L` events carry other macro line numbers and the program's header names the full command; the steps are the same.

| Fixture | Input | Expected |
|---|---|---|
| `tool-change-macro.events.txt.gz` | `tool-change-macro.nc`, scenario `tool-change-macro.toml` | `M61 Q1` (`T 1`), a move to X 300 Y 300 Z -20, `T2 M6`: the macro lifts Z to 15, goes to slot 1 (X 150, Y 380), down to Z 0 and up, to slot 2 (X 200), down and up, over the setter (X 420, Y 330), probes down (`P 1` at Z -90, `P 0` on the way up), goes back to X 300 Y 300 Z -20, then `T 2`; `W drop`, `W pick`, `W measure` before the first step, `W return` after the probe; no `R tool`; 374 432 lines |
| `tool-change-macro.dump.json` | the same run | `tool` 2, `messages` `drop`, `pick`, `measure`, `return`, `changer` `in_spindle` 2 with slot 2 `present` false, no `states`; end position X 120 Y 300 Z -20 (the program's `G0 X120`) |
| `tool-change-macro-closed.*` | scenario `tool-change-macro-closed.toml` (pin `probe` forced closed at line 6) | `A 4` at the macro's probe start, `W Warning: error 9 in macro P99.macro`, no `T 2`; `tool` 1, machine over the setter at Z 15; `error:9` for the line |
| `tool-change-macro-open.*` | scenario `tool-change-macro-open.toml` (pin `probe` forced open) | the probe runs its whole travel: `A 5`, the same warning, no `T 2`; `tool` 1, machine at X 420 Y 330 Z -120 |

## Lost steps (spec ds2m part A), recorded 2027-01-02

Same firmware and tap as above, `$341` untouched, on the machines of `tests/fixtures/lost-steps-config/machines/` (a stall limit in
the machine file changes no event, only what the core makes of them): run with `machsim-ctl run --speed 0 --events <raw> --rebased
<file> --gcode <program> --exit-when-idle` and `--scenario tests/fixtures/scenarios/lost-steps-levels.toml` or `--config
tests/fixtures/lost-steps-config --machine model`. Events are rebased (gap 1 s). Each run takes about a second. Replaced by hand with
this README updated, never by a test (`machsim-ctl/tests/fixtures_136.rs` compares them with a fresh run).

| Fixture | Input | Expected |
|---|---|---|
| `lost-steps-levels.events.txt.gz` | `lost-steps-levels.nc` (five levels 500/20, 625/25, 781/31, 976/38, 1220/47 in mm/min and mm/s^2, each `G1 X50`, `G4 P0.2`, `G1 X0`, `G4 P0.2`), machine `model-accel` (`max_rate = 1000`, `max_accel = 40` on X and Y) | 125 000 steps on X; the core finds ten warnings on X: none at levels 1 to 3; level 4 per leg `near_limit` accel (36.023) and rate (900.496); level 5 per leg `near_limit` accel (36.373), `lost_steps` accel (40.201; -128 out, +64 back) and `near_limit` rate (900.255); ends with `lost_steps.x` -64, `position.x` 99.744 at a commanded 100.000 |
| `lost-steps-pattern-781.events.txt.gz` | `lost-steps-pattern-781.nc` (Curvyo's pattern: 30 `$J=G90 G53 G21 ...` legs of 10 mm, `$110`/`$111` 781, `$120`/`$121` 31), machine `model` (`max_rate = 1030` on X and Y) | no warning |
| `lost-steps-pattern-976.events.txt.gz` | the same at 976/38 | 24 `near_limit` (rate), 12 on X and 12 on Y, no `lost_steps` |
| `lost-steps-pattern-1220.events.txt.gz` | the same at 1220/47 | 24 `near_limit` and 24 `lost_steps` (rate; 12 each on X and Y), `lost_steps` -384 on X and Y, `position` 98.464 at a commanded 100.000 (1.536 mm off the mark) |
| `lost-steps-none.dump.json` | the dump of `3axis-fast-a.events.txt.gz` on the built-in machine, written with the code before spec ds2m | byte for byte what the core still writes without the limit keys (no `commanded`, no `lost_steps`) |
