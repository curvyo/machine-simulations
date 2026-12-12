# ADRs for "Tool length sensor: tool setter and touch plate"

- [neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md): the probe input is driven by precomputed contact rules (`-P <file>`) that the patched grblHAL Simulator evaluates on its own step count after every step and tool change, and reports as `<tick> P <0|1>`; contact model and rule file come from `machsim_core::probe`. Proposed; this spec builds it.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): decision change 4 ("inputs flow back") and open problem 2 (untimed probe input) are answered by neer; the tap stays one patch file, applied at build time, never vendored. Proposed (Frage yw06 default A).
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): setter, plate, `gauge_length` and `[stock] top_z` are optional keys in the existing TOML formats; `format_version` of the files stays 1 (every old file still loads with the same meaning). Proposed.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): contact model, rule text, `P` parsing and gauge-length cutting in `machsim-core` (pure); writing the rule file and passing `-P` in `machsim-firmware-io`; flags in `machsim-server` and `machsim-ctl`; drawing in `machsim-app`. No new crate. Proposed.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): the firmware stays a separate process; the build flag `NGC_EXPRESSIONS_ENABLE` changes nothing about the boundary. Accepted.
- Specs: [ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (config formats, changer, stream 3), [m585](../m585-stock-removal-3axis/specification.md) (stock, tool surface), [yq50](../yq50-front-ends-run-alone/specification.md) (tap, idle rebasing), [b9zd](../b9zd-server-and-3d-view/specification.md) (stream, view).

Dated notes (2026-12-12, Proposal; reversible in one PR):
- **Machine Z is the gauge line.** The tip is machine Z minus `gauge_length`; the default 0 keeps every existing file, fixture and golden test as it is. A per-machine reference length was rejected: it adds a second key for the same thing and makes "the tool is 40 mm long" depend on the machine.
- **Stock top in the material.** `[stock] top_z` (default 0) is needed because a tool with a gauge length cannot reach a stock whose top is at the top of Z travel; the stream already carries `top_z` since m585, so only the file gains a key.
- **Stream format 4.** `Hello.probes`, `tools[].gauge_length` and the `Probe` message are new fields a format 3 client would misread (the tool would be drawn at the wrong height), so the version is bumped, as every earlier change did.
- **Contact at the tool axis.** One integer test per area and tool, the same in Rust and in the patch; the cross-check criterion 13 compares them on a real run. The shape-exact contact (edge of a flat end mill over the pad rim) is out of scope; when needed it changes only `machsim_core::probe` and the rule kinds.
- **NGC expressions in the grblHAL build.** `G43.1 Z[#5063 - #100]` lets the example program measure and apply the offset in G-code alone, so `machsim-ctl run --gcode` and CI need no sender macro. If the define does not build or `#5063` does not hold the probe Z in this core, the implementer stops and the lead decides the fallback (the sender computes `G43.1` from the `PRB` line); the criteria stay.
- **Rule file in the run directory**, next to `EEPROM.DAT`, written fresh for every start; it is not a format we keep (no `format_version` beyond its first line `machsim-probe 1`, which the patch checks).
- **Built (2026-12-12, issue 34).** NGC expressions build and `#5063` holds the probe result in the work coordinates at the
  moment of contact, so the fallback of the sender computing `G43.1` was not needed. Differences from the numbers of the
  specification, found by measuring the real grblHAL: (1) after a contact the Z axis runs on 149 to 150 steps (0.6 mm),
  not at most 140: the stop is not a clean deceleration at 10 mm/s^2. `G10 L20 P1 Z10` right after the probe would put
  the work zero 0.6 mm off, so `tool-length.nc` goes back to the probed point (`G1 Z[#5063] F200`) before it; the cut
  depths of criterion 10 hold with it. (2) `tool-length-fixed.nc` keeps the plate probe and the T1 setter probe and drops
  only the T2 measurement. (3) A `G38` line after a move is a sync point whose idle marker depended on the host; the tap
  patch writes `I 1` at the probe start (the `on_probe_start` hook), which makes criterion 12 hold.

Lead notes (2026-12-12, after review of issue 34):
- **Run-on after contact is 149 to 150 steps, not at most 140.** The specification computed the ideal stop: F200 is 3.33 mm/s,
  and a clean deceleration at 10 mm/s^2 takes 0.556 mm, 139 steps at 250 steps/mm. The real grblHAL needs 149 to 150 steps
  (0.6 mm) on every recorded probe, because the stop after a contact is a feed hold that starts at the next segment, not an
  ideal ramp (measured on `tests/fixtures/tool-length*.events.txt.gz`; the exact segment length was not analysed further).
  The example program returns to the probed point (`G1 Z[#5063]`) before
  it sets the work zero, so the 10 steps over the ideal never reach a cut depth. Criterion text "at most 140" is superseded by this note.
- **Idle marker on probe start.** A `G38` line is a sync point: the core waits for the planner to empty, sets the probe up
  and starts. Whether the sender's poll saw `Idle` between the move before it and the probe depended on timing, so the same
  program rebased (yq50) differently from run to run. The patch (`on_probe_start` hook) now writes `I 1` when the probe
  starts, which closes the wait of the move before it at a fixed place; a probe start is always preceded by an idle span.
- **Disc rule bounds.** The disc test is integer-only in `u64`: a radius is 1 to 65535 steps (zero is an empty area, not a
  line or everywhere), centre and edge values are at most 2^40; the patch rejects anything else when it loads the file, the
  machine file is rejected with file:line:column when the setter's radius is outside that on X or Y.
