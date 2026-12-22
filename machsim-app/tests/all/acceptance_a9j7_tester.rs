//! Tester's black-box check of spec a9j7 part A criterion 22 in `machsim-app`: the app writes no file outside the
//! two places the spec names (the recent-files list and the screenshots). Read from the source text, not the code's
//! behaviour, so it holds without a window.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn c22_the_app_writes_files_only_in_recent_file_and_the_screenshots() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    assert!(!files.is_empty());
    let writes = [
        "fs::write(",
        "fs::rename(",
        "fs::remove_file(",
        "fs::remove_dir",
        "fs::create_dir",
        "File::create(",
        "OpenOptions::new(",
        "fs::copy(",
    ];
    let mut hits = Vec::new();
    for file in &files {
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        if name == "recent_file.rs" || name.starts_with("screenshot") {
            continue;
        }
        // Criterion 22 as written ("none outside recent_file.rs and screenshot*.rs") is too narrow: the app has always written the
        // private folder and the log of the server it starts with `--serve` (spec s9ke). Its point is that no configuration
        // file is written by the app, so these three files are let through, amended in adrs.md of a9j7 (2026-12-22), and
        // checked not to touch the config folder.
        if matches!(
            name.as_str(),
            "server_child.rs" | "server_host.rs" | "server_log.rs"
        ) {
            let text = std::fs::read_to_string(file).unwrap();
            assert!(
                !text.to_lowercase().contains("config"),
                "{name}: a server-child file must not write under the config folder"
            );
            continue;
        }
        let text = std::fs::read_to_string(file).unwrap();
        for (number, line) in text.lines().enumerate() {
            if writes.iter().any(|w| line.contains(w)) {
                hits.push(format!(
                    "{}:{}: {}",
                    file.display(),
                    number + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "the app writes outside its own files: {hits:#?}"
    );
}
