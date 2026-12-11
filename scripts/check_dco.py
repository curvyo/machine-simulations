#!/usr/bin/env python3
"""Fails when a commit in BASE..HEAD lacks a Signed-off-by line (DCO 1.1, ADR 0006).

Usage: python3 -I scripts/check_dco.py <base-sha> <head-sha>
The sign-off must name the commit author's e-mail. Merge commits and commits by
bots (author name ending in "[bot]", e.g. renovate) are exempt.
"""
import re
import subprocess
import sys

SIGNOFF = re.compile(r"^Signed-off-by: .+ <([^<>\s]+)>\s*$", re.MULTILINE)


def commits(base: str, head: str) -> list[tuple[str, str, str, str, int]]:
    out = subprocess.run(
        ["git", "log", "--format=%H%x1f%an%x1f%ae%x1f%P%x1f%B%x1e", f"{base}..{head}"],
        check=True, capture_output=True, text=True,
    ).stdout
    rows = []
    for rec in out.split("\x1e"):
        rec = rec.strip("\n")
        if not rec:
            continue
        sha, name, email, parents, body = rec.split("\x1f", 4)
        rows.append((sha, name, email, body, len(parents.split())))
    return rows


def problems(rows) -> list[str]:
    bad = []
    for sha, name, email, body, parents in rows:
        if parents > 1 or name.endswith("[bot]"):
            continue
        emails = {m.lower() for m in SIGNOFF.findall(body)}
        if not emails:
            bad.append(f"{sha[:10]} has no Signed-off-by line")
        elif email.lower() not in emails:
            bad.append(f"{sha[:10]} is signed off, but not with the author e-mail")
    return bad


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    bad = problems(commits(sys.argv[1], sys.argv[2]))
    for line in bad:
        print(f"DCO: {line}")
    if bad:
        print("Fix: git rebase --signoff <base>, then push with --force-with-lease "
              "(see CONTRIBUTING.md, Developer Certificate of Origin).")
        return 1
    print("DCO: every commit is signed off.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
