# Plan: Sender mode in the server, part A (issue #75)

Spec: [specification.md](specification.md), UX: [ux-notes.md](ux-notes.md). Branch `issue-75a-sender-source`. Only part A
(criteria 1-24); parts B and C are not built here. Frage mea6: default A (non-loopback needs `--open-to-network`).

## Affected crates

- `machsim-core`: stream format 8 (`Hello.sender`, `Sender`, `SenderLine`, `SenderAnswer`, `HoldReason::FeedHold`,
  `Control::Mount`, `ClientMessage::Mount`), `Playback::with_sender`.
- `machsim-firmware-io`: `ports.rs` (`listen_address`, `Ports`), sender activity in the broker, `watch.rs` (hold
  detection from the state word and the lines seen).
- `machsim-ctl`: `run` uses `Ports`; `--tcp <addr:port>`, `--open-to-network`.
- `machsim-server`: `--sender`, `--tcp`, `--pty`, `--open-to-network`; `live_sender.rs` (worker), sender state in
  `live_source.rs`/`live_session.rs`.
- `machsim-app`: Connect strip, Received panel, Hold card without Continue, bar and chip.

## Tasks (test first; each names its criteria)

1. [x] core: stream messages, format 8, `Playback::with_sender` and its controls; round-trip tests (19).
2. [x] firmware-io: `listen_address`, loopback rule, warning text, `Ports` (bind once, attach/detach, "off" answer,
   announce lines) with unit tests on sockets (2, 3, 4, 14).
3. [x] firmware-io: broker activity (`Connected`, `Left`, `Line`, `Answer`, realtime entries, numbering per power-on,
   1000 kept) (6, 7) and `HoldDetector` (pure; 9, 11) with the silent status poll (9).
4. [x] ctl: `run` uses `Ports`, `--tcp <addr:port>`, `--open-to-network`; yq50 tests stay green (3, 4, 5).
5. [x] server: arguments and conflicts (2, 3, 18); the sender worker, state, holds, `Mount`, `Stop`/`Start`, job in
   setup, sender leaves, SIGTERM (1, 6-16, 17 nightly).
6. [x] app: model for `Sender*`, Connect strip, Received panel, Hold card, bar and chip (20-23).
7. [x] screenshots (24), docs (README user guide, docs/guides/testing-a-sender.md, spec s9ke cross-notes), status.

## Notes for the review (Proposals)

- `Hello.sender` has `tcp`, `pty`, `network`, `connected` as the spec says; the controller's name is not in it, so the chip
  reads `Live · Waiting for a sender · <machine> · <address>` without "grblHAL" until s9ke part B brings `Hello.run`.
- In `ended` the job cannot change either (`Error running`, "turn the controller on to change the job"); the spec defines
  `setup` only.
- `Mount` at an `M0` puts the tool in when the sender presses cycle start (the hold's record closes then), the changed job
  is sent at once; a `Tool` message follows, no `ToolChange` message (the hzak change with no delay).
- The stand-in answers `G1` before a feed rate with `error:22` only when `STAND_IN_STRICT_FEED` is set (older tests send
  `G1` without `F`); it understands `!`.
- Modules over 500 lines: `broker.rs` (about 450 without its unit tests) and `model.rs` (521, the folded stream);
  `live.rs` and `live_source.rs` were split (`live_program.rs`, `live_answer.rs`).
