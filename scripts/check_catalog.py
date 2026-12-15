#!/usr/bin/env python3
"""Offline check of the machine database snapshot (spec 95sn criterion 10, ADR 9vs7). Standard library only.

Usage: python3 -I scripts/check_catalog.py [--root <checkout>]

Checks that the files of machsim-core/data/machine-database/ are exactly the files of its SOURCE.toml with their
SHA-256 hashes, that machsim-core/src/catalog/snapshot.rs is what scripts/sync_machine_database.py writes for them,
and that the copied scripts/check.py reports no problem over the copied entries. Prints one line per problem naming
the file and exits 1; otherwise prints the counts and exits 0.
"""

import argparse
import importlib.util
import re
import subprocess
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
COMMIT = re.compile(r"^[0-9a-f]{40}$")


def load_sync():
    sys.dont_write_bytecode = True
    """The sync script as a module (`-I` keeps this directory off the import path)."""
    spec = importlib.util.spec_from_file_location("sync_machine_database", HERE / "sync_machine_database.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def check(root: Path) -> tuple[list[str], str]:
    sync = load_sync()
    folder = root / sync.FOLDER
    snapshot_rs = root / sync.SNAPSHOT_RS
    problems: list[str] = []
    source_path = folder / "SOURCE.toml"
    try:
        source = tomllib.loads(source_path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as error:
        return [f"{sync.FOLDER}/SOURCE.toml: cannot be read ({error})"], ""
    commit = source.get("commit", "")
    if not COMMIT.match(commit):
        problems.append(f"{sync.FOLDER}/SOURCE.toml: commit must be 40 hex characters")
    if source.get("repository") != sync.REPOSITORY:
        problems.append(f"{sync.FOLDER}/SOURCE.toml: repository must be {sync.REPOSITORY}")
    if not str(source.get("commit_date", "")).strip():
        problems.append(f"{sync.FOLDER}/SOURCE.toml: commit_date is missing")
    listed = {entry.get("path", ""): entry.get("sha256", "") for entry in source.get("file", [])}
    actual = set(sync.snapshot_files(folder))
    for path in sorted(actual | set(listed)):
        name = f"{sync.FOLDER}/{path}"
        if path not in listed:
            problems.append(f"{name}: not listed in SOURCE.toml")
        elif path not in actual:
            problems.append(f"{name}: listed in SOURCE.toml but missing")
        elif sync.sha256((folder / path).read_bytes()) != listed[path]:
            problems.append(f"{name}: differs from the hash in SOURCE.toml")
    prefix = sync.ENTRIES.as_posix() + "/"
    ids = [Path(path).stem for path in sorted(actual) if path.startswith(prefix)]
    wanted = sync.render_snapshot_rs(commit, str(source.get("commit_date", "")), ids)
    try:
        written = snapshot_rs.read_text(encoding="utf-8")
    except OSError:
        problems.append(f"{sync.SNAPSHOT_RS}: missing")
    else:
        if written != wanted:
            missing = [i for i in ids if f'("{i}", ' not in written]
            detail = f" (no entry for {', '.join(missing)})" if missing else ""
            problems.append(f"{sync.SNAPSHOT_RS}: is not what scripts/sync_machine_database.py writes{detail}")
    checker = folder / "scripts" / "check.py"
    if checker.is_file():
        done = subprocess.run(
            [sys.executable, "-I", str(checker)], capture_output=True, text=True, check=False, cwd=folder
        )
        reported = done.stdout.strip().splitlines()
        if done.returncode != 0 or not reported or not reported[-1].endswith(" 0 problems"):
            problems += [f"{sync.FOLDER}/data/machines: check.py: {line}" for line in reported] or [
                f"{sync.FOLDER}/scripts/check.py: exit {done.returncode}: {done.stderr.strip()}"
            ]
    return problems, summary(folder, sync, commit, source.get("commit_date", ""))


def summary(folder: Path, sync, commit: str, commit_date: str) -> str:
    kinds: dict[str, int] = {}
    controllers: dict[str, int] = {}
    total = 0
    for path in sorted((folder / sync.ENTRIES).glob("*.toml")):
        try:
            machine = tomllib.loads(path.read_text(encoding="utf-8"))["machine"]
            kind, controller = machine["kind"]["v"], machine["controller"]["v"]
        except (OSError, KeyError, tomllib.TOMLDecodeError):
            continue
        total += 1
        kinds[kind] = kinds.get(kind, 0) + 1
        controllers[controller] = controllers.get(controller, 0) + 1
    by = lambda d: ", ".join(f"{k} {d[k]}" for k in sorted(d))
    return f"snapshot {commit[:7]} {commit_date[:10]}: {total} entries; kind: {by(kinds)}; controller: {by(controllers)}"


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", maxsplit=1)[0])
    parser.add_argument("--root", type=Path, default=HERE.parent, help="the checkout to check")
    problems, summary_line = check(parser.parse_args(argv).root)
    for line in problems:
        print(line)
    if problems:
        return 1
    print(summary_line)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
