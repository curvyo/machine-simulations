//! Black-box tests of spec 95sn criteria 10 and 11: `scripts/check_catalog.py` on copies of the tree, and the sync
//! script (`scripts/sync_machine_database.py`) on the pinned commit (network, `#[ignore]`) and on a local database
//! commit that `check.py` refuses. Every test works on copies below the target directory, never on the checkout.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    // The checkout is one level above the crate (`machsim-core/..`); the first draft went up two levels.
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

const PINNED: &str = "e8c992ac867a1e840a3c000cd865a1a6f466b230";

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// A copy of the parts of the tree the catalog check reads: the snapshot folder and `snapshot.rs`.
fn copy_root(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("t95-scripts-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    copy_dir(
        &repo().join("machsim-core/data"),
        &dir.join("machsim-core/data"),
    );
    std::fs::create_dir_all(dir.join("machsim-core/src/catalog")).unwrap();
    std::fs::copy(
        repo().join("machsim-core/src/catalog/snapshot.rs"),
        dir.join("machsim-core/src/catalog/snapshot.rs"),
    )
    .unwrap();
    dir
}

fn check(root: &Path) -> (bool, String) {
    let out = Command::new("python3")
        .args([
            "-I",
            repo().join("scripts/check_catalog.py").to_str().unwrap(),
            "--root",
        ])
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
fn c10_the_committed_tree_passes_and_prints_the_counts() {
    let root = copy_root("committed");
    let (ok, text) = check(&root);
    assert!(ok, "{text}");
    assert!(
        text.contains("snapshot e8c992a 2026-12-17: 53 entries (34 described, 19 placeholders), 45 machines (42 runnable)"),
        "the counts of spec mr92 criterion 9: {text}"
    );
}

#[test]
fn c10_each_one_change_to_the_snapshot_fails_naming_the_file() {
    type Change = fn(&Path);
    let cases: Vec<(&str, Change, &str)> = vec![
        (
            "byte",
            |root| {
                let path = root.join(
                    "machsim-core/data/machine-database/data/machines/sienci-altmill-4x8.toml",
                );
                let mut text = std::fs::read(&path).unwrap();
                text.push(b' ');
                std::fs::write(path, text).unwrap();
            },
            "sienci-altmill-4x8.toml",
        ),
        (
            "removed",
            |root| {
                std::fs::remove_file(
                    root.join("machsim-core/data/machine-database/data/machines/xtool-d1-pro.toml"),
                )
                .unwrap();
            },
            "xtool-d1-pro",
        ),
        (
            "extra",
            |root| {
                std::fs::write(
                    root.join("machsim-core/data/machine-database/data/machines/zz-extra.toml"),
                    "schema = 1\n",
                )
                .unwrap();
            },
            "zz-extra.toml",
        ),
        (
            "snapshot-rs",
            |root| {
                let path = root.join("machsim-core/src/catalog/snapshot.rs");
                let text = std::fs::read_to_string(&path).unwrap();
                let kept: String = text
                    .lines()
                    .filter(|l| !l.contains("xtool-d1-pro"))
                    .flat_map(|l| [l, "\n"])
                    .collect();
                assert_ne!(kept, text, "the snapshot lists xtool-d1-pro");
                std::fs::write(path, kept).unwrap();
            },
            "snapshot.rs",
        ),
    ];
    for (name, change, file) in cases {
        let root = copy_root(name);
        change(&root);
        let (ok, text) = check(&root);
        assert!(!ok, "{name}: the check passed: {text}");
        let problems: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        assert!(!problems.is_empty(), "{name}: no problem line");
        assert!(
            problems.iter().any(|l| l.contains(file)),
            "{name}: no line names {file}: {text}"
        );
    }
}

#[test]
#[ignore = "needs the network: run by hand (criterion 11), the sync of the pinned commit changes no file"]
fn c11_the_sync_of_the_pinned_commit_on_the_committed_tree_changes_no_file() {
    let root = copy_root("sync");
    let out = Command::new("python3")
        .args([
            "-I",
            repo()
                .join("scripts/sync_machine_database.py")
                .to_str()
                .unwrap(),
            PINNED,
            "--root",
        ])
        .arg(&root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let same = |relative: &str| {
        assert_eq!(
            std::fs::read(root.join(relative)).unwrap(),
            std::fs::read(repo().join(relative)).unwrap(),
            "{relative} changed"
        );
    };
    same("machsim-core/src/catalog/snapshot.rs");
    same("machsim-core/data/machine-database/SOURCE.toml");
    for entry in
        std::fs::read_dir(repo().join("machsim-core/data/machine-database/data/machines")).unwrap()
    {
        let name = entry.unwrap().file_name();
        same(&format!(
            "machsim-core/data/machine-database/data/machines/{}",
            name.to_str().unwrap()
        ));
    }
}

#[test]
fn c11_a_database_commit_that_check_py_refuses_stops_with_its_lines_and_changes_nothing() {
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("t95-refused-db");
    drop(std::fs::remove_dir_all(&work));
    std::fs::create_dir_all(&work).unwrap();
    let snapshot = repo().join("machsim-core/data/machine-database");
    for part in ["LICENSE", "SCHEMA.md", "data", "scripts"] {
        let from = snapshot.join(part);
        if from.is_dir() {
            copy_dir(&from, &work.join(part));
        } else {
            std::fs::copy(&from, work.join(part)).unwrap();
        }
    }
    let entry = work.join("data/machines/sienci-altmill-4x8.toml");
    let text = std::fs::read_to_string(&entry).unwrap();
    std::fs::write(
        &entry,
        text.replacen(
            "kind       = { v = \"cnc\"",
            "kind       = { v = \"lathe\"",
            1,
        ),
    )
    .unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=tester",
                "-c",
                "user.email=tester@example.invalid",
            ])
            .args(args)
            .current_dir(&work)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "broken entry"]);
    let commit = git(&["rev-parse", "HEAD"]);

    let root = copy_root("refused");
    let before = std::fs::read(root.join("machsim-core/src/catalog/snapshot.rs")).unwrap();
    let before_entry = std::fs::read(
        root.join("machsim-core/data/machine-database/data/machines/sienci-altmill-4x8.toml"),
    )
    .unwrap();
    let out = Command::new("python3")
        .args([
            "-I",
            repo()
                .join("scripts/sync_machine_database.py")
                .to_str()
                .unwrap(),
            &commit,
            "--repository",
        ])
        .arg(&work)
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success(), "{text}");
    assert!(
        text.contains("lathe") || text.contains("sienci-altmill-4x8"),
        "the database's problem lines: {text}"
    );
    assert_eq!(
        std::fs::read(root.join("machsim-core/src/catalog/snapshot.rs")).unwrap(),
        before
    );
    assert_eq!(
        std::fs::read(
            root.join("machsim-core/data/machine-database/data/machines/sienci-altmill-4x8.toml")
        )
        .unwrap(),
        before_entry
    );
}
