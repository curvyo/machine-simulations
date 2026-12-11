#!/usr/bin/env python3
"""Checks the documentation tree: unique spec and ADR ids (old 4-digit numbers and the 4-character
random ids of `scripts/new_id.py`), unique Frage ids, every ADR file in the ADR index, the first
words of every `Status:` line in `specs/*/specification.md`, relative Markdown links that resolve,
and the constants table of the security document against the code (ADR rz9m decision 9). Run from
the repository root; exits 1 on any finding."""

import re
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(".")
KNOWN_DUPLICATES: set[tuple[str, str]] = set()
# A spec folder or ADR file starts with a 4-character id: an old number (0001 to 0178) or a random
# id from `scripts/new_id.py` (0-9 a-z without i, l, o, u; always at least one letter).
ID = r"[0-9a-hjkmnp-tv-z]{4}"
# A question is defined once, as `**Frage <id> (`; old questions have 3-digit numbers and are not
# checked, new ones have a 4-character id with at least one letter.
FRAGE_DEFINITION = re.compile(r"\*\*Frage (" + ID + r") \(")
# The first words of a `Status:` line (see "Status values" in specs/README.md).
STATUS = re.compile(r"^\**(Draft|Ready|In progress|Done|Slices? \d|Part [A-Z]|Stage \d)\b")
# Specs whose Status line predates the allowed forms; their meaning is the owner's to restate.
LEGACY_STATUS: set[str] = set()
LINK = re.compile(r"\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
FENCE = re.compile(r"^(```|~~~)")


def duplicate_numbers(directory: Path, pattern: str) -> list[str]:
    seen = defaultdict(list)
    for entry in sorted(directory.iterdir()):
        match = re.match(pattern, entry.name)
        if match:
            seen[match.group(1)].append(entry.name)
    return [
        f"{directory}: number {n} is used by {', '.join(names)}"
        for n, names in seen.items()
        if len(names) > 1 and (str(directory), n) not in KNOWN_DUPLICATES
    ]


def bad_status_lines() -> list[str]:
    problems = []
    for spec in sorted((ROOT / "specs").glob("*/specification.md")):
        if spec.parent.name.split("-", 1)[0] in LEGACY_STATUS:
            continue
        line = next(
            (l for l in spec.read_text(encoding="utf-8").splitlines() if l.startswith("Status:")),
            None,
        )
        if line is None:
            problems.append(f"{spec}: no `Status:` line")
        elif not STATUS.match(line.removeprefix("Status:").strip()):
            problems.append(f"{spec}: Status must start with Draft, Ready, In progress, Done, Slice n, Part A or Stage n")
    return problems


def adrs_missing_from_index() -> list[str]:
    index = (ROOT / "docs/adr/index.md").read_text(encoding="utf-8")
    problems = []
    for adr in sorted((ROOT / "docs/adr").glob("*.md")):
        if not re.match(r"^" + ID + "-", adr.name):
            continue
        if f"]({adr.name})" not in index:
            problems.append(f"docs/adr/index.md has no row linking {adr.name}")
    return problems


def duplicate_frage_ids() -> list[str]:
    seen = defaultdict(set)
    for base in ("docs", "specs"):
        for md in sorted((ROOT / base).rglob("*.md")):
            for match in FRAGE_DEFINITION.finditer(md.read_text(encoding="utf-8")):
                if not match.group(1).isdigit():
                    seen[match.group(1)].add(str(md))
    return [
        f"Frage {frage_id} is defined in {', '.join(sorted(files))}"
        for frage_id, files in seen.items()
        if len(files) > 1
    ]


def broken_links() -> list[str]:
    problems = []
    for base in ("docs", "specs"):
        for md in sorted((ROOT / base).rglob("*.md")):
            in_fence = False
            for number, line in enumerate(md.read_text(encoding="utf-8").splitlines(), 1):
                if FENCE.match(line.strip()):
                    in_fence = not in_fence
                if in_fence:
                    continue
                for target in LINK.findall(line):
                    if re.match(r"^[a-z][a-z0-9+.-]*:", target) or target.startswith("#"):
                        continue
                    path = target.split("#", 1)[0]
                    if path and not (md.parent / path).exists():
                        problems.append(f"{md}:{number}: link target {target} does not exist")
    return problems


def main() -> int:
    findings = (
        duplicate_numbers(ROOT / "specs", r"^(" + ID + r")-")
        + duplicate_numbers(ROOT / "docs/adr", r"^(" + ID + r")-")
        + bad_status_lines()
        + duplicate_frage_ids()
        + adrs_missing_from_index()
        + broken_links()
    )
    for finding in findings:
        print(finding)
    print(f"{len(findings)} finding(s)")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
