#!/usr/bin/env python3
"""Copies a commit of curvyo/machine-database into machsim-core/data/machine-database/ (spec 95sn, ADR 9vs7).

Usage: python3 -I scripts/sync_machine_database.py <commit-or-tag> [--repository <url-or-path>] [--root <checkout>]

Clones the database into a temporary directory, checks out the commit, runs the database's own `scripts/check.py`
and stops on a problem without changing anything. Otherwise it replaces the copied files (`data/machines/*.toml`,
`SCHEMA.md`, `LICENSE`, `scripts/check.py`) of the snapshot folder, writes `SOURCE.toml` (repository, commit, tag,
commit date and one SHA-256 per copied file) and `machsim-core/src/catalog/snapshot.rs`, and prints the counts by
kind and controller. Running it twice with the same commit changes no file.

It is the only program of this repository that uses the network, and only when a person runs it. Standard library
and `git` only. `scripts/check_catalog.py` imports `snapshot_files`, `render_source` and `render_snapshot_rs`.
"""

import argparse
import hashlib
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

REPOSITORY = "https://github.com/curvyo/machine-database"
FOLDER = Path("machsim-core/data/machine-database")
SNAPSHOT_RS = Path("machsim-core/src/catalog/snapshot.rs")
ENTRIES = Path("data/machines")
# The files copied besides the entries, relative to the database and to the snapshot folder.
FIXED = ["LICENSE", "SCHEMA.md", "scripts/check.py"]


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def snapshot_files(source: Path) -> list[str]:
    """The paths (relative to `source`, sorted) the snapshot copies from a database checkout or snapshot folder."""
    entries = sorted(p.relative_to(source).as_posix() for p in (source / ENTRIES).glob("*.toml"))
    return sorted(entries + FIXED)


def render_source(repository: str, commit: str, tag: str | None, commit_date: str, hashes: dict[str, str]) -> str:
    lines = [
        "# Written by scripts/sync_machine_database.py; nothing in this folder is edited by hand.",
        f'repository = "{repository}"',
        f'commit = "{commit}"',
    ]
    if tag:
        lines.append(f'tag = "{tag}"')
    lines.append(f'commit_date = "{commit_date}"')
    for path in sorted(hashes):
        lines += ["", "[[file]]", f'path = "{path}"', f'sha256 = "{hashes[path]}"']
    return "\n".join(lines) + "\n"


def render_snapshot_rs(commit: str, commit_date: str, ids: list[str]) -> str:
    """`snapshot.rs`: the commit, its date (the first ten characters of `commit_date`) and `(id, text)` sorted by id."""
    lines = [
        "// Written by scripts/sync_machine_database.py from machsim-core/data/machine-database/; do not edit.",
        "//! The pinned snapshot of curvyo/machine-database: its commit and date, and the entries sorted by id.",
        "",
        "/// The database's commit.",
        f'pub(super) const COMMIT: &str = "{commit}";',
        "",
        "/// The day of the commit (ISO 8601).",
        f'pub(super) const DATE: &str = "{commit_date[:10]}";',
        "",
        "/// `(id, text)` of every entry, sorted by id.",
        "#[rustfmt::skip]",
        "pub(super) const ENTRIES: &[(&str, &str)] = &[",
    ]
    for entry_id in sorted(ids):
        lines.append(f'    ("{entry_id}", include_str!("../../data/machine-database/data/machines/{entry_id}.toml")),')
    lines.append("];")
    return "\n".join(lines) + "\n"


def git(*args: str, cwd: Path | None = None) -> str:
    done = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, check=False)
    if done.returncode != 0:
        sys.exit(f"git {' '.join(args)}: {done.stderr.strip()}")
    return done.stdout.strip()


def counts(source: Path) -> str:
    kinds: dict[str, int] = {}
    controllers: dict[str, int] = {}
    total = 0
    for path in sorted((source / ENTRIES).glob("*.toml")):
        machine = tomllib.loads(path.read_text(encoding="utf-8"))["machine"]
        total += 1
        kinds[machine["kind"]["v"]] = kinds.get(machine["kind"]["v"], 0) + 1
        controllers[machine["controller"]["v"]] = controllers.get(machine["controller"]["v"], 0) + 1
    by = lambda d: ", ".join(f"{k} {d[k]}" for k in sorted(d))
    return f"{total} entries; kind: {by(kinds)}; controller: {by(controllers)}"


def sync(argument: str, repository: str, root: Path) -> int:
    with tempfile.TemporaryDirectory(prefix="machine-database-") as scratch:
        clone = Path(scratch) / "clone"
        git("clone", "--quiet", repository, str(clone))
        git("checkout", "--quiet", argument, cwd=clone)
        commit = git("rev-parse", "HEAD", cwd=clone)
        commit_date = git("log", "-1", "--format=%cI", cwd=clone)
        tags = sorted(git("tag", "--points-at", commit, cwd=clone).split())
        checked = subprocess.run(
            [sys.executable, "-I", "scripts/check.py"], cwd=clone, capture_output=True, text=True, check=False
        )
        if checked.returncode != 0:
            print(checked.stdout.rstrip())
            print("sync_machine_database: the database's check.py reports problems; nothing was changed", file=sys.stderr)
            return 1
        files = snapshot_files(clone)
        data = {path: (clone / path).read_bytes() for path in files}
        folder = root / FOLDER
        for path in snapshot_files(folder) if folder.is_dir() else []:
            (folder / path).unlink()
        for path, content in data.items():
            target = folder / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)
        hashes = {path: sha256(content) for path, content in data.items()}
        (folder / "SOURCE.toml").write_text(
            render_source(repository, commit, tags[0] if tags else None, commit_date, hashes), encoding="utf-8"
        )
        ids = [Path(p).stem for p in files if p.startswith(ENTRIES.as_posix() + "/")]
        (root / SNAPSHOT_RS).write_text(render_snapshot_rs(commit, commit_date, ids), encoding="utf-8")
        print(f"snapshot {commit[:7]} {commit_date[:10]}: {counts(clone)}")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", maxsplit=1)[0])
    parser.add_argument("commit", help="a commit or tag of the database")
    parser.add_argument("--repository", default=REPOSITORY, help="the database to clone (default: its GitHub URL)")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent, help="the checkout to write")
    args = parser.parse_args(argv)
    return sync(args.commit, args.repository, args.root)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
