# ADRs for "Laser cutter support"

- [dnm7](../../docs/adr/dnm7-laser-model-and-power-from-the-firmware.md) (new, Proposed, needs-customer for the material
  model, Frage zne9): the power comes from the PWM path of the patched driver as the `Q` event, S in thousandths, `$30`/`$32`
  without restart (part A); the sheet is a 2D dose map with per-material thresholds and a top-hat beam of width `kerf`
  (part C); only step-clock time counts. This spec builds all of it.
- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): open problem 3 (rpm stuck at 1000) is closed by
  dnm7; the tap stays one patch file applied at build time, now with driver changes (`src/driver.c`) and no core change.
  Proposed (Frage yw06 default A).
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): `kind`, `[laser]` in machine and material files are optional
  keys of the existing formats; `format_version` of the files stays 1. The "kinematics enum when a second kind exists" of
  whf1 is not triggered: a laser is the same Cartesian gantry with another head. Proposed.
- [9vs7](../../docs/adr/9vs7-machine-catalog-from-the-open-machine-database.md): laser entries get three more mapping rows
  (power, `s_max`, air assist) with assumed constants and become runnable; nothing else of the catalog changes. Proposed.
  Cross-spec note (2026-12-14) shared with 95sn and s9ke, with the laser entry's path from the catalog through the picker to
  this model: [95sn's adrs.md](../95sn-machine-catalog-from-the-open-database/adrs.md) ("Cross-spec note").
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): the dump gains the key `laser` (new keys keep
  `format_version` 1); the setup order gains the machine's lines in front of the scenario's settings. Proposed.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): pure in `machsim-core`: `Q` and decimal S parsing, the power
  curve, the counted-time rule, the dose map and deposition, the warnings, the dump key, the stream messages; in
  `machsim-firmware-io`: the patch, the setup lines, rebasing `Q`; in `machsim-server`/`machsim-ctl`: sending the setup
  lines; in `machsim-app`: head, beam, sheet texture, readout. No new crate, no new dependency.
- [ad4v](../../docs/adr/ad4v-licence-and-firmware-boundary.md): the driver change is ours, in the patch file, applied at
  build time; nothing is linked or vendored. Accepted.
- Specs: [kthx](../kthx-test-harness-scenario-dump-faults/specification.md) (scenario, dump), [hzak](../hzak-job-setup-in-the-app/specification.md)
  (job, sheet size, live Start), [m585](../m585-stock-removal-3axis/specification.md) (vertex thinning, delta messages),
  [n030](../n030-tool-length-sensor/specification.md) (inputs file without probe lines on a laser).

Dated notes (2026-12-14, architect, Proposal; each reversible in one PR):

- **Fixed-point S.** `Rpm(u32)` cannot hold `12000.000` or `M4`'s fractions. The event and stream carry S as an integer count
  of thousandths (a newtype; its name is the implementer's), parsed from text without a float, so equal text gives equal
  values on every host. The readout rounds for a mill ("12000 rpm") and shows up to three decimals for a laser.
- **No `laser mode` flag in our model.** Whether `$32` is 1 is visible only in what the firmware does (power 0 outside
  motion); our side never mirrors the firmware's settings. The setup sends `$32=1` for a laser, and the warnings judge the
  events, not the setting.
- **Why only step-to-step time counts.** `M` events and idle gaps carry the host's clock (kthx note on criterion 9, issue
  #68); a power meter or a dose that included them would differ between runs. A lit beam with no motion is therefore a
  warning without dose; Curvyo's power tests fire during motion, which is exact.
- **Why 16 000 000 cells for the dose map.** A 400 x 400 mm diode-laser bed at the 0.1 mm a typical kerf needs is exactly
  that; one `u32` per cell is 64 MB, drawn as one texture (no mesh), so the heightmap's 4 000 000 limit (a mesh limit) does
  not apply. Larger sheets are coarsened as hzak does and warn when the cell exceeds the kerf.
- **Cell-averaged, not point-sampled.** Sampling at cell centres aliases raster engraving (a 0.1 mm line pitch on 0.1 mm
  cells gives every row one line or two); the area-proportional strip keeps the energy exact (criterion 20) and raster
  dose right for any pitch at or above the cell. The cost, a thin line on coarse cells averaging down, is the warning.
- **Catalog values follow ADR 9vs7.** The database leaves out what a vendor does not state; the simulator needs a number,
  so power, `s_max` and air assist get named constants marked `assumed`, exactly as 9vs7 does for steps per mm and the
  laser's Z. Own machine files use 250 steps/mm, the simulator's default `$100`/`$101`, because the machine file does not
  set the firmware (ed3f known limit).
- **Out-of-repo controllers.** LinuxCNC and FluidNC get `Q` from their existing taps later (ADR dnm7 Consequences); until
  then a laser machine with `--controller linuxcnc` or `fluidnc` runs with `M` events only, and `by_s` stays empty.
- **Criterion 6 as written cannot be met (lead proposal, 2026-12-16).** It compares the patched simulator with an unpatched one,
  but the tap patch already on `main` costs 0.36 s against 0.23 s unpatched on `grblhal-3axis.nc` (implementer, median of 7), so
  every build with a tap fails "within 5 percent of unpatched", and no unpatched build is in the checkout. Proposed wording: the
  new patch's CPU time is within 5 percent of `main`'s tap (0.358 s against 0.369 s measured), and the base cost of the tap is
  its own issue. The ignored test `c06_the_patch_changes_no_motion` checks what is checkable until the customer decides.
  Update (lead proposal, 2026-12-16, after the tester's re-run with an unpatched build in `firmware/grblhal-sim-unpatched`):
  single runs on the same program give 140-150 ms unpatched against 490-520 ms patched, about 3.5 times, so the base cost of the
  `main` tap is larger than the 0.23 s / 0.36 s above suggest. Blocks are identical, so "the patch changes no motion" holds. The
  5 percent bound against an unpatched build stays unmet and is not asserted; it needs the customer's choice between accepting the
  proposed wording (bound against `main`'s tap) and an issue to make the tap itself cheaper. Nothing in this branch can decide it.
- **Idle gaps in the rebased time base (lead proposal, 2026-12-17).** "Idle gaps never count" cannot hold for a rebased
  file that has no `I` lines, because the gap between two steps then looks like beam time while the beam stays lit
  (`M3` power stays on at standstill). The dump therefore rebases with `rebase_idle_marked`, which keeps one `I 1` per idle
  group on the tick of the event before it; `rebase_idle` and the `--rebased` file of `machsim-ctl` stay as accepted
  (no markers, spec yq50 criterion 14), so the recorded fixtures are unchanged and hold no lit idle group.
- **Texel colour (lead proposal, 2026-12-17).** A texel shows its most dosed cell, not its darkest, so that thin marks
  show on the presets that mark lighter than the sheet (`acrylic-3mm`, `anodised-aluminium`). The cut outline is drawn on
  every uncut texel next to a hole, dosed or not (criterion 23 puts no condition on the dose of the uncut cell).
- **Power table moves to its own section (lead proposal, 2026-12-17).** The UX note puts the power table in the Laser
  section; at 1280 x 800 it pushed Warnings (where `beam_on_still`, `beam_outside_sheet` and `cut_without_air` arrive during
  the run) below the fold. The Laser section keeps the machine rows and the Frame toggle; the table is the "Power" section
  under the warnings. Criterion 27 names the table, not its place.
- **Mills and laser presets (lead proposal, 2026-12-17).** A mill that uses a laser preset as its material ignores
  `[laser]`; with no `--cell` its heightmap cell is coarsened to fit the cell limit, as a job's block is.
- **`beam_on_still` at an `I` event (lead proposal, 2026-12-17).** The spec's Warnings paragraph says the warning also arises
  at the first `I` event after a step with the beam still on. A real run of criterion 19's program does exactly that (it ends
  lit in `M3`, then the sender waits: `I 1`), which criterion 31 says gives none, and the dump (no `I` lines before this
  change) and the live stream (raw `I` lines) disagreed. As built only an `M` event raises it (a lit motion that ended, with any idle group between,
  warns at the next `M`, which is criterion 31's dwell and `M5`); an `I` event ends the counted stretch and nothing else.
  Criterion 31's four cases hold on real runs, and dump and stream agree.
- **Spec text brought in line (lead proposal, 2026-12-17).** Criterion 27, the UX note on the Job tab and the Warnings paragraph
  of part D now say what the two notes above decided: the power table is the Power section under the warnings, and only an `M`
  event raises `beam_on_still`. The customer can veto either at the demo; the code is unchanged. The cut ring of the 1.5 texel
  kerf (plywood) reading dashed at default zoom is accepted: the outline rule (every uncut texel beside a hole) is unit tested and
  the 2-texel acrylic ring is continuous; no spec text demands a continuous ring below 2 texels.
