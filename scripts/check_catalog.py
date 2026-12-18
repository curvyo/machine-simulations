#!/usr/bin/env python3
"""Offline check of the machine database snapshot (spec 95sn criterion 10, ADR 9vs7). Standard library only.

Usage: python3 -I scripts/check_catalog.py [--root <checkout>]

Checks that the files of machsim-core/data/machine-database/ are exactly the files of its SOURCE.toml with their
SHA-256 hashes, that machsim-core/src/catalog/snapshot.rs is what scripts/sync_machine_database.py writes for them,
and that the copied scripts/check.py (which imports the copied scripts/machines.py) reports no problem over the copied
entries. Prints one line per problem naming the file and exits 1; otherwise prints the counts line
`snapshot <commit 7> <date>: <n> entries (<d> described, <p> placeholders), <m> machines (<r> runnable)` and exits 0.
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
    """The sync script as a module (`-I` keeps this directory off the import path)."""
    sys.dont_write_bytecode = True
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
    # Nothing else may sit in the folder (a bytecode cache, an editor's backup): it is what SOURCE.toml describes.
    on_disk = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
    for path in sorted(on_disk - actual - {"SOURCE.toml"}):
        problems.append(f"{sync.FOLDER}/{path}: is not a file of the snapshot (SOURCE.toml does not list it)")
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
            [sys.executable, "-I", "-B", str(checker)], capture_output=True, text=True, check=False, cwd=folder
        )
        reported = done.stdout.strip().splitlines()
        if done.returncode != 0 or not reported or not reported[-1].endswith(" 0 problems"):
            problems += [f"{sync.FOLDER}/data/machines: check.py: {line}" for line in reported] or [
                f"{sync.FOLDER}/scripts/check.py: exit {done.returncode}: {done.stderr.strip()}"
            ]
    try:
        line = sync.summary_line(folder, commit, str(source.get("commit_date", "")))
    except (OSError, SyntaxError, AttributeError, ImportError):
        line = ""  # scripts/machines.py is missing or broken: the problems above say so
    return problems, line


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
