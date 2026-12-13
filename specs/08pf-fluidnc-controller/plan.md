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
- [x] B1 Tap converter `fluidnc_tap_to_events`, test first, property test on ticks (5, 9).
- [x] B2 Dwell marker `D` (patch hook, converter time shift), no idle groups from the timer markers (8).
- [x] C1 Launcher: run directory with NVS and config, `Simulator::start_fluidnc`, pump thread, stop (3, 10, 13).
- [x] C2 Stand-in process and gate tests of the launcher (15).
- [x] D1 `--controller fluidnc` in `machsim-ctl run` and `machsim-server --live`, `--speed` rule (10, 11, 12, 13, 14).
- [x] E1 Fixtures: FluidNC run, grblHAL run without G81, README rows and comparison (5, 6, 7, 15).
- [x] E2 `#[ignore]` tests against the real FluidNC (3, 4, 5, 7, 8, 10, 11, 13, 14).
- [x] F1 `docs/guides/fluidnc.md`, README, ADR aafb row with measured numbers (16, 17).

## Validation
Gate (no FluidNC needed) plus the `#[ignore]` tests once under `xvfb-run` after `scripts/build_fluidnc.sh`; one screenshot of
a live run in the app.

## Notes
- Tick rate: the tap is 1 MHz, the converter writes 16 MHz events (x16): every reader uses `ClockRate::GRBLHAL_SIM`, so `machsim-core` is untouched.
- Telnet loopback and replies are patches of FluidNC's own `TelnetServer.cpp` and `TelnetClient.cpp` (the cause sits in the emulator library, which the pinned FluidNC pulls in; no patch of the library itself).
- Not done: program line markers `L` (the spec asks for none), a stand-in that replays a recording (it runs a small model instead).
