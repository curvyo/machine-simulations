# ADR format

One file per decision: `docs/adr/<id>-<slug>.md`, `<id>` a random 4-character id from
`scripts/new_id.py`. Every ADR is a row in `docs/adr/index.md` (checked by `scripts/check_docs.py`).

```text
# ADR <id>: Title

**Status:** Accepted | Proposed | Superseded by [ADR <id>](<file>)   (add `needs-customer` when
the customer decides, see CLAUDE.md §3)

## Context
## Options considered   (at least two real ones; why the rejected ones lost)
## Decision
## Consequences
```

A decision too small for an ADR is a short dated note in the spec's `adrs.md`. An ADR is never
rewritten when it is superseded: the old one gets a note in its Status line. Keep each ADR short
enough to read in five minutes.
