# Fixtures: recorded grblHAL Simulator runs

Recorded once by the spike of issue #2 (branch `spike/firmware-tap`, `spike/README.md`; never merged) on
2026-12-11. A fixture is replaced by hand with this README updated, never by a test (spec w51j).

- Simulator: [grblHAL Simulator](https://github.com/grblHAL/Simulator) `63fd410`, core `ed377fe`, with
  `firmware-patches/grblhal-sim-event-tap.patch` (the spike's `-E` tap, unchanged).
- Event line: `<tick> S <step_bits> <dir_bits>`, `<tick> M <on> <ccw> <rpm>`, `<tick> C <flood> <mist>`,
  `<tick> T <tool>`, `<tick> I <0|1>` (idle marker, spec yq50; none of the fixtures below has it); 16 MHz tick; bit 0 = X, 1 = Y, 2 = Z; direction bit set = negative.
- Expected values in the tests are written by hand from the spike's `summary.txt` and the `?` replies
  in the `*.transcript.txt` files here (default machine: 250 steps/mm).

| Fixture | G-code input | How it was run | Expected |
|---|---|---|---|
| `stdin-min.events.txt` | `stdin-min.input.txt` (`G1X10F600`, `G1X0`) | stdin, `-n -t 0 -E` | 5000 steps (2500 each way, all X), 6 coolant/spindle lines, final X 0 |
| `3axis-fast-a.events.txt.gz`, `3axis-fast-b.events.txt.gz` | `grblhal-3axis.nc` | TCP sender, `-t 0` (as fast as possible), two runs | 71 983 steps; X 33 000, Y 20 498, Z 19 250; final `MPos:0.000,0.000,5.000`; tools T1, T2 (transcript: `3axis-fast-a.transcript.txt`) |
| `3axis-realtime.events.txt.gz` | `grblhal-3axis.nc` | TCP sender, `-t 1` (real time) | same steps and directions as `a` and `b`; only idle gaps differ (transcript: `3axis-realtime.transcript.txt`) |
| `probe-and-hold.events.txt` | `probe.nc` then `hold.nc` | TCP sender, probe pin toggled on stdin, `!` and `~` | 10 600 steps (X 10 000 out and back, Z 600 down); final `MPos:0.000,0.000,-2.400` (transcript: `probe-and-hold.transcript.txt`) |
