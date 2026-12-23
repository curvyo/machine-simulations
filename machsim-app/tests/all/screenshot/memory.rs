//! Spec a9j7 parts B and C, UX notes "Machine line and Use for this machine", "Start screen" and "Magazine": the Tools tab after
//! Use for this machine, Save as with its ticked check box, the start screen with the remembered library of the customer's two
//! Volksfräsen, a broken memory file as a warning, and the magazine of the ATC router being edited. Ignored like the other
//! screenshot tests; they work on a copy of `config/`, so saving never touches the repository.

use std::path::{Path, PathBuf};

use super::{keep, shoot, shoot_start_with};

const LINES: &str = "tests/fixtures/3axis-lines.events.txt.gz";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// A copy of the repository's `config/` below the target directory with a second library `my-tools` (the hobby tools under
/// another title); returns its path.
fn config_copy(name: &str) -> PathBuf {
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-config"));
    drop(std::fs::remove_dir_all(&to));
    copy_dir(&root().join("config"), &to);
    let hobby = std::fs::read_to_string(to.join("tools/hobby-tools.toml")).unwrap();
    std::fs::write(
        to.join("tools/my-tools.toml"),
        hobby.replace("name = \"Hobby tools\"", "name = \"My tools\""),
    )
    .unwrap();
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

fn remember(config: &Path, key: &str, text: &str) {
    let path = config.join(format!("machine-tools/{key}.toml"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A recorded run with these server flags on the copy `config`; the app shows `key`'s tab, makes `steps`, and saves the picture.
fn take(name: &str, config: &Path, flags: &[&str], key: &str, steps: &[&str]) -> PathBuf {
    let config = config.to_str().unwrap();
    let mut server = vec!["--events", LINES, "--config", config];
    server.extend(flags);
    let mut app = vec!["--screenshot-at", "0"];
    // No key: the Job tab, which is the one shown when the app starts.
    if !key.is_empty() {
        app.extend(["--screenshot-key", key]);
    }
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
fn a9j7b_the_tools_tab_after_use_for_this_machine_says_which_library_the_machine_uses() {
    let config = config_copy("m-use");
    let picture = take(
        "m-tools-use",
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
        "l",
        &["tools-select:2", "tools-use"],
    );
    assert!(picture.exists());
    assert!(
        std::fs::read_to_string(config.join("machine-tools/hobby-router.toml"))
            .unwrap()
            .contains("hobby-tools")
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7b_save_as_has_the_check_box_use_for_this_machine_ticked() {
    let config = config_copy("m-saveas");
    take(
        "m-tools-save-as",
        &config,
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
        "l",
        &[
            "tools-select:2",
            "tools-type:diameter=4",
            "tools-save-as",
            "tools-name:my-own",
        ],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7b_a_broken_memory_file_is_a_warning_in_the_job_tab() {
    let config = config_copy("m-broken");
    remember(&config, "hobby-router", "format_version = 1\ntools = \n");
    take(
        "m-broken-file",
        &config,
        &["--machine", "hobby-router"],
        "",
        &[],
    );
    let config = config_copy("m-gone");
    remember(
        &config,
        "hobby-router",
        "format_version = 1\ntools = \"gone\"\n",
    );
    take(
        "m-gone-library",
        &config,
        &["--machine", "hobby-router"],
        "",
        &[],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7c_the_magazine_of_the_atc_router_being_edited() {
    let config = config_copy("m-slots");
    let flags = ["--machine", "atc-router", "--tools", "atc-tools"];
    take("m-slots-clean", &config, &flags, "l", &[]);
    take("m-slots-edited", &config, &flags, "l", &["tools-slot:3=5"]);
    // A tool the library lacks is accepted: the row says so and the Job tab shows the existing warning.
    take("m-slots-missing", &config, &flags, "l", &["tools-slot:3=9"]);
    take(
        "m-slots-missing-job",
        &config,
        &flags,
        "",
        &["tools-slot:3=9"],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn a9j7b_the_start_screen_shows_the_library_each_volksfraese_remembers() {
    let config = config_copy("m-start");
    remember(
        &config,
        "volksfraese-vf1",
        "format_version = 1\ntools = \"hobby-tools\"\n",
    );
    remember(
        &config,
        "db/unclephil-volksfraese-vf1",
        "format_version = 1\ntools = \"my-tools\"\n",
    );
    let flags = ["--config", config.to_str().unwrap()];
    shoot_start_with(
        "m-start-vf1-file",
        &[
            "machine:volksfraese-vf1",
            "controller:recording",
            "file:3axis-lines.events.txt.gz",
        ],
        None,
        &flags,
    );
    shoot_start_with(
        "m-start-vf1-db",
        &[
            "machine:db:unclephil-volksfraese-vf1",
            "controller:recording",
            "file:3axis-lines.events.txt.gz",
        ],
        None,
        &flags,
    );
}
