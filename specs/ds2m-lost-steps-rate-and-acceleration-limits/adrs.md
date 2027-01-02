# ADRs for "Lost steps: a machine with rate and acceleration limits"

- [aafb](../../docs/adr/aafb-reuse-real-firmware-tap-at-the-step-layer.md): real firmware or nothing. Parts A and B keep it:
  grblHAL runs unchanged and does not know about the loss; the loss is a property of the machine behind its step outputs.
- [0nvx](../../docs/adr/0nvx-crate-layout-core-io-app.md): all of it in `machsim-core`, no new crate, no new dependency.
- [whf1](../../docs/adr/whf1-machine-config-and-stock-model.md): five optional keys per axis, `format_version` 1. Dated note.
- [kjrm](../../docs/adr/kjrm-test-harness-scenario-dump-faults.md): two dump keys, two warning kinds, dump `format_version` 1.
  Dated note.
- [f8dh](../../docs/adr/f8dh-switches-and-control-inputs-from-the-model.md) and
  [neer](../../docs/adr/neer-feedback-from-simulation-into-firmware.md): switches, probe and fault boxes are decided in the tap
  from the firmware's steps. Unchanged by A and B; part C (Frage vdq7 B, Frage ajp3 B) changes them and needs its own ADR.
- No new ADR for A and B: every decision below stays inside this spec and is reversible in one PR.

Dated notes (2027-01-02, architect, Proposal). Numbers come from a throwaway Rust prototype of the rule on the recorded
fixtures and on fresh runs of the built grblHAL.

1. **The estimate and the loss live in `machsim-core`, inside `MachineState`.** New module `slip`: one `AxisSlip` per axis with a
   limit, fed by `MachineState::apply` with the axis's steps. The dump, the stock, the table check, the live server, seeking
   and late join all go through `apply`, so each sees the same loss at the same step.
   - Rejected: in the tap. A patch and a rebuild, and the event file would change; it is part C and only needed when switches must
     see the true position.
   - Rejected: a pass over the file that inserts loss events. The live server has no whole file, so the rule would
     be needed in a streaming form anyway, which is what `apply` already is.
   - Rejected: each consumer computes it. Three copies of the state exist in a live run; they must not differ.
2. **`apply` keeps its signature; the slips of the last applied event are read with `slips() -> &[Slip]`.** Cleared at the
   next `apply`, so the copies nobody asks do not grow. Rejected: a richer return value (some 30 callers that do not care) and a
   list that must be drained (leaks in the stock and table copies).
3. **Limits sit on `Machine`, set with `with_stall_limits`, like `with_switches`.** Rejected: fields in `AxisConfig`, which is
   written as a literal in many files and filled by the catalogue, which never has such limits.
4. **`position()` becomes the actual position; `commanded()` is new; `steps()` stays commanded.** A consumer that is not
   touched then follows the real machine, which is right for nearly all of them.

   | Uses actual (`position()`) | Uses commanded (`steps()`, `commanded()`) |
   |---|---|
   | dump `position`, `out_of_travel`, stream `Position` and the 3D view, `position_at`, `StockRun`, `TableRun` | dump `steps` and `commanded`; `probe.rs`, `HomingRun`, `dose` (own counters today, unchanged); fired fault `position` (`points.rs`); `power_cut_text` |

   The last two use `position()` today and must be switched: the tap decided both from the firmware's steps, and the stream's
   `PowerCut` already counts them. `playback/run.rs` decides "nothing moved" by comparing `steps()`; it must compare the loss
   too, because a homed event moves the head without a step. Rejected: `position()` stays commanded and a new `actual()` is
   added; a forgotten consumer would then silently show a machine without loss.
5. **Homing and switches stay truthful to the firmware, not to the metal.** The tap closes a switch at the commanded position,
   so the event file, `MPos`, homing phases and switch states agree with each other, as today. At `H` with result 1 the offset of
   the homed axes becomes 0: after homing, machine and firmware agree, as on a real machine. What is wrong until then is the
   travel to the switch, by the offset (128 steps, 0.512 mm by default). Rejected: shifting switches in the core (it would
   contradict the homing events the firmware really acted on); never repairing (a homed real machine is right again).
   Stalls during the homing seek are reported: measured on a seek of 500 mm/min (`$25 = 1000`, capped by `$110`) with a
   limit of 400, each axis stalls once (400.241) and `H` clears it; a move above the limit after it stalls again.
6. **The rate counts this stretch only; the acceleration looks across a reversal.** With a plain 20 ms window the first step back
   is charged with the speed of the way out and "stalls" at 1176 mm/min before it moved. Turning round without a stop is real
   acceleration, so that window is kept. Rejected: clearing both at a reversal (hides the hardest load on the axis).
   The rate is the difference of `P` over 20 ms, with the count **at** the stretch's first step where the window starts earlier.
   Counting from before the first step read one step too high (3000 / spm mm/min) and gave false losses at few steps/mm.
   Checked on 420 ideal ramps (5 to 800 steps/mm, F50 to F3000, A 10 to 2000) with `max_rate` 1 % above the feed: no false loss;
   on grblHAL at 10, 40 and 80 steps/mm the peak is within 0.4 mm/min of the feed. Rejected: a loading error for
   `max_rate * steps_per_mm` below 30 000; nothing is left for it to prevent.
   The acceleration form was measured on grblHAL with 17 settings (40 to 800 steps/mm, A from 10): within 1.03 of the set value from
   A 50 at 80 steps/mm up, 1.17 at 40 steps/mm and A 10. On ramps from a standstill; for joined moves see 13.
7. **An idle marker is a standstill, and a standstill clears the history.** The dump reads rebased events, the live server raw
   ones whose idle gaps depend on the host, and `--idle-gap` may be below 100 ms. With this rule both give the same
   warnings (140 pairs of files, three sets of limits: 14 differ, only in the last digit of `value`). Rejected: rebasing in
   the server (it cannot know the end of a gap); time gaps only (the result would depend on `--idle-gap`).
8. **Integers.** Time in ns as the events carry it, position in 2^-20 steps, linear between steps; `T`, both limits and both 90 %
   marks are rounded once when the machine is made. Rejected: `f64` per step (a decision on the limit could differ between
   native and WASM); the tap's ticks (the core never sees them, and LinuxCNC has another clock).
   `max_accel` is at least 1 mm/s², because `T` grows as 1 / sqrt(spm * A): 70.7 ms at 250 steps/mm and A 40, 354 ms at 40 and
   A 10. The history holds the steps of 2T (rate only: 20 ms) and nothing older.
9. **Formats.** Machine file 1, dump 1 (keys only on a machine with a limit or `mirror`), stream 18, event file and inputs
   file: unchanged. The server sends the actual position and no new warning. The dump code goes into a submodule, `dump/mod.rs`
   is over the size guideline already. Rejected: a new dump version (no reader breaks); the two kinds in the stream now (a
   version bump for something no criterion shows; a later spec with commanded beside actual).
10. **Existing recordings stay unchanged, because limits are in the machine file only.** No event file carries one, no existing
    machine file or catalogue machine has the keys, and without them no estimator is made and no key is written.
    `tests/fixtures/dump-3axis.json` byte for byte (nightly) and a golden dump of a recorded file (default suite) are the check.
    Replaying an old recording on a model machine applies the loss to it, which is wanted: one recording, many limits. Rejected:
    limits in the scenario (two places for one machine).
11. **Other controllers are refused**, by `machsim-ctl` and by the server (`check_rules` does it for probe rules). Rejected: dropping
    the keys with a warning, as for a catalogue machine's assumed switches: here the maker wrote them, and a test would pass
    without testing anything. An existing recording from another controller is replayed with the rule; nothing stops it.
12. **CPU time.** Thread CPU time, release, best of 7, limits on all three axes; `apply` alone:

    | Events | none | rate | rate and accel |
    |---|---|---|---|
    | 1 000 000 two-axis steps | 17 ms | 45 ms | 67 ms |
    | `3axis-fast-a` (71 999) | 1 ms | 2 ms | 3 ms |
    | `laser-raster` (1 021 672) | 16 ms | 32 ms | 46 ms |
    | `laser-frame` (1 461 730) | 23 ms | 47 ms | 66 ms |

    So 30 to 50 ns per event more, on a base of 15; taking stock off costs about 1100 ns per event, so the rule is about 4 % of a
    live mill run, in each of up to three states. Two cursors that only move forward keep it constant per step. The bound
    in the spec is therefore a ceiling of 500 ms per million steps. Rejected: twice the time without limits (does not hold, 2.7 to
    4 times, and is a ratio against almost nothing); a fixed grid of samples (cheaper, but it sees the end of pulses as braking).
13. **No allowance for grblHAL's own spikes.** Joined `$J=` legs, corners and arcs make the real axis exceed `$120` by up to 1.4 and
    2 times; the steps really come that fast. Measured with the estimator on Curvyo's 30 legs: peak 43 at 781/31, 51 at 976/38;
    `max_accel` 40 loses steps at level 3, 53 and 55 first at level 5. Rejected: taking a start speed off the reading (real ramps
    would read low, and a limit would mean something else than its key says). The spec says how to choose the limit, and the
    model for Curvyo's pattern has `max_rate` alone. 10 % nearness shows one level earlier only for a limit at most the last
    good level / 0.9, because the levels are 25 % apart.
14. **Defaults 128 and 64**: two electrical cycles and one at 1/16 microstepping; 48 was no whole cycle. Unequal, so that a round
    trip does not cancel (-64 steps, -0.256 mm at 250 steps/mm).
15. **Correction of reading (2027-01-02, implementer): before its first step `P` is the count before that step.** The spec says `P`
    is "constant before its first step". A first build took that as the count *at* the first step and read the acceleration of the
    recorded five levels as 36.097 (level 4) and 36.303 at step 54 and 40.148 at step 65 (level 5); the prototype, and the spec's
    numbers 36.023, 36.373 at step 56 and 40.201 at step 68, read it as the count *before* the step (0 for the first step after
    a standstill). Checked against an independent float version of the rule on the recorded file: only this reading gives all three
    numbers. It is also the one that makes "minus one step of resolution" mean something: the first step from rest then reads
    `|1 - 0 - 0|` steps, which is 0. The rate keeps its own clamp, the count *at* the first step of the stretch (criterion 1:
    936 at step 79), as the spec says. No number of the spec changed; `slip.rs` keeps the count before the history's first step as
    `origin`.
16. **The four new keys are read as plain TOML values** (`Spanned<toml::Value>`), so that a key of the wrong type (`max_accel =
    "fast"`, `lost_plus = 1.5`) fails with one line naming the key and not with the reader's own text ("invalid type: floating point
    `1.5`, expected i64"). The other keys of the machine file keep the reader's messages, which other tests assert.
17. **Refusal on another controller** is `Machine::first_stall_key()` (the first `max_rate` or `max_accel`, X before Y before Z),
    used by `machsim-ctl run` before any process starts and by the server's `check_rules` at a live run, an opened program, a sender
    and a machine changed while live (`Plan` carries the key for the two runs that have no `Setup`).
