//! Criterion 13: the core has no dependency on I/O, clock, thread or random-number crates.
//! Reads `machsim-core/Cargo.toml` and the `Cargo.lock` closure of its normal dependencies.

use std::collections::BTreeSet;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Keys of the `[dependencies]` table of `machsim-core/Cargo.toml`.
fn direct_dependencies() -> Vec<String> {
    let manifest = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let mut in_table = false;
    let mut names = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_table = line == "[dependencies]";
        } else if in_table && !line.is_empty() && !line.starts_with('#') {
            names.push(line.split(['.', ' ', '=']).next().unwrap().to_owned());
        }
    }
    names
}

/// Names reachable from `start` through the `dependencies` lists of `Cargo.lock`.
fn closure(start: &[String]) -> BTreeSet<String> {
    let lock = std::fs::read_to_string(root().join("../Cargo.lock")).unwrap();
    let mut packages: Vec<(String, Vec<String>)> = Vec::new();
    let mut in_dependencies = false;
    for line in lock.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("name = \"") {
            packages.push((name.trim_end_matches('"').to_owned(), Vec::new()));
            in_dependencies = false;
        } else if line.starts_with("dependencies = [") {
            in_dependencies = true;
        } else if line == "]" {
            in_dependencies = false;
        } else if in_dependencies {
            let name = line
                .trim_matches(|c| c == '"' || c == ',')
                .split(' ')
                .next()
                .unwrap();
            packages.last_mut().unwrap().1.push(name.to_owned());
        }
    }
    let mut seen = BTreeSet::new();
    let mut todo: Vec<String> = start.to_vec();
    while let Some(name) = todo.pop() {
        if seen.insert(name.clone()) {
            for (package, dependencies) in &packages {
                if *package == name {
                    todo.extend(dependencies.iter().cloned());
                }
            }
        }
    }
    seen
}

#[test]
fn c13_the_only_direct_dependencies_are_the_error_and_stream_encoding_crates() {
    // Spec b9zd adds the pure `serde` and `serde_json` for the state stream, spec ed3f (criterion 7) the pure `toml`
    // for the configuration files, spec a9j7 (Frage w9dg B) the pure `toml_edit` that edits a tool library's file without losing
    // its comments; the test below checks that no I/O, clock, thread or random-number crate comes with it.
    assert_eq!(
        direct_dependencies(),
        vec![
            "serde".to_owned(),
            "serde_json".to_owned(),
            "thiserror".to_owned(),
            "toml".to_owned(),
            "toml_edit".to_owned()
        ]
    );
}

#[test]
fn c13_no_io_clock_thread_or_random_crate_is_reachable() {
    let reachable = closure(&direct_dependencies());
    assert!(
        reachable.contains("thiserror"),
        "the closure walk found nothing: {reachable:?}"
    );
    let banned = [
        "libc",
        "rand",
        "rand_core",
        "getrandom",
        "fastrand",
        "tokio",
        "async-std",
        "smol",
        "mio",
        "socket2",
        "chrono",
        "time",
        "instant",
        "web-time",
        "rayon",
        "crossbeam",
        "parking_lot",
        "once_cell",
        "std-semaphore",
    ];
    let found: Vec<&&str> = banned.iter().filter(|b| reachable.contains(**b)).collect();
    assert!(found.is_empty(), "banned crates in the closure: {found:?}");
}
