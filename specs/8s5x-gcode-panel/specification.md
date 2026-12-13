# G-code panel: the program in the window, the running line highlighted

Status: Done (PR #44)
Priority: Should
Origin: Customer (issue #38, 2026-12-12); clicking a line to seek is a Proposal

Issue: https://github.com/curvyo/machine-simulations/issues/38. Epic: [mw9q](../mw9q-machine-simulator/specification.md).
Depends on: [b9zd](../b9zd-server-and-3d-view/specification.md) (Done: stream, server, app, playback),
[yq50](../yq50-front-ends-run-alone/specification.md) (Done: tap patch, `machsim-ctl run`, idle rebasing),
[ed3f](../ed3f-configuration-files-and-tool-changer/specification.md) (Done: stream 3, panels).
Stream version: this spec takes the next free `format_version`, **5** (n030 is built and took 4; it is merged). Written as 5 because
[n030](../n030-tool-length-sensor/specification.md) takes 4; whichever is built second
renumbers (one constant and the criteria's number).

## Goal

The customer watches a run and reads the G-code that causes it: a panel lists the program, the line the
machine is executing is highlighted and the panel scrolls with the playback; in a recorded run a click
on a line jumps to the moment that line starts. This needs a link from events to program lines, which
the firmware has (every planned block carries the line number it came from); the tap writes it, the
event file and the stream carry it, and the program text travels with the run.

## Users

- A maker who wants to know which line of the program draws the cut they are looking at.
- A developer who debugs a post-processor's output by playing it.

## Parts (build A first)

- **Part A** (headless): tap patch (`L` event), `machsim-core` (event, program block, line over time,
  seek by line, stream format 5), `machsim-firmware-io` (line numbering when sending, program block in the
  event file), `machsim-server` and `machsim-ctl`. Gate: stand-in process and recorded fixtures; the real
  simulator test is `#[ignore]` (nightly).
- **Part B** (view): the panel in `machsim-app`. Logic tested headless as in b9zd.

## Scope

In:
- **Line marker event.** The tap writes `<tick> L <line>` just before the first step pulse (`S`) of a
  planner block whose line number differs from the line of the block before it (initially 0); `L 0`
  means "no line" (jog, homing, a block without a line number). Source: grblHAL's `plan_block_t.line_number`
  (the block's `N` word), read through `stepper_t.exec_block` in `stepperPulseStart` of the existing
  `driver.c` patch (ADR neer and yq50 keep the tap one patch file). An arc or a long line is many blocks with the
  same number and gives one `L`. Lines that make no step (`M3`, `T1 M6`, a move to the current position)
  get no `L`: the highlight stays on the last line that moved (Proposal, see Out of scope).
- **Numbering (Proposal, Frage jdka).** grblHAL numbers only what carries an `N` word, and the programs of
  makers do not. The sender (`machsim-firmware-io`, used by `machsim-server --live --gcode` and
  `machsim-ctl run --gcode`) therefore sends every program line as `N<physical line> <text>`: line 1 is the
  first line of the file, blank lines are not sent but count, an `N` word already at the start of a line is
  removed first. Reason: the panel shows physical lines, a program's own `N` words are free-form (steps of
  10, repeated, out of order) and cannot be mapped to text unambiguously, and it needs no firmware patch.
  Cost: the firmware's own `Ln:` report shows the physical line, not the program's `N` word. A line longer
  than 240 bytes or a program over 100 000 lines is refused before the run with a message naming the
  line (the firmware's line buffer is 256 bytes). Setup lines (`--setup`, `$...`) and the real-time commands
  are not numbered.
- **Event file.** Two new tags, both additive (a file without them parses as before; the event file has no
  version number): `<tick> L <line>` (u32) and `0 G <n> <text>`, one program line (text is the rest of the
  line after `<n> `, may be empty, no line break inside, UTF-8). The program block (`G` lines for 1..N, no gap)
  stands at tick 0 before the first event of any other kind, so a recorded run is one self-contained file;
  `L` numbers without a program block are legal (a sender that numbered itself), the stream then has
  no `Program` and the app shows only "Line n" (Proposal). Chosen over a
  sidecar file because a program that does not match the numbering silently highlights wrong lines.
- **`machsim-core`**: `FirmwareEvent::Line { at, line }`; `Program` (lines, parse from the `G` block,
  `lines()`, equality); `MachineState.line`; on a recorded `Run`: `line_at(Ns)` and
  `first_event_of(line) -> Option<(Ns, u32)>` (the first `L` with that line, else the first `L` with a larger
  number); the idle rebasing passes `L` like `M` and `C`.
- **Stream format 5** (`format_version` 5): `Hello.program` (`null`, or `{ "lines": <count> }`); new server
  messages `Program` (`first`: 1-based number of its first line, `lines`: array of strings, at most 500 per
  message; all of them follow `Hello` before `State`) and `Line` (`at_ns`, `line`; sent at the time of every `L`
  event, once at the start with 0, and after every `Reset` with the line at that time, as `Probe` of n030
  does); new client message `SeekLine` (`line`, recorded runs with at least one `L` only; `Hello.controls` lists it
  then); new error code `no_motion`.
- **Server**: recorded: the program block of the event file; live (`--live --gcode`): the file it sends; a
  late live client gets `Program` right after `Hello` and `Line` after `Reset`. `machsim-ctl run --gcode`
  writes the program block into its event file before the firmware writes its first event.
- **App (Part B)**: panel "G-code" with the program, line numbers, current line highlighted and kept
  in view, click to seek (recorded), readout line "Line: 22".
- LinuxCNC (td2h): note only. `motion.program-line` (HAL pin) sampled by `halsampler` next to the step pins gives the
  same `L` events from the converter; a later issue. LinuxCNC counts the lines of the file itself, so no
  numbering by the sender is needed there.

Out:
- Highlighting lines that make no step (`M3`, `M8`, `T1 M6`, `G4`): the highlight stays on the last moving line.
  A later change may tag `M`, `C`, `T` events with their line; nothing here prevents it.
- Subroutines, macros (`G65`, `O` words) and loops: a called line shows as its own physical line only when it is
  in the sent program; no call stack, no per-iteration view.
- Editing the program, breakpoints, single-stepping, running from a chosen line, showing the modal state per line.
- A program text for runs from an external sender (ioSender, UGS, `nc`; yq50 TCP front end): they number
  themselves or not; the run has `L` events at best, no panel.
- Syntax highlighting, search, folding, word wrap (long lines scroll sideways).
- Seeking or highlighting-by-click in a live run (as Pause, Speed and Seek: Frage f7vs of b9zd).
- Reading the line from the firmware's `?` report; the tap is the only source.

## Acceptance criteria

Part A (tests use the stand-in, a socket client and a fake clock as in b9zd; fixture program `tests/fixtures/grblhal-3axis.nc`, 37 lines):
1. Given the line `42 L 22` and `0 G 3 G54`, then the parser yields `Line { line: 22 }` at 42 ticks converted and
   a program line 3 with text `G54`; `0 G 4` has empty text; an `L` without a number, a non-number, a negative
   number, a `G` block with a gap or a repeated number, a `G` line after a non-`G` event, an `L` or `G` line with a
   tick going back all return an error naming the line number and do not panic; the existing fixtures
   (`stdin-min`, `3axis-fast-a`, `probe-and-hold`, the LinuxCNC ones) still parse with the same totals and
   have no `Line` event.
2. Given the same text parsed twice, then program, events and `line_at` are equal; given a run with `L` lines,
   then `position_at` is unchanged by them (the fixture with its `L` lines removed gives the same positions).
3. Given the sender and the program `grblhal-3axis.nc`, then the stand-in receives all 37 lines (none is blank), each as `N<i> <original text>` for physical line `i` (`N1 (grblHAL ...)`,
   `N7 G0 Z5`, `N37 M30`), in order, each answered by `ok`; the setup line `$341=0` arrives without `N`.
   Given a program `G1 X10`, an empty line, `N500 G1 X0`, then it receives `N1 G1 X10` and `N3 G1 X0` (no `N2`, no `N500`).
   Given a line of 241 bytes, or a program of 100 001 lines, then nothing is sent and the error names the
   line (the first over the limit) or the line count.
4. Given the recorded fixture `3axis-lines` (`grblhal-3axis.nc` run on the patched simulator, re-recorded
   as the fixtures README describes, with its transcript), then its first 37 lines are the
   `0 G <i> <text>` lines equal to the file, followed by the firmware's start-up lines (lead correction 2026-12-13: the fixture is the rebased stream, and rebasing drops the tap's `0 I 1`, as in every fixture; an unrebased live file still has `0 I 1` right after the G lines), and the `L` lines are, in time order, exactly
   `7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 27, 28, 29, 30, 35` (20 lines; derived by hand
   from the program: line 8 `G0 X0 Y0` is already there and makes no step, 1-6, 9, 21, 25, 26, 31-34, 36, 37 make no step;
   if the recording differs the lead corrects this list and says why in a dated note).
5. Given that fixture, then every `L` has the same tick as the `S` line that follows it (nothing between them), no two
   `L` lines in a row carry the same number, the step totals and the final position equal those of
   `3axis-fast-a` (X 33 000, Y 20 498, Z 19 250 steps; 0, 0, 5.000 mm within 0.004 mm), and the file ends with a
   complete line.
6. Given `machsim-core`, then for the fixture `line_at` is 0 before the first `S`, 7 at the tick of the first `S`,
   `first_event_of(22)` is the tick of the first `L 22` with `Position` 2.000, 2.000, 5.000 mm (within 0.004 mm) at that time,
   `first_event_of(8)` equals `first_event_of(10)` (the next moving line), `first_event_of(36)` is `None`.
7. Given every format 5 message (`Hello` with `program`, `Program`, `Line`, `SeekLine`, `Error no_motion`), when encoded
   and decoded, then the result equals the original, one line each; a `Hello` of format 1 to 4 fails naming the
   supported (5) and the found version (b9zd criterion 2).
8. Given `machsim-server --events 3axis-lines --socket <s>` and a client, then it receives `Hello` (version 5, `program`
   `{ "lines": 37 }`, `controls` containing `SeekLine`), one `Program` with `first` 1 and 37 lines equal to the file,
   then `State` and `Line` 0. Given `Speed max` and `Play`, then it receives `Line` messages with exactly the 20 numbers
   of criterion 4 in that order, each at the `at_ns` of its `L` event, before the first `Position` of that line, and
   `Ended`; the `Position` stream is as in b9zd criterion 4.
9. Given a program of 1 200 lines, then `Program` arrives in three messages (500, 500, 200; `first` 1, 501, 1001) and the
   client's concatenation equals the program.
10. Given `SeekLine 22`, then the server sends `Reset` with `at_ns` of the first `L 22`, then `Position` messages ending with 2.000, 2.000, 5.000 mm
    (within 0.004 mm) at that `at_ns`, then `Line 22`; `SeekLine 8` seeks to line 10, `SeekLine 36` and `SeekLine 0` are
    `Error no_motion`, `SeekLine 99999999` and a missing or negative `line` are `Error bad_message`; the run is not
    disturbed by an error. A plain `Seek` to a time inside line 24 is followed by `Line 24` after its `Reset`.
11. Given `Pause` in the middle of line 29, then no `Line` follows until `Play`; given `Seek` to 0 and `Play`, then the
    message sequence is byte-identical to the first run (b9zd criterion 9).
12. Given an event file with `L` lines and no program block, then `Hello.program` is `null`, no `Program` is sent, `Line`
    messages are, `SeekLine` is listed; given one without any `L`, then `SeekLine` is not listed and a client that sends it gets
    `Error unsupported`; both play as before (a test compares the `Position` stream of `3axis-fast-a` with b9zd's byte for byte, except `format_version`).
13. Given `--live --gcode grblhal-3axis.nc` with the stand-in replaying the transcript of `3axis-lines`, then the client
    gets `Hello` with `program` `{ "lines": 37 }`, `Program`, then `Line` messages 7 ... 35 as the events arrive (the first
    within 1 s of the first step, as b9zd criterion 15); `SeekLine` is not in `controls` and answers `Error unsupported`;
    a client that connects after line 15 gets `Hello`, `Program`, `Reset`, the path so far, then `Line 15` and the live ones.
14. Given `machsim-ctl run --gcode grblhal-3axis.nc --events out.txt` with the stand-in, then `out.txt` has the 37
    `G` lines first and parses with criterion 1; the real simulator test (`#[ignore]`, nightly) produces the `L` list of criterion 4, and
    its `L` lines are the only difference of its step events from `3axis-fast-a` (counts, axes, directions equal).
15. Given two `--speed 0` runs of the program with different sender pauses (as yq50 criterion 15), then the processed
    streams are equal in the `L` lines, in order, and in their `at` except for the 2-tick differences of yq50 criterion 10.
16. Given the gate, then the tap patch still applies to the pinned simulator commit with `scripts/build_grblhal.sh` run twice (the second run
    changes nothing), `machsim-core` still builds for `wasm32-unknown-unknown` and has no I/O, clock, thread or random dependency
    (w51j criterion 13).

Part B (`machsim-app`, headless as b9zd criteria 18 to 26):
17. Given `Hello` with `program` null, then there is no G-code panel entry and the key does nothing; given `program` with 37 lines
    and `Program`, then the panel lists 37 rows (number right-aligned, text in a monospace font, tabs as 4 spaces), none highlighted before `Line`.
18. Given `Line 22`, then row 22 is highlighted, the previous one is not, the readout shows "Line: 22", and row 22 is inside the visible rows of the
    panel (scrolled so that it is at most 3 rows from the middle when the panel shows 9 or more rows, fully visible with fewer);
    given `Line 0`, then no row is highlighted and the readout shows "Line: -".
19. Given `Line` messages faster than the frame rate (all 20 numbers within one frame), then the last one wins and nothing panics; given the
    user scrolled the panel by hand or the wheel over it, then auto-scroll stops (the "follow" toggle goes off) and the highlight still moves; it resumes when the toggle is switched on again or the user presses `Play`.
20. Given a click on row 22 in a recorded run, then exactly one message `SeekLine 22` is sent and nothing else; given a double click, still one;
    given `Error no_motion`, then the status line under the panel shows "No moving line at or after 36" for 3 s and the scene is unchanged;
    given a live run, then clicks send nothing and the rows show the tooltip "live run: not available".
21. Given a `Reset` (seek, restart), then the highlight is cleared until the `Line` that follows it; given `Hello` of a new run, then the panel content is replaced;
    given the server goes away, then the panel keeps its last content marked "Disconnected" (ed3f criterion 28); given a program of 100 000 lines, then
    the panel draws only the visible rows (a test counts the layout calls per frame: at most 200).
22. Given `Line` without `Hello.program`, then the readout shows "Line: 22" and no panel exists; given `Hello` with another `format_version`,
    then b9zd criterion 25 applies.
23. Given the key `G` (no text field has focus) or the tooltip-named button in the bottom bar, then the panel shows or hides; the other
    keys of b9zd, m585, ed3f and n030 keep their meaning (a test lists the key map for duplicates).
24. Given a machine with a display (or lavapipe) and `3axis-lines`, when the `#[ignore]` test runs `machsim-app --screenshot` with `Speed max`, `Play`, then
    `SeekLine 22`, then the PNG shows the panel with the highlight colour on one row (at least 200 px of that colour in a strip the width of the panel) and
    the process exits 0; the tester or lead views the PNG.

## UX notes **(Proposal; no UX engineer runs before this slice)**

- The panel is a left column (width 320 px, drag to resize, 200 to 600) like the Setup panel of ed3f; if both are open they stack: Setup on top, G-code
  below with the remaining height. Default: open when the run has a program, `G` hides it. Title "G-code", file name or "program" in grey.
- Rows are 18 px high: number in grey (width for the largest number), then the text in a monospace font; the current row has the accent background
  (the accent colour the app uses for selection, not the trail orange) and white text; the rows with a motion are not marked differently
  (the app does not know them in a live run). A hovered row of a recorded run gets a light background and the pointer cursor.
- Below the rows: a status line (error text, 3 s) and the "follow" toggle. The readout panel gets "Line: 22".
- No animation of the scroll beyond egui's own smooth scroll; the highlight changes instantly.

## Fragen

**Frage jdka (NUMBERING)**: How do program lines get their line numbers? A: the sender prefixes every line with its physical line number and removes an existing leading `N` word
(recommended: the panel and the firmware agree by construction, needs no patch). B: keep the program's own `N` words and number only lines without one
(the firmware's `Ln:` report stays the author's, but a mapping from `N` to text is ambiguous for repeated or unordered numbers and the panel can show the wrong line). Default: A.
Changing it is the sender function and the `G` block rule; the tap, the event file, the stream and the panel stay.

**Frage ms79 (CLICK)**: What does a click on a line that makes no step (`M3`, a comment) do in a recorded run? A: seek to the next line that moves (recommended: always lands somewhere useful);
B: nothing, with a message. Default: A (criterion 10). One branch in `first_event_of`.

Decided as **(Proposal)**, vetoable at the demo: the `L` and `G` event tags, the program block in the event file instead of a sidecar, the 500 lines per `Program` message,
the stream number 5, the highlight staying on the last moving line, clicking to seek, the panel left, key `G`, 18 px rows, the limits (240 bytes, 100 000 lines).

## Links

Requirements: epic [mw9q](../mw9q-machine-simulator/specification.md). ADRs: [adrs.md](adrs.md). Issue: #38. PR: (set when opened)
