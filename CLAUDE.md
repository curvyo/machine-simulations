# CLAUDE.md

Machine Simulations: run CNC controller firmware and software (GRBL, grblHAL, LinuxCNC and
relatives) without a machine, tap the stepper outputs, and show the machine, its tools and the
cut material in a 3D view. A sibling of [Curvyo](https://github.com/curvyo/curvyo), same working
method. Keep this file short; details live in `docs/` and `specs/`.

## 1. Language and reporting

- Everything in the repo is English (code, docs, commits, PRs, UI).
- Talk to the customer in German, informal "du".
- **Final reply to the customer: exactly three short lines.**
  1. 🟢/🟡/🔴 what changed and its status. 🟢 only with the exact check that was run; 🟡 not
     tested; 🔴 blocked or a guess.
  2. What the customer has to do ("nichts" if nothing).
  3. What is still left to do ("nichts" if nothing).
  Details go into PR descriptions, specs and plans, not into chat.
- **Questions** only when a decision is the customer's (§3). Format: own block
  `Frage <id> (<KURZ-ID>): Titel`, options A/B/C, recommendation, default if unanswered. `<id>` is a
  random 4-character id from `scripts/new_id.py` and the only name of the question in the repo.

## 2. Roles

Same roles and playbooks as Curvyo: `product-owner` (specs), `architect` (ADRs, crate layout),
`implementer` (one story, test first), `ux-engineer` (3D UI, interaction), `tester` (acceptance
tests, gate), `refactorer`. Playbooks: `docs/playbooks/<role>.md`; `.claude/agents/<role>.md` only
sets model and effort. The lead (main session) plans, delegates, integrates and reports.
Subagents report in at most ~30 lines plus paths and never spawn subagents.

## 3. Decide or ask

Decide without asking: anything inside an accepted spec and reversible in one change; naming,
module structure, tests, refactors; a permissive dependency that passes `cargo deny`. Mark own
choices **(Proposal)**.

Ask the customer: new features or scope changes; ADRs on platform, UI framework, licence,
simulation model, which firmware is reused and how; anything with accounts, telemetry or data
leaving the machine; a new dependency with a copyleft licence. Batch questions; never block on a
question with a safe default.

## 4. Workflow

One folder per feature, `specs/<id>-<slug>/`, `<id>` a random 4-character id from
`scripts/new_id.py`. The spec's status is only the `Status:` line in its `specification.md`
(Draft, Ready, In progress, Done; convention in `specs/README.md`): `specification.md` (PO),
`adrs.md` (architect), `ux-notes.md` (UX, if UI), `plan.md` (implementer).

1. **Ready**: spec, adrs and UX notes exist; open questions have defaults.
2. **Build**: `plan.md` first, tests first for core logic.
3. **Verify**: tester writes acceptance tests from the spec, runs the gate.
4. **Done**: the lead merges once CI is green and comments on the issue.

**Input and merging (software factory, customer 2026-12-11):** GitHub issues are the only input;
the lead triages, specs, builds, verifies and merges them with subagents, the customer neither
reviews nor merges. The process, states and labels: `docs/factory.md`. One PR per issue
(`Closes #n`), rebase-merged by the lead once CI is green; small docs fixes may go straight to
`main`. The gate (§6) runs before every push; every commit is signed off (`git commit -s`, DCO).
Conventional Commits, scope = crate. Branches `issue-<n>-<slug>`, `spike/<topic>` (never merged).
One checkout, one building branch at a time; no worktrees.

Request economy: few large steps, run the gate once into a file and search that.

## 5. Engineering rules

- No trait without a second implementation (or a used test double), no generic without two
  concrete types, no new crate without an ADR, no speculative flags or options.
- One responsibility per module, its doc comment says it in one sentence without "and".
  Functions over ~60 lines or modules over ~500 lines are split or justified.
- `*-core` crates are deterministic: no filesystem, network, clock, thread or process; time is a
  value passed in (simulated time in nanoseconds). They use `#![forbid(unsafe_code)]`.
- Errors: `thiserror` in libraries, `anyhow` only in binaries. `unwrap`/`expect` outside tests only
  after `// invariant: ...`.
- Units are newtypes (`Mm`, `Steps`, `Ns`, ...), never bare `f64`; every geometric comparison has
  an explicit tolerance.
- **Firmware is reused, not copied.** GRBL, grblHAL, LinuxCNC and similar code runs as a separate
  process (built from the upstream source, pinned by tag or commit) and is tapped at the step
  layer; it is never linked into our binaries and never vendored (ADR aafb, ad4v).
- Golden transcripts (G-code in, step events out) live in `tests/fixtures/`.

## 6. Quality gate

Once the Cargo workspace exists (first slice), the gate before every push is:

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets --message-format=short -- -D warnings
cargo nextest run --workspace --status-level fail
RUSTDOCFLAGS="-D warnings" cargo doc -q --workspace --no-deps
python3 -I scripts/check_docs.py
```

Docs-only changes need only the last line. CI runs the same (`.github/workflows/`).

## 7. Architecture

Remote GPU for the render checks: `docs/guides/remote-gpu.md`. UI rules (tokens, spacing, icons, keys): `docs/design-system.md`.
Crates (ADR 0nvx): `machsim-core` (step events, machine model, kinematics, tools, stock removal),
`machsim-firmware-io` (start and tap firmware processes, serial pty, TCP), `machsim-app` (3D UI),
later `-ctl`. Index of ADRs: `docs/adr/index.md`; format: `docs/guides/adr-format.md`; existing
solutions we build on: `docs/research/existing-solutions.md`.
