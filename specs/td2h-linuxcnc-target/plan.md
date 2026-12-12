# Plan: LinuxCNC as the second firmware target

Branch `issue-8-linuxcnc`. Frage x3vg default B (user-space build, no sudo); Frage k9t5 default A (`--controller`).

## Affected
`scripts/build_linuxcnc.sh`, `firmware-configs/linuxcnc/machsim-3axis/`, `machsim-firmware-io` (`halsampler.rs` converter,
`linuxcnc.rs` launcher; `rustix` gets the `process` feature, same crate, same licence), `machsim-ctl` and `machsim-server`
(`--controller`), `tests/fixtures/`, `docs/guides/linuxcnc.md`, ADR aafb row. No new crate, no `machsim-core` change.

## Tasks
- [x] A1 Build script, pinned `v2.9.9`, user space, idempotent (criterion 1).
- [x] A2 Config, headless start, `linuxcncrsh` port, `stepgen.0` to `stepgen.2` (2).
- [x] A3 Send the fixture program and read the position (3).
- [x] A4 HAL tap and converter, failing on overrun, test first on a recorded file (4, 9).
- [x] A5 Step sums against the position and against grblHAL (5, 6).
- [x] A6 Time stamps, idle source `motion.in-position`, wall and CPU time (7, 8).
- [x] A7 Fixtures, README, ADR aafb result (9).
- [x] B1 `--controller` in `machsim-ctl run` (10, 11, 12 pty) and `machsim-server --live` (11, 14).
- [x] B2 Launcher: start, wait for the port, attach sampler, stop and clean up (13).
- [x] B3 Guide (17).
- [ ] B4 `linuxcncrsh` on 127.0.0.1 only (12): upstream binds every interface; needs a decision (patch or firewall).
- [ ] B5 Idle rebasing with a sender that waits (15): `--gcode` sends the file in one go, so no waiting sender exists yet.
- [ ] B6 Stand-in that replays `linuxcncrsh` and `halsampler` for gate tests of the launcher (16); the gate covers the converter and the command line instead.

## Validation
Gate (no LinuxCNC needed) plus the `#[ignore]` tests once: `machsim-ctl` `c10`, `c13_sigterm`, `machsim-server`
`td2h_c14`, after `scripts/build_linuxcnc.sh`.
