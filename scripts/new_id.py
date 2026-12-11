#!/usr/bin/env python3
"""Prints a fresh 4-character id for a new spec folder, ADR file or customer question (Frage).

The id is random, so two sessions that work in parallel never take the same "next number" and
never conflict in the index files. It uses the alphabet 0-9 a-z without i, l, o and u (32
characters, about one million ids), always contains a letter (so it cannot be mistaken for an old
4-digit number) and is checked against every spec folder, ADR file and Frage in the tree.
Usage: scripts/new_id.py [--count N]. The CI docs check (scripts/check_docs.py) fails on a clash
that two parallel branches still produce; then one of them takes a new id (rename and re-run).
"""

import re
import secrets
import subprocess
import sys
from pathlib import Path

ALPHABET = "0123456789abcdefghjkmnpqrstvwxyz"
ROOT = Path(__file__).resolve().parent.parent


def taken() -> set[str]:
    ids = set()
    for directory in ("specs", "docs/adr"):
        for entry in (ROOT / directory).iterdir():
            match = re.match(r"^([0-9a-z]{4})-", entry.name)
            if match:
                ids.add(match.group(1))
    grep = subprocess.run(
        ["git", "grep", "-h", "-o", "-E", r"Frage [0-9a-z]{4}\b", "--", "specs", "docs"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    ids.update(line.split()[-1] for line in grep.stdout.splitlines())
    return ids


def fresh(used: set[str]) -> str:
    while True:
        candidate = "".join(secrets.choice(ALPHABET) for _ in range(4))
        if candidate not in used and not candidate.isdigit():
            used.add(candidate)
            return candidate


def main() -> int:
    count = int(sys.argv[sys.argv.index("--count") + 1]) if "--count" in sys.argv else 1
    used = taken()
    for _ in range(count):
        print(fresh(used))
    return 0


if __name__ == "__main__":
    sys.exit(main())
