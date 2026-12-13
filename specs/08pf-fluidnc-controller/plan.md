# Plan: FluidNC as a controller

Branch `issue-29-fluidnc`. Frage agb4 default A (shipped YAML), Frage jk9d default A (`--controller fluidnc`).

## Affected
`scripts/build_fluidnc.sh`, `firmware-patches/fluidnc-*.patch` (five), `firmware-configs/fluidnc/machsim-3axis/config.yaml`,
`machsim-firmware-io` (`fluidnc/` module: tap converter, run directory, pump thread; `Simulator::start_fluidnc`; a sender
without the tool hold), `machsim-ctl` and `machsim-server` (`--controller fluidnc`, `--tap` for recording), `tests/stand-in/`,
`tests/fixtures/`, `docs/guides/fluidnc.md`, ADR aafb row. No new crate, no new dependency, no `machsim-core` change.

## Tasks
- [x] A1 Patches and build script, pinned `166deb8` (1, 2).
- [x] A2 Shipped config, telnet replies and loopback found and patched (3, 4).
- [ ] B1 Tap converter `fluidnc_tap_to_events`, test first, property test on ticks (5, 9).
- [ ] B2 Dwell marker `D`, no gap for waiting senders (8).
- [ ] C1 Launcher: run directory with NVS and config, `Simulator::start_fluidnc`, pump thread, stop (3, 10, 13).
- [ ] C2 Stand-in process and gate tests of the launcher (15).
- [ ] D1 `--controller fluidnc` in `machsim-ctl run` and `machsim-server --live`, `--speed` rule (10, 11, 12, 13, 14).
- [ ] E1 Fixtures: FluidNC run, grblHAL run without G81, README rows and comparison (5, 6, 7, 15).
- [ ] E2 `#[ignore]` tests against the real FluidNC (3, 4, 5, 7, 8, 10, 11, 13, 14).
- [ ] F1 `docs/guides/fluidnc.md`, README, ADR aafb row with measured numbers (16, 17).

## Validation
Gate (no FluidNC needed) plus the `#[ignore]` tests once under `xvfb-run` after `scripts/build_fluidnc.sh`; one screenshot of
a live run in the app.
