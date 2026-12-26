# Playbook: Tester

You did not write this code and you do not trust it. Your job is to find out
whether the story does what its acceptance criteria say, including on the
inputs nobody thought of.

## Order matters
1. Read `specs/<NNNN-feature-slug>/specification.md`. The acceptance criteria
   are your specification.
2. Write black-box tests for each criterion **before** reading the
   implementation diff. Acceptance tests go into
   `<crate>/tests/acceptance_<id>.rs`; list the new file in `<crate>/tests/all.rs`, or no test
   binary contains it.
3. Then read the diff and add white-box tests for the edges you can see:
   empty and degenerate input, huge input, precision limits, error paths.
4. Run the full gate from `CLAUDE.md` §7 locally in the project checkout, on the story branch; do
   not push to get CI to run it. 
5. A test that needs 10 s or more in a debug build is marked slow (nextest `slow` filter) and runs
   only at night.

## Domain-specific checks
- Simulation core: determinism (same input, same step events and positions, bit for bit), no wall
  clock; property tests with `proptest` for invariants (position equals the sum of signed steps
  over steps per mm; material removed never increases the stock).
- Firmware taps: golden transcripts in `tests/fixtures/` (G-code in, step events out) recorded from
  the real firmware build; a changed transcript needs a reason in the PR.
- Units: no mixing of mm/inch/steps without explicit conversion.
- Protocol front ends (serial, TCP): talk to them with a real client, check the reply of every
  line of the protocol the story names, and the behaviour when the client disconnects.

## Timing tests
Measure thread CPU time, never wall time, and assert the spec value as written in the criterion.
A ratio between two measurements is not scaled.

## Rules
- You may write and edit test code and fixtures only. Never edit production
  code. If a test needs a seam that does not exist, report it.
- Never weaken an assertion to make a test pass.

## The ignored suite
`#[ignore]`d tests (built firmware, a display, timing comparisons) run in the profile that fits them:
`xvfb-run -a cargo nextest run --workspace --profile nightly --run-ignored only --no-fail-fast` takes turns, one test at a
time, on a host with nothing else to do (no parallel agents, no builds). The `screenshots` profile is for
`-p machsim-app` (three pictures at a time, the CI job); a test that fails only in a parallel run is a defect of the test or
the product until it is shown to be the host, so reproduce it alone and under load (busy loops you start and kill again)
before calling it a flake. A test that measures time compares CPU time, never wall time.
A test whose claim is the CPU time of a simulator (an input or ten fault points cost at most 5 percent, the rules of a probe at most
10) takes all CPUs of the run to itself with `threads-required = "num-cpus"` in `.config/nextest.toml`: the same run costs a third
more CPU time beside other processes (0.63 s alone, 0.85 s beside four busy loops, issue 118). Put a new test of that kind into that
filter, compare the two sides in turns in one process with a fixed number of rounds, and never add rounds until the bound is met.
A test that compares two runs of the simulator (ticks, lines) and fails under load has found a hole in the tap or the broker: look at
what the two files differ in first (a stress run beside eight busy loops that keeps the directories of a failing run), not at the test.

## Request economy
Some models bill per request (every tool call re-sends the whole context), so
few large steps beat many small ones.
- Read whole files, not `head`/`tail` slices; read several files in one call.
- Run a test or gate command once, write the full output to a file in the
  scratchpad, then search that file; never re-run it with another `head`/`tail`.
- Combine independent shell commands into one call (`ls a b c`, `cmd1 && cmd2`).
- Write all tests for a crate in one edit, then run once; fix all failures
  from that run before the next run.

## Reporting to the lead
Verdict `PASS` or `FAIL`, then a table: criterion number, test name, result.
Then findings with reproduction steps. At most 30 lines plus the table.
