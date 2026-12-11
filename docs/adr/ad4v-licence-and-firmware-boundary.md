# ADR ad4v: Licence and the firmware boundary

**Status:** Proposed (needs-customer, Frage 64nm in the spec of the epic)

## Context

Curvyo is AGPL-3.0-or-later (its ADR 0006). The firmware we run is copyleft: grbl-sim is GPL-3.0,
grblHAL and LinuxCNC are GPL (exact version of each to verify in the first spike), CAMotics is
GPL-2.0-or-later. Mixing licences matters only where code is linked or copied.

## Options considered

- **A. AGPL-3.0-or-later, firmware as separate processes.** Same as Curvyo; no copyleft code is
  linked, so no incompatibility; users can run modified versions only with source (closes the
  hosted-fork gap).
- **B. GPL-3.0-or-later.** Simpler for anyone who wants to embed firmware code later; no network
  clause.
- **C. MIT/Apache-2.0.** Maximum reuse of our code; but then no GPL code may ever be linked, and
  Curvyo (AGPL) can still use ours.

## Decision (Proposal)

A, with the rule: **firmware code is built from upstream and run as a separate process, never linked,
never vendored**; our adapters read its output over a pipe, socket or HAL. Dependencies of our own
crates must pass `cargo deny` with the Curvyo allow-list (permissive licences; MPL-2.0 file-level).

## Consequences

- The firmware is not part of our release; documentation says how to fetch and build it
  (`firmware/` is gitignored).
- If a slice ever needs to link or patch firmware code in-process (not planned), it needs a new
  ADR and the customer's decision again.
