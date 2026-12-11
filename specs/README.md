# Feature specs

One folder per feature: `specs/<id>-<slug>/`, `<id>` a random 4-character id from
`scripts/new_id.py`. Files: `specification.md` (product owner), `adrs.md` (architect), `ux-notes.md`
(UX, if UI), `plan.md` (implementer). Same convention as Curvyo's `specs/README.md`.

## Status values

The `Status:` line in a spec's own `specification.md` is the only place where its status is
recorded; there is no feature list. The first words are one of:

- `Draft`: written, waiting for the customer to schedule it.
- `Ready`: specification, ADRs and UX notes exist, open questions have defaults.
- `In progress`: work has started.
- `Done`: finished and accepted.
- `Slice n Done`, `Part A Done`, `Stage n Done`: a feature built in steps; the rest of the line
  says what is open.

`scripts/check_docs.py` checks the first words, unique ids, the ADR index and relative links.

## Specification template

```text
# Title
Status: Draft
## Goal / Users / Scope (in, out)
## Acceptance criteria   (numbered, each testable: Given ..., then ...)
## Fragen               (`**Frage <id> (<KURZ>)**: ...`, options, recommendation, default)
```
