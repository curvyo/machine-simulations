#!/usr/bin/env python3
"""Copies a commit of curvyo/machine-database into machsim-core/data/machine-database/ (spec 95sn, ADR 9vs7).

Usage: python3 -I scripts/sync_machine_database.py <commit-or-tag> [--repository <url-or-path>] [--root <checkout>]

Refuses a branch name and a commit that does not descend from the pinned one (`--accept-history-change` overrides the
second). Clones the database into a temporary directory, checks out the commit, runs the database's own `scripts/check.py`
and stops on a problem without changing anything. Otherwise it replaces the copied files (`data/machines/*.toml`,
`SCHEMA.md`, `LICENSE`, `scripts/check.py`, `scripts/machines.py`) of the snapshot folder, writes `SOURCE.toml` (repository, commit, tag,
commit date and one SHA-256 per copied file) and `machsim-core/src/catalog/snapshot.rs`, and prints the counts line
(entries, described and placeholders, machines after the variants are expanded, how many have a work area). Running it twice with the same commit changes no file.

It is the only program of this repository that uses the network, and only when a person runs it. Standard library
and `git` only. `scripts/check_catalog.py` imports `snapshot_files`, `render_source`, `render_snapshot_rs` and `summary_line`.
"""

import argparse
import hashlib
import importlib.util
import re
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
FIXED = ["LICENSE", "SCHEMA.md", "scripts/check.py", "scripts/machines.py"]


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def snapshot_files(source: Path) -> list[str]:
    """The paths (relative to `source`, sorted) the snapshot copies from a database checkout or snapshot folder."""
    entries = sorted(p.relative_to(source).as_posix() for p in (source / ENTRIES).glob("*.toml"))
    return sorted(entries + [path for path in FIXED if (source / path).is_file()])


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


def expand_machines(source: Path):
    """The database's own `scripts/machines.py` of the checkout or snapshot at `source`, as a module."""
    spec = importlib.util.spec_from_file_location("machine_database_machines", source / "scripts" / "machines.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def summary_line(source: Path, commit: str, commit_date: str) -> str:
    """`snapshot <commit 7> <date>: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)` (spec mr92)."""
    machines = expand_machines(source)
    described = placeholders = combinations = runnable = 0
    for path in sorted((source / ENTRIES).glob("*.toml")):
        try:
            data = tomllib.loads(path.read_text(encoding="utf-8"))
            if data.get("status") == "placeholder":
                placeholders += 1
                continue
            described += 1
            for _, _, combo in machines.combinations(data):
                combinations += 1
                runnable += "work_area" in combo.get("machine", {})
        except (OSError, KeyError, ValueError):
            continue
    return (
        f"snapshot {commit[:7]} {commit_date[:10]}: {described + placeholders} entries "
        f"({described} described, {placeholders} placeholders), {combinations} machines ({runnable} runnable)"
    )


def pinned_commit(root: Path) -> str | None:
    """The commit the snapshot at `root` is pinned to, if it has one."""
    try:
        return tomllib.loads((root / FOLDER / "SOURCE.toml").read_text(encoding="utf-8")).get("commit")
    except (OSError, tomllib.TOMLDecodeError):
        return None


def refuse_branch(argument: str, clone: Path) -> None:
    """A branch moves; the snapshot is pinned to a tag or a full commit sha, never to any spelling of a branch or `HEAD`."""
    def run(*args: str) -> subprocess.CompletedProcess:
        return subprocess.run(["git", *args], cwd=clone, capture_output=True, text=True, check=False)

    if re.fullmatch(r"[0-9a-f]{40}", argument) or run("rev-parse", "--verify", "--quiet", f"refs/tags/{argument}").returncode == 0:
        return
    full = run("rev-parse", "--symbolic-full-name", argument).stdout.split()
    if any(name == "HEAD" or name.startswith(("refs/heads/", "refs/remotes/")) for name in full):
        sys.exit(f"sync_machine_database: `{argument}` is a branch; name a commit or a tag so the pin stays reproducible")


def sync(argument: str, repository: str, root: Path, accept_history_change: bool = False) -> int:
    with tempfile.TemporaryDirectory(prefix="machine-database-") as scratch:
        clone = Path(scratch) / "clone"
        git("clone", "--quiet", repository, str(clone))
        refuse_branch(argument, clone)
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
        old = pinned_commit(root)
        if old and not accept_history_change:
            ancestor = subprocess.run(
                ["git", "merge-base", "--is-ancestor", old, "HEAD"], cwd=clone, capture_output=True, check=False
            ).returncode == 0
            if not ancestor:
                print(
                    f"sync_machine_database: the pinned commit {old[:7]} is not an ancestor of {commit[:7]} "
                    "(history rewritten, a tag moved, or another database); nothing was changed. "
                    "Look at the difference, then repeat with --accept-history-change",
                    file=sys.stderr,
                )
                return 1
        if repository != REPOSITORY:
            print(f"sync_machine_database: warning: {repository} is not {REPOSITORY}", file=sys.stderr)
        missing = [path for path in FIXED if not (clone / path).is_file()]
        if missing:
            print(f"sync_machine_database: the database lacks {', '.join(missing)}; nothing was changed", file=sys.stderr)
            return 1
        files = snapshot_files(clone)
        data = {path: (clone / path).read_bytes() for path in files}
        folder = root / FOLDER
        for path in snapshot_files(folder) if folder.is_dir() else []:
            (folder / path).unlink(missing_ok=True)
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
        print(summary_line(clone, commit, commit_date))
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", maxsplit=1)[0])
    parser.add_argument("commit", help="a commit or tag of the database")
    parser.add_argument("--repository", default=REPOSITORY, help="the database to clone (default: its GitHub URL)")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent, help="the checkout to write")
    parser.add_argument(
        "--accept-history-change",
        action="store_true",
        help="go on although the pinned commit is not an ancestor of the new one",
    )
    args = parser.parse_args(argv)
    return sync(args.commit, args.repository, args.root, args.accept_history_change)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
