# Spike: where to tap real firmware (slice 1 of spec mw9q, issue #2)

Throwaway code on `spike/firmware-tap`, never merged. The result is in ADR aafb on `main`
(`docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md`, section "Spike result").

## Layout

| Path | What |
|---|---|
| `scripts/build_firmware.sh` | Clones grblHAL Simulator and grbl-sim (in GRBL 1.1h) at pinned commits into the gitignored `firmware/`, applies the tap patches, builds both. |
| `patches/grblhal-sim-event-tap.patch` | grblHAL Simulator: `-E <file>`, one line per step pulse, spindle, coolant and tool change, stamped with the simulated 16 MHz clock tick (33 added lines, 3 files). |
| `patches/grbl-sim-pin-tap.patch` | grbl-sim: `-E <file>`, watches the simulated AVR port registers each tick (rising step edges, spindle PWM, coolant); 35 added lines, 3 files (CRLF files). |
| `scripts/sender.py` | Line-by-line sender with `ok` handshake, `?` polling, `~` on the `Tool` state; `tcp <port>` or `pipe -- <command>`. |
| `scripts/run_grblhal_tcp.py` | Starts the grblHAL simulator with `-p`, sends setup and a G-code file, stops it with Ctrl-F so the event file is flushed. |
| `scripts/run_grblhal_probe.py` | G38.2 with the probe pin toggled through the simulator's stdin, then a feed hold and resume. |
| `scripts/summarize_events.py`, `scripts/compare_runs.py` | Steps and final position per axis, step intervals, non-step events; determinism check of two event files. |
| `gcode/` | `grblhal-3axis.nc` (M6, M3/M5, M8/M9, pocket, G81, G2), `grbl11-3axis.nc` (same without M6 and G81), `probe.nc`, `hold.nc`, `throughput.nc`. |
| `transcripts/` | Raw transcripts, event files (`.gz` when large) and `summary.txt` per simulator. |

Event line format (both patches): `<tick> S <step_bits> <dir_bits>` (bit 0 = X, 1 = Y, 2 = Z;
dir bit set = negative), `<tick> M <on> <ccw> <rpm or pwm>`, `<tick> C <flood> <mist>`,
`<tick> T <tool>` (grblHAL only). One tick = 1/16 MHz = 62.5 ns.

## Rerun (from the repository root)

```text
bash spike/scripts/build_firmware.sh
cd firmware
python3 ../spike/scripts/run_grblhal_tcp.py grblhal-sim/build/grblHAL_sim run-hal/a ../spike/gcode/grblhal-3axis.nc 23002      # as fast as possible
python3 ../spike/scripts/run_grblhal_tcp.py grblhal-sim/build/grblHAL_sim run-hal/rt ../spike/gcode/grblhal-3axis.nc 23003 1   # real time
python3 ../spike/scripts/summarize_events.py run-hal/a/events.txt
python3 ../spike/scripts/compare_runs.py run-hal/a/events.txt run-hal/rt/events.txt
python3 ../spike/scripts/run_grblhal_probe.py grblhal-sim/build/grblHAL_sim run-hal/probe 23004 3
# grbl-sim (stdin only; it exits at EOF before the last lines run, see ADR aafb)
mkdir -p run-grbl && cd run-grbl
../gnea-grbl/grbl/grbl-sim/grbl_sim.exe -n -t 1 -E events.txt -b blocks.txt < ../../spike/gcode/grbl11-3axis.nc > out.txt
python3 ../../spike/scripts/summarize_events.py events.txt
```

Host of the recorded runs: Arch Linux x86_64, GCC 16.2.1, 8 cores, Python 3.14; no socat, cmake from
a venv. LinuxCNC and QEMU were not installed; their part of the result is from source and
documentation only.
