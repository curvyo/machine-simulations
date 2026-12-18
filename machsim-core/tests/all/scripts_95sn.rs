//! Spec 95sn criteria 10 and 11 (offline half): `scripts/check_catalog.py` on a copy of the tree, and the sync script
//! refusing a database whose entries its own `check.py` reports. Needs `python3` and `git`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// A copy of the snapshot folder and `snapshot.rs` below the target directory.
fn tree(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("95sn-{name}"));
    drop(std::fs::remove_dir_all(&root));
    copy_dir(
        &repo().join("machsim-core/data/machine-database"),
        &root.join("machsim-core/data/machine-database"),
    );
    std::fs::create_dir_all(root.join("machsim-core/src/catalog")).unwrap();
    std::fs::copy(
        repo().join("machsim-core/src/catalog/snapshot.rs"),
        root.join("machsim-core/src/catalog/snapshot.rs"),
    )
    .unwrap();
    root
}

fn check(root: &Path) -> Output {
    Command::new("python3")
        .arg("-I")
        .arg(repo().join("scripts/check_catalog.py"))
        .arg("--root")
        .arg(root)
        .output()
        .unwrap()
}

fn problems(root: &Path) -> String {
    let out = check(root);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8(out.stdout).unwrap()
}

const ENTRY: &str = "machsim-core/data/machine-database/data/machines/sienci-altmill-4x8.toml";

#[test]
fn c10_the_committed_snapshot_passes_and_prints_the_counts() {
    let out = Command::new("python3")
        .arg("-I")
        .arg(repo().join("scripts/check_catalog.py"))
        .current_dir(repo())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        "snapshot e8c992a 2026-12-17: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)"
    );
}

#[test]
fn c10_a_changed_byte_a_removed_entry_an_extra_file_or_a_short_snapshot_rs_fail() {
    let root = tree("c10-byte");
    let path = root.join(ENTRY);
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push(' ');
    std::fs::write(&path, text).unwrap();
    let shown = problems(&root);
    assert!(
        shown.contains("sienci-altmill-4x8.toml: differs from the hash in SOURCE.toml"),
        "{shown}"
    );

    let root = tree("c10-removed");
    std::fs::remove_file(root.join(ENTRY)).unwrap();
    let shown = problems(&root);
    assert!(
        shown.contains("sienci-altmill-4x8.toml: listed in SOURCE.toml but missing"),
        "{shown}"
    );

    let root = tree("c10-extra");
    std::fs::copy(
        root.join(ENTRY),
        root.join("machsim-core/data/machine-database/data/machines/extra-one.toml"),
    )
    .unwrap();
    let shown = problems(&root);
    assert!(
        shown.contains("extra-one.toml: not listed in SOURCE.toml"),
        "{shown}"
    );

    let root = tree("c10-rs");
    let rs = root.join("machsim-core/src/catalog/snapshot.rs");
    let text = std::fs::read_to_string(&rs).unwrap();
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| !l.contains("\"xtool-d1-pro\""))
        .collect();
    let short = kept.join("\n") + "\n";
    std::fs::write(&rs, short).unwrap();
    let shown = problems(&root);
    assert!(
        shown.contains("snapshot.rs: is not what scripts/sync_machine_database.py writes"),
        "{shown}"
    );
    assert!(shown.contains("xtool-d1-pro"), "{shown}");
}

/// Spec mr92 criterion 9: `scripts/machines.py` is hashed too (`check.py` imports it).
#[test]
fn mr92_c9_a_changed_byte_in_machines_py_fails_naming_the_file() {
    let root = tree("c9-machines-py");
    let path = root.join("machsim-core/data/machine-database/scripts/machines.py");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push('\n');
    std::fs::write(&path, text).unwrap();
    let shown = problems(&root);
    assert!(
        shown.contains("scripts/machines.py: differs from the hash in SOURCE.toml"),
        "{shown}"
    );
    let root = tree("c9-machines-gone");
    std::fs::remove_file(root.join("machsim-core/data/machine-database/scripts/machines.py"))
        .unwrap();
    let shown = problems(&root);
    assert!(
        shown.contains("scripts/machines.py: listed in SOURCE.toml but missing"),
        "{shown}"
    );
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[test]
fn c11_a_commit_whose_entries_check_py_refuses_changes_nothing() {
    let database = Path::new(env!("CARGO_TARGET_TMPDIR")).join("95sn-c11-db");
    drop(std::fs::remove_dir_all(&database));
    let snapshot = repo().join("machsim-core/data/machine-database");
    for folder in ["data", "scripts"] {
        copy_dir(&snapshot.join(folder), &database.join(folder));
    }
    for file in ["LICENSE", "SCHEMA.md"] {
        std::fs::copy(snapshot.join(file), database.join(file)).unwrap();
    }
    std::fs::copy(
        repo().join("machsim-core/tests/fixtures/catalog/bad/unknown-key.toml"),
        database.join("data/machines/unknown-key.toml"),
    )
    .unwrap();
    git(&database, &["init", "-q"]);
    git(&database, &["add", "."]);
    git(&database, &["commit", "-q", "-m", "bad"]);
    let root = tree("c11");
    let commit = head(&database);
    let before = std::fs::read(root.join("machsim-core/src/catalog/snapshot.rs")).unwrap();
    let out = Command::new("python3")
        .arg("-I")
        .arg(repo().join("scripts/sync_machine_database.py"))
        .args([commit.as_str(), "--repository"])
        .arg(&database)
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let shown = String::from_utf8(out.stdout).unwrap();
    assert!(
        shown.contains("unknown-key.toml: unknown key: unknown key")
            || shown.contains("unknown-key.toml"),
        "{shown}"
    );
    assert_eq!(
        std::fs::read(root.join("machsim-core/src/catalog/snapshot.rs")).unwrap(),
        before
    );
    assert!(check(&root).status.success(), "the tree changed");
}

/// A database repository with the snapshot's own files as one commit, and a branch `main`.
fn database(name: &str) -> PathBuf {
    let database = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("95sn-{name}-db"));
    drop(std::fs::remove_dir_all(&database));
    let snapshot = repo().join("machsim-core/data/machine-database");
    for folder in ["data", "scripts"] {
        copy_dir(&snapshot.join(folder), &database.join(folder));
    }
    for file in ["LICENSE", "SCHEMA.md"] {
        std::fs::copy(snapshot.join(file), database.join(file)).unwrap();
    }
    git(&database, &["init", "-q", "-b", "main"]);
    git(&database, &["add", "."]);
    git(&database, &["commit", "-q", "-m", "one"]);
    database
}

fn sync(database: &Path, root: &Path, extra: &[&str]) -> (bool, String) {
    let out = Command::new("python3")
        .arg("-I")
        .arg(repo().join("scripts/sync_machine_database.py"))
        .args(extra)
        .arg("--repository")
        .arg(database)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn review_the_sync_refuses_a_branch_name() {
    let database = database("branch");
    let root = tree("branch");
    for spelling in [
        "main",
        "origin/main",
        "refs/heads/main",
        "refs/remotes/origin/main",
        "HEAD",
    ] {
        let (ok, text) = sync(&database, &root, &[spelling]);
        assert!(!ok && text.contains("is a branch"), "{spelling}: {text}");
    }
}

fn head(dir: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn review_the_sync_refuses_a_commit_that_does_not_descend_from_the_pinned_one_unless_told() {
    let database = database("history");
    let root = tree("history");
    // The database's one commit is unrelated to the pinned a8e705b, as after a rewritten history.
    let commit = head(&database);
    let (ok, text) = sync(&database, &root, &[&commit]);
    assert!(!ok && text.contains("not an ancestor"), "{text}");
    let (ok, text) = sync(&database, &root, &[&commit, "--accept-history-change"]);
    assert!(ok, "{text}");
    assert!(
        text.contains("is not https://github.com/curvyo/machine-database"),
        "{text}"
    );
    // The snapshot now names a foreign repository: the CI check says so.
    let shown = problems(&root);
    assert!(shown.contains("repository must be"), "{shown}");
}

#[test]
fn c10_a_stray_file_in_the_snapshot_folder_fails_and_a_check_leaves_none() {
    let root = tree("c10-stray");
    let stray = root
        .join("machsim-core/data/machine-database/scripts/__pycache__/machines.cpython-399.pyc");
    std::fs::create_dir_all(stray.parent().unwrap()).unwrap();
    std::fs::write(&stray, b"\0").unwrap();
    let shown = problems(&root);
    assert!(
        shown.contains("machines.cpython-399.pyc: is not a file of the snapshot"),
        "{shown}"
    );

    // The copied check.py imports machines.py: the check must not leave a bytecode cache next to it.
    let root = tree("c10-no-cache");
    assert!(check(&root).status.success());
    assert!(
        !root
            .join("machsim-core/data/machine-database/scripts/__pycache__")
            .exists(),
        "check_catalog.py left a __pycache__ in the snapshot folder"
    );
}
