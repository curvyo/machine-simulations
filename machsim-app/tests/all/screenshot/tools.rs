//! Spec a9j7 part A, UX notes "Tools tab" and "Preview in the 3D view": the pictures of the Tools tab with a library listed and
//! one tool selected (the form and the cutter as a preview), a field with a validation error, a V bit being edited, Save as
//! with the name field, the Replace? row, the Discard changes? row, the tab read-only during a live run, and the saved state.
//! Ignored like the other screenshot tests (a display and the built `machsim-server`); the tester and the lead view the PNGs in
//! `target/screenshots/`. They work on a copy of `config/`, so saving never touches the repository.

use std::path::{Path, PathBuf};

use super::{keep, shoot};

const LINES: &str = "tests/fixtures/3axis-lines.events.txt.gz";

/// A copy of the repository's `config/` below the target directory; returns its path.
fn config_copy(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-config"));
    drop(std::fs::remove_dir_all(&to));
    copy_dir(&root.join("config"), &to);
    to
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

/// Takes the picture `name` of the recorded run with `hobby-tools`, the Tools tab shown, paused at 0, after `steps`.
fn take(name: &str, steps: &[&str]) -> PathBuf {
    let config = config_copy(name);
    let config = config.to_str().unwrap();
    let server = [
        "--events",
        LINES,
        "--config",
        config,
        "--tools",
        "hobby-tools",
    ];
    let mut app = vec!["--screenshot-at", "0", "--screenshot-key", "l"];
    for step in steps {
        app.extend(["--screenshot-job", step]);
    }
    let (pixels, channels, picture) = shoot(name, &server, &app);
    let first = &pixels[..channels];
    assert!(
        pixels.chunks(channels).any(|pixel| pixel != first),
        "{name}: a single colour"
    );
    keep(&picture, name);
    println!("picture: {}", picture.display());
    picture
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7_the_tools_tab_lists_the_library_and_previews_the_selected_tool() {
    take("tools-selected", &["tools-select:2"]);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7_a_field_with_a_value_out_of_range_shows_its_limit_in_red() {
    take("tools-error", &["tools-select:2", "tools-draft:diameter=0"]);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7_a_v_bit_being_edited_shows_its_angle_and_the_preview_follows() {
    take(
        "tools-v-angle",
        &["tools-select:4", "tools-draft:angle=100"],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7_save_as_opens_the_name_field() {
    take(
        "tools-save-as",
        &[
            "tools-select:2",
            "tools-type:diameter=4",
            "tools-save-as",
            "tools-name:my-tools",
        ],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7_a_name_that_exists_asks_replace() {
    take(
        "tools-replace",
        &[
            "tools-select:2",
            "tools-type:diameter=4",
            "tools-save-named:atc-tools",
        ],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7_another_library_while_unsaved_asks_discard_changes() {
    take(
        "tools-discard",
        &[
            "tools-select:2",
            "tools-type:diameter=4",
            "tools-load:atc-tools",
        ],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7_after_save_the_library_has_its_file_name_and_is_clean() {
    let picture = take(
        "tools-saved",
        &[
            "tools-select:2",
            "tools-type:diameter=4",
            "tools-save-named:my-tools",
            "wait:1",
        ],
    );
    // The file is written by the server into the copy of the config folder.
    let file =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("tools-saved-config/tools/my-tools.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("diameter = 4"), "{text}");
    assert!(picture.exists());
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7_the_tab_is_read_only_while_a_live_run_is_held() {
    let config = config_copy("tools-running");
    let config = config.to_str().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let gcode = root.join("tests/fixtures/m0-change.nc");
    let firmware = root.join("tests/stand-in/grblhal_stand_in.py");
    let (pixels, channels, picture) = shoot(
        "tools-running",
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config,
            "--tools",
            "hobby-tools",
            "--firmware",
            firmware.to_str().unwrap(),
        ],
        &[
            "--screenshot-key",
            "l",
            "--screenshot-job",
            "tools-select:2",
            // The program holds at its first tool change (`M6`): the run waits for the customer, and the tab is read-only.
            "--screenshot-job",
            "start",
            "--screenshot-job",
            "wait-hold",
        ],
    );
    let first = &pixels[..channels];
    assert!(pixels.chunks(channels).any(|pixel| pixel != first));
    keep(&picture, "tools-running");
    println!("picture: {}", picture.display());
}
