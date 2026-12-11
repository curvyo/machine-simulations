# Contributing

- Sign off every commit (Developer Certificate of Origin): `git commit -s`. CI checks it
  (`scripts/check_dco.py`). Fix a missing sign-off with `git rebase --signoff origin/main`.
- Conventional Commits, scope = crate (`feat(machsim-core): ...`).
- Work from a spec: `specs/<id>-<slug>/specification.md`. New ids: `python3 scripts/new_id.py`.
- Run the gate in `CLAUDE.md` §6 before you push.
- Licence: AGPL-3.0-or-later (ADR ad4v, Proposed); by contributing you agree your work is under it.
