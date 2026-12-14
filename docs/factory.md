# Software factory

How work gets into this repo and out again without the customer reviewing or merging
(customer decision 2026-12-11). GitHub issues are the only input; the lead session and its
subagents do the rest.

## Input

Every wish, bug or question is a GitHub issue on `curvyo/machine-simulations`. The customer writes
issues in any language and any level of detail; the factory does not ask for more unless a decision
is really theirs (CLAUDE.md §3).

## States (labels)

| Label | Meaning | Set by |
|---|---|---|
| (none) | new, not looked at | the author |
| `factory:triaged` | understood; type, size and the spec folder are in a comment | lead |
| `factory:spec` | a spec (and ADRs) is being written | product owner / architect |
| `factory:building` | a branch `issue-<n>-<slug>` exists | implementer |
| `factory:verifying` | tester and gate run | tester / lead |
| `needs-customer` | a Frage is open in a comment; the work goes on with the default | lead |
| `factory:blocked` | cannot go on without the customer (no safe default) | lead |

An issue is closed by the merge that finishes it (`Closes #n` in the PR). A question-only issue is
answered in a comment and closed.

## Loop (one pass)

1. List open issues (`gh issue list`), oldest first; `factory:blocked` ones are skipped unless the
   customer commented since.
2. **Triage** each new issue: type (feature, bug, chore, question, epic), size, dependencies. An
   epic is split into issues, one per slice, linked from the epic. Comment the plan in at most ten
   lines, label `factory:triaged`.
3. **Pick** the oldest triaged bug whose dependencies are closed, else the oldest triaged issue (bugs before features: they slow down every later build). Only one issue builds at a time
   (one checkout, CLAUDE.md §4); spec and doc work of other issues may run in parallel.
4. **Spec**: feature and epic slices get `specs/<id>-<slug>/` (product owner; architect for ADRs).
   Bugs and chores need no spec, only a failing test.
5. **Build**: implementer on `issue-<n>-<slug>`, test first, commits signed off.
6. **Verify**: tester from the spec, then the full gate (CLAUDE.md §6) by the lead.
7. **Merge**: the lead opens a PR (`Closes #n`, the PR description rules of CLAUDE.md §4), waits for
   CI, rebase-merges it and deletes the branch. Nobody else reviews.
8. **Report**: a comment on the issue in three lines (what changed, how it was checked, what is
   left), the spec Status line set to Done.

A failure in any step goes back one step with the finding as the brief; after three failed rounds
the issue gets `factory:blocked` and a comment saying what is missing.

## Priority (customer 2026-12-14)

First grblHAL and LinuxCNC are made really good: the app (#51), the test harness and inputs for Curvyo's connector (#53, #54, #55, #59, #56) and LinuxCNC (#57). Other controllers (SmoothieV2 on Renode #64, the RRF spike #65, Marlin #31) and more axes (#12) wait for the customer's go; they carry `factory:blocked`.

## Rules the factory keeps

- Customer decisions (CLAUDE.md §3) are asked as `Frage <id>` comments on the issue, with a default;
  the work goes on with the default and changes later if the answer differs.
- Nothing leaves the machine except pushes to this repository and GitHub comments.
- Every commit signed off; no force-push to `main`.
- The factory never closes an issue it did not finish; it comments and labels instead.
