//! b9zd criterion 27, m585 criterion 25 and ed3f criterion 29: the picture of a whole run with the cut stock, and of
//! the ATC example during a tool change. Needs a display and a GPU (or software Vulkan, e.g.
//! lavapipe) and the built `machsim-server`, so it is ignored in the gate.
//! Pictures are copied to `target/screenshots/`. All of them use recorded fixtures (no firmware), and CI runs exactly this
//! module (`.github/workflows/ci.yml`, job `screenshots`). Run by hand: `cargo build -p machsim-server -p machsim-app &&
//! xvfb-run -a cargo nextest run --workspace -E 'package(machsim-app) & test(/^screenshot::/)' --run-ignored only`.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod markers;
mod memory;
mod shutoff;
mod table;
mod tools;

/// Copies a finished picture to `target/screenshots/<name>.png`, the one place a person (and the CI artifact upload)
/// looks for them.
fn keep(picture: &Path, name: &str) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("../screenshots");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(picture, dir.join(format!("{name}.png"))).unwrap();
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn c27_the_app_draws_the_whole_run_and_saves_a_picture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("app-shot");
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let (socket, picture) = (dir.join("s.sock"), dir.join("out.png"));

    let mut server = crate::reap::Reaped(
        Command::new(root.join("target/debug/machsim-server"))
            .arg("--events")
            .arg(root.join("tests/fixtures/3axis-fast-a.events.txt.gz"))
            .arg("--socket")
            .arg(&socket)
            .stderr(Stdio::inherit())
            .spawn()
            .expect("build machsim-server first: cargo build -p machsim-server"),
    );
    let end = Instant::now() + Duration::from_secs(20);
    while !socket.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }

    let mut app = crate::reap::Reaped(
        Command::new(env!("CARGO_BIN_EXE_machsim-app"))
            .arg("--socket")
            .arg(&socket)
            .arg("--screenshot")
            .arg(&picture)
            .spawn()
            .unwrap(),
    );
    let end = Instant::now() + Duration::from_secs(300);
    let status = loop {
        if let Some(status) = app.0.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < end, "the app did not finish");
        std::thread::sleep(Duration::from_millis(200));
    };
    crate::reap::kill_tree(&mut server.0);
    assert!(status.success(), "{status}");
    keep(&picture, "app-shot");

    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&picture).unwrap(),
    ));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    let channels = info.color_type.samples();
    let pixels = &pixels[..info.buffer_size()];
    let first = &pixels[..channels];
    assert!(
        pixels.chunks(channels).any(|pixel| pixel != first),
        "a single colour"
    );
    // The trail is orange (1.0, 0.55, 0.1).
    let trail = pixels
        .chunks(channels)
        .filter(|p| p[0] > 200 && (100..190).contains(&p[1]) && p[2] < 90)
        .count();
    assert!(trail >= 1_000, "{trail} trail-coloured pixels");
    // The stock is wood-coloured (red over green over blue, clearly warm); lit, shaded by depth or not, its pixels
    // keep that hue. The tester or lead views the PNG for the pocket, the three holes and the arc groove.
    let wood = pixels
        .chunks(channels)
        .filter(|p| {
            p[0] > p[1] && p[1] > p[2] && i32::from(p[0]) - i32::from(p[2]) >= 40 && p[0] >= 80
        })
        .count();
    assert!(wood >= 1_000, "{wood} stock-coloured pixels");
    println!("picture: {}", picture.display());
}

/// Starts `machsim-server` with `server_args`, runs the app with `app_args` until it saves `picture`, and returns the
/// picture's pixels and channel count.
fn shoot(
    name: &str,
    server_args: &[&str],
    app_args: &[&str],
) -> (Vec<u8>, usize, std::path::PathBuf) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let (socket, picture) = (dir.join("s.sock"), dir.join("out.png"));
    let mut server = crate::reap::Reaped(
        Command::new(root.join("target/debug/machsim-server"))
            .current_dir(&root)
            .args(server_args)
            .arg("--socket")
            .arg(&socket)
            .stderr(Stdio::inherit())
            .spawn()
            .expect("build machsim-server first: cargo build -p machsim-server"),
    );
    let end = Instant::now() + Duration::from_secs(20);
    while !socket.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut app = crate::reap::Reaped(
        Command::new(env!("CARGO_BIN_EXE_machsim-app"))
            .arg("--socket")
            .arg(&socket)
            .arg("--screenshot")
            .arg(&picture)
            .args(app_args)
            .spawn()
            .unwrap(),
    );
    let end = Instant::now() + Duration::from_secs(300);
    let status = loop {
        if let Some(status) = app.0.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            crate::reap::kill_tree(&mut app.0);
            break app.0.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    crate::reap::kill_tree(&mut server.0);
    assert!(status.success(), "{status}");
    keep(&picture, name);
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&picture).unwrap(),
    ));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    pixels.truncate(info.buffer_size());
    (pixels, info.color_type.samples(), picture)
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn ed3f_c29_the_atc_example_during_a_tool_change_shows_the_rack_and_the_highlighted_slot() {
    // (The config is the ed3f copy with the 8 s change time: the shipped `atc-router` has a macro and waits no more, spec zr2q part B.)
    // T2 of `3axis-fast-a` arrives at 49.493 s (rebased, issue 37; tick 791 883 656), 57.493 s after the first 8 s wait; at 60 s the
    // machine waits for slot 2.
    let (pixels, channels, picture) = shoot(
        "app-shot-atc",
        &[
            "--events",
            "tests/fixtures/3axis-fast-a.events.txt.gz",
            "--config",
            "tests/fixtures/config-ed3f",
            "--machine",
            "atc-router",
            "--tools",
            "atc-tools",
            "--material",
            "pine",
        ],
        // Issue 21: the default camera frames the work; `F` frames the whole machine with its rack.
        &["--screenshot-at", "60", "--screenshot-key", "f"],
    );
    let first = &pixels[..channels];
    assert!(
        pixels.chunks(channels).any(|pixel| pixel != first),
        "a single colour"
    );
    // The highlighted slot is orange (1.0, 0.45, 0.0): red high, green clearly below, blue near 0. The tester views
    // the PNG for the six silhouettes on the rack and the orange one in slot 2.
    let orange = pixels
        .chunks(channels)
        .filter(|p| p[0] > 180 && p[1] < 150 && p[1] > 40 && p[2] < 40)
        .count();
    assert!(orange >= 50, "{orange} highlight-coloured pixels");
    println!("picture: {}", picture.display());
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn avqf_c17_a_recorded_g2core_run_draws_the_trail_and_the_cut_stock() {
    // The recorded events of the g2core run of tests/fixtures/fluidnc-3axis.nc: the same machine, trail and stock as for
    // the other controllers (the live run is the same stream, `machsim-server --live --controller g2core`).
    let (pixels, channels, picture) = shoot(
        "app-shot-g2core",
        &["--events", "tests/fixtures/g2core-3axis.events.txt.gz"],
        &[],
    );
    let first = &pixels[..channels];
    assert!(
        pixels.chunks(channels).any(|pixel| pixel != first),
        "a single colour"
    );
    let trail = pixels
        .chunks(channels)
        .filter(|p| p[0] > 200 && (100..190).contains(&p[1]) && p[2] < 90)
        .count();
    assert!(trail >= 500, "{trail} trail-coloured pixels");
    let wood = pixels
        .chunks(channels)
        .filter(|p| {
            p[0] > p[1] && p[1] > p[2] && i32::from(p[0]) - i32::from(p[2]) >= 40 && p[0] >= 80
        })
        .count();
    assert!(wood >= 1_000, "{wood} stock-coloured pixels");
    println!("picture: {}", picture.display());
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn n030_c23_the_probe_router_run_shows_the_setter_the_plate_and_the_green_pads_at_the_contacts() {
    // The `P 1` lines of tests/fixtures/tool-length.events.txt.gz are at 8.367 s (T1 on the plate), 55.263 s (T1 on the
    // setter) and 148.018 s (T2 on the setter); each contact lasts at least 1.6 s. Pictures half a second after them.
    for (name, at) in [
        ("app-shot-n030-plate", "8.9"),
        ("app-shot-n030-setter-t1", "55.8"),
        ("app-shot-n030-setter-t2", "148.5"),
    ] {
        let (pixels, channels, picture) = shoot(
            name,
            &[
                "--events",
                "tests/fixtures/tool-length.events.txt.gz",
                "--config",
                "config",
                "--machine",
                "probe-router",
                "--tools",
                "probe-tools",
                "--material",
                "pine-probe",
            ],
            // `F` frames the whole machine, so that the setter at the back of the table is in the picture.
            &["--screenshot-at", at, "--screenshot-key", "f"],
        );
        // The triggered pads are green (0.1, 0.85, 0.25): green clearly above red and blue; no other part is green.
        let green = pixels
            .chunks(channels)
            .filter(|p| p[1] > 150 && p[0] < 110 && p[2] < 130)
            .count();
        assert!(green >= 20, "{name}: {green} green pixels");
        println!("picture: {}", picture.display());
    }
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn zr2q_a1_the_tool_stands_at_the_setter_while_the_firmware_touches_off() {
    // tests/fixtures/tool-change-mode3.events.txt.gz (spec zr2q part A-i): the first `P 1` is at 86.913 s (T2's tip on the
    // setter pad), the `P 0` of its pull-off at 88.581 s; the picture is taken between them.
    let (pixels, channels, picture) = shoot(
        "app-shot-zr2q-a1-contact",
        &[
            "--events",
            "tests/fixtures/tool-change-mode3.events.txt.gz",
            "--config",
            "config",
            "--machine",
            "limits-setter-router",
            "--tools",
            "probe-tools",
        ],
        // `F` frames the whole machine, so that the setter at the back of the table is in the picture.
        &["--screenshot-at", "87.6", "--screenshot-key", "f"],
    );
    let green = pixels
        .chunks(channels)
        .filter(|p| p[1] > 150 && p[0] < 110 && p[2] < 130)
        .count();
    assert!(green >= 20, "{green} green pixels (the triggered pad)");
    println!("picture: {}", picture.display());
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s8s5x_c24_the_panel_shows_the_program_with_the_running_line_highlighted_after_a_click_seek() {
    // Speed max and Play to the end, then `SeekLine 22`, with the G-code tab shown (`g`): the picture shows the panel with
    // row 22 highlighted. The highlight is the theme's accent fill (0x2F, 0x6F, 0xE0, spec hzak part D); the tester views the
    // PNG for the readable code.
    let (pixels, channels, picture) = shoot(
        "app-shot-8s5x",
        &["--events", "tests/fixtures/3axis-lines.events.txt.gz"],
        &["--screenshot-line", "22", "--screenshot-key", "g"],
    );
    let width = pixels.len() / channels / 800;
    let close =
        |p: &[u8]| (0x27..=0x37).contains(&p[0]) && (0x67..=0x77).contains(&p[1]) && p[2] >= 0xD8;
    let strip = pixels
        .chunks(width * channels)
        .map(|row| {
            row[..(600 * channels).min(row.len())]
                .chunks(channels)
                .filter(|p| close(p))
                .count()
        })
        .max()
        .unwrap();
    assert!(
        strip >= 200,
        "{strip} highlight-coloured pixels in the widest row of the panel"
    );
    println!("picture: {}", picture.display());
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn hzak_a_the_job_panel_the_selection_and_the_ghost_are_drawn_over_the_example_job() {
    // The recorded `3axis-lines` run with `config/jobs/pine-sign.toml`, top view, paused at 0: the block is selected and
    // a ghost of a drag to X 3 Y 60 is shown. The selection and the ghost are the accent colour (0x4C, 0x8D, 0xFF); the
    // tester or lead views the PNG for the Job panel with its fields, the handles, the guide and the label.
    let (pixels, channels, picture) = shoot(
        "app-shot-hzak-a",
        &[
            "--events",
            "tests/fixtures/3axis-lines.events.txt.gz",
            "--config",
            "config",
            "--job",
            "pine-sign",
        ],
        &[
            "--screenshot-at",
            "0",
            "--screenshot-key",
            "7",
            "--screenshot-job",
            "select",
            "--screenshot-job",
            "ghost:3,60",
        ],
    );
    let width = pixels.len() / channels / 800;
    let accent = pixels
        .chunks(channels)
        .enumerate()
        .filter(|(index, p)| {
            // Right of the 300 px panel: the 3D view.
            index % width > 320
                && (0x44..=0x80).contains(&p[0])
                && (0x80..=0xA0).contains(&p[1])
                && p[2] >= 0xE0
        })
        .count();
    assert!(accent >= 300, "{accent} accent-coloured pixels in the view");
    println!("picture: {}", picture.display());
}

mod no_server {
    //! Issue 22: a screenshot run without a server ends with an error instead of waiting for it.

    use std::time::Duration;

    use bevy::prelude::*;
    use machsim_app::net::NetEvent;
    use machsim_app::screenshot::{self, ScreenshotJob};

    use crate::support::{Harness, recorded_hello};

    fn harness(no_server_after: Duration) -> Harness {
        let mut h = Harness::new();
        let mut job = ScreenshotJob::new("/nonexistent/out.png".into(), None);
        job.no_server_after = no_server_after;
        h.app
            .insert_resource(job)
            .add_systems(Update, screenshot::drive);
        h
    }

    #[test]
    fn issue22_no_server_within_the_wait_exits_with_an_error() {
        let mut h = harness(Duration::ZERO);
        h.app.update();
        h.app.update();
        assert!(matches!(h.app.should_exit(), Some(AppExit::Error(_))));
    }

    #[test]
    fn issue22_a_server_that_goes_away_exits_with_an_error() {
        let mut h = harness(Duration::from_secs(3600));
        h.event(NetEvent::Connected);
        h.feed(recorded_hello());
        h.app.update();
        assert!(h.app.should_exit().is_none());
        h.event(NetEvent::Closed);
        h.app.update();
        assert!(matches!(h.app.should_exit(), Some(AppExit::Error(_))));
    }
}

#[test]
fn issue22_help_prints_the_usage_and_exits_zero() {
    for flag in ["--help", "-h"] {
        let output = Command::new(env!("CARGO_BIN_EXE_machsim-app"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success(), "{flag}: {:?}", output.status);
        assert!(String::from_utf8_lossy(&output.stdout).starts_with("usage: machsim-app"));
    }
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan"]
fn issue22_a_screenshot_without_a_server_exits_non_zero_and_names_the_socket() {
    let socket = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-server.sock");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-app"))
        .arg("--socket")
        .arg(&socket)
        .arg("--screenshot")
        .arg("/nonexistent/out.png")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("no server at {}", socket.display())),
        "{stderr}"
    );
}

/// Counts the accent-coloured pixels (0x4C, 0x8D, 0xFF: selection, ghost, guides) right of the 320 px left column.
fn accent_in_view(pixels: &[u8], channels: usize) -> usize {
    let width = pixels.len() / channels / 800;
    pixels
        .chunks(channels)
        .enumerate()
        .filter(|(index, p)| {
            index % width > 320
                && (0x44..=0x80).contains(&p[0])
                && (0x80..=0xA0).contains(&p[1])
                && p[2] >= 0xE0
        })
        .count()
}

/// The live run on the stand-in with `probe-demo` (the program `long-wait.nc` keeps it running for seconds).
fn live_args() -> [&'static str; 11] {
    [
        "--live",
        "--gcode",
        "tests/fixtures/long-wait.nc",
        "--config",
        "config",
        "--job",
        "probe-demo",
        "--controller",
        "grblhal",
        "--firmware",
        "tests/stand-in/grblhal_stand_in.py",
    ]
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn hzak_b_a_live_run_waits_in_setup_and_the_selected_plate_and_its_ghost_are_drawn() {
    // The live run waits in Setup with the Start button; the plate is selected, a ghost of a drag shows its guides and
    // label. The tester or lead views the PNGs for the chip "Live - Setup", the Start button, the Probes fields.
    let (pixels, channels, _) = shoot(
        "app-shot-hzak-b-setup",
        &live_args(),
        &[
            "--screenshot-key",
            "7",
            "--screenshot-job",
            "select-plate",
            "--screenshot-job",
            "ghost-plate:83,30",
        ],
    );
    assert!(accent_in_view(&pixels, channels) >= 300);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn hzak_b_the_run_after_start_and_after_stop_are_drawn() {
    let (_, _, running) = shoot(
        "app-shot-hzak-b-running",
        &live_args(),
        &["--screenshot-job", "start", "--screenshot-job", "wait:1"],
    );
    assert!(running.metadata().unwrap().len() > 0);
    let (_, _, stopped) = shoot(
        "app-shot-hzak-b-stopped",
        &live_args(),
        &[
            "--screenshot-job",
            "start",
            "--screenshot-job",
            "wait:1",
            "--screenshot-job",
            "stop",
        ],
    );
    assert!(stopped.metadata().unwrap().len() > 0);
}

/// Counts the pixels within `tolerance` of `colour` (`[r, g, b]`) in the rectangle `x0..x1`, `y0..y1`.
fn count_colour(
    (pixels, channels, width): (&[u8], usize, usize),
    colour: [u8; 3],
    (x0, y0, x1, y1): (usize, usize, usize, usize),
) -> usize {
    pixels
        .chunks(channels)
        .enumerate()
        .filter(|(index, p)| {
            let (x, y) = (index % width, index / width);
            (x0..x1).contains(&x)
                && (y0..y1).contains(&y)
                && (0..3).all(|c| p[c].abs_diff(colour[c]) <= 3)
        })
        .count()
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn hzak_d_the_three_states_are_drawn_in_the_theme_at_1280_by_800() {
    // Spec hzak part D, criterion 44: the recorded run at line 22 (Job tab), a live run in Setup, and the hold at T2 with
    // the tool list open. The pictures are kept in `target/screenshots/` for the tester, who views them against the layout
    // sketch of ux-notes.md; the checks here find the theme's colours where the sketch puts them: the accent line under the
    // Job tab, the primary Start button, the primary Continue button, the panel colour of the left column.
    let panel = [0x1D, 0x20, 0x26];
    let accent = [0x4C, 0x8D, 0xFF];
    let fill = [0x2F, 0x6F, 0xE0];
    let recorded = [
        "--events",
        "tests/fixtures/3axis-lines.events.txt.gz",
        "--config",
        "config",
        "--job",
        "pine-sign",
    ];
    let (pixels, channels, _) = shoot(
        "app-shot-hzak-d-recorded",
        &recorded,
        // 30 s is the program's line 22. `pine-sign` stops at each tool change (`confirm`), so the run never "ends".
        &["--screenshot-at", "30"],
    );
    let width = pixels.len() / channels / 800;
    let image = (&pixels[..], channels, width);
    assert!(
        count_colour(image, accent, (0, 28, 80, 34)) >= 20,
        "no accent line under the Job tab"
    );
    assert!(count_colour(image, panel, (0, 400, 300, 700)) >= 40_000);

    let (pixels, channels, _) = shoot(
        "app-shot-hzak-d-live-setup",
        &live_args(),
        &["--screenshot-job", "select-plate"],
    );
    let image = (&pixels[..], channels, width);
    assert!(
        count_colour(image, fill, (0, 740, 140, 800)) >= 500,
        "no primary Start button in the bar"
    );

    let (pixels, channels, _) = shoot(
        "app-shot-hzak-d-hold",
        &recorded,
        &[
            "--screenshot-job",
            "wait-hold",
            "--screenshot-job",
            "open-picker",
        ],
    );
    let image = (&pixels[..], channels, width);
    assert!(
        count_colour(image, fill, (300, 560, 1060, 760)) >= 500,
        "no primary Continue button in the card"
    );
}

// ---- spec 2vw2 part A, criterion 24: the sender source -------------------------------------------------------------------

/// What a sender thread does with the address the server printed.
type SenderScript = Box<dyn FnOnce(String) + Send>;

/// A line of a sender's script that sends nothing: the sender asks for the status until the firmware is idle.
const WAIT_IDLE: &str = "(wait for idle)";

/// A G-code sender for the pictures: connects, sends `lines` with the `ok` handshake and then `repeat` over and over.
fn drip(address: &str, lines: &[&str], repeat: &[&str]) {
    use std::io::{BufRead, Write};
    let Ok(stream) = std::net::TcpStream::connect(address.replace("0.0.0.0", "127.0.0.1")) else {
        return;
    };
    drop(stream.set_read_timeout(Some(Duration::from_secs(60))));
    let mut writer = stream.try_clone().unwrap();
    let mut reader = std::io::BufReader::new(stream);
    let program =
        lines.iter().chain(
            repeat
                .iter()
                .cycle()
                .take(if repeat.is_empty() { 0 } else { 100_000 }),
        );
    for line in program {
        if *line == WAIT_IDLE {
            // A sender waits for the motion to end before a `$` command: the firmware refuses `$H` while it moves.
            loop {
                std::thread::sleep(Duration::from_millis(100));
                if writer.write_all(b"?").is_err() {
                    return;
                }
                let mut status = String::new();
                if !reader.read_line(&mut status).is_ok_and(|n| n > 0) {
                    return;
                }
                if status.starts_with("<Idle") {
                    break;
                }
            }
            continue;
        }
        if writer.write_all(format!("{line}\n").as_bytes()).is_err() {
            return;
        }
        loop {
            let mut reply = String::new();
            if !reader.read_line(&mut reply).is_ok_and(|n| n > 0) {
                return;
            }
            if reply.starts_with("ok") || reply.starts_with("error") {
                break;
            }
        }
    }
    // A sender that is done keeps the connection until the picture is taken.
    std::thread::sleep(Duration::from_secs(120));
}

/// The `--firmware` flag for the stand-in when the grblHAL simulator is not built (the CI runner), or when
/// `MACHSIM_SHOTS_STAND_IN` is set; nothing otherwise, so a built checkout shows the real firmware.
fn stand_in_when_no_firmware(root: &Path) -> Vec<String> {
    let built = root
        .join("firmware/grblhal-sim/build/grblHAL_sim")
        .is_file();
    if built && std::env::var_os("MACHSIM_SHOTS_STAND_IN").is_none() {
        return Vec::new();
    }
    let stand_in = root.join("tests/stand-in/grblhal_stand_in.py");
    vec!["--firmware".to_owned(), stand_in.display().to_string()]
}

/// Starts `machsim-server` as the sender source with `server_args`, runs `script` with the address it prints, and takes the
/// picture with `app_args`. Returns the picture's path.
fn shoot_sender(
    name: &str,
    server_args: &[&str],
    script: Option<SenderScript>,
    app_args: &[&str],
) -> std::path::PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let (socket, picture) = (dir.join("s.sock"), dir.join("out.png"));
    let mut server = crate::reap::Reaped(
        Command::new(root.join("target/debug/machsim-server"))
            .current_dir(&root)
            .arg("--live")
            .args(if server_args.contains(&"--config") {
                Vec::new()
            } else {
                vec!["--config", "config"]
            })
            // A laser run names its machine itself (a flag or its job); the others run on the probe router.
            .args(
                if server_args
                    .iter()
                    .any(|arg| *arg == "--machine" || *arg == "--job")
                {
                    Vec::new()
                } else {
                    vec!["--machine", "probe-router"]
                },
            )
            .args(server_args)
            .args(stand_in_when_no_firmware(&root))
            // The stand-in homes in real time, as the simulator does: a picture can show a cycle under way (issue 90).
            .env("STAND_IN_PACE_HOMING", "1")
            .arg("--socket")
            .arg(&socket)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("build machsim-server first: cargo build -p machsim-server"),
    );
    let mut line = String::new();
    // The reader lives to the end of the function: a server that prints another line (`pty <path>`) after the first one
    // must find its stdout open, not a pipe whose reader the test had dropped.
    let mut server_out = std::io::BufReader::new(server.0.stdout.take().unwrap());
    std::io::BufRead::read_line(&mut server_out, &mut line).unwrap();
    let address = line.trim().strip_prefix("tcp ").expect(&line).to_owned();
    // The server prints its sender port before it listens on its socket; an app started in between finds no server
    // (seen on the CI runner with three tests at a time).
    let end = Instant::now() + Duration::from_secs(20);
    while !socket.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        socket.exists(),
        "the server never listened on {}",
        socket.display()
    );
    let sender = script.map(|script| std::thread::spawn(move || script(address)));
    let mut app = crate::reap::Reaped(
        Command::new(env!("CARGO_BIN_EXE_machsim-app"))
            .arg("--socket")
            .arg(&socket)
            .arg("--screenshot")
            .arg(&picture)
            .args(app_args)
            .spawn()
            .unwrap(),
    );
    let end = Instant::now() + Duration::from_secs(300);
    let status = loop {
        if let Some(status) = app.0.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            crate::reap::kill_tree(&mut app.0);
            break app.0.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    crate::reap::kill_tree(&mut server.0);
    drop((sender, server_out));
    assert!(status.success(), "{status}");
    keep(&picture, name);
    picture
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s2vw2_c24_the_connect_strip_waits_for_a_sender_with_its_address() {
    let picture = shoot_sender(
        "sender-waiting",
        &["--job", "probe-demo", "--tcp", "127.0.0.1:0", "--pty"],
        None,
        &["--screenshot-key", "g"],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s2vw2_c24_a_sender_that_runs_a_job_fills_the_received_log_and_moves_the_tool() {
    let script: SenderScript = Box::new(|address| {
        // The last line is refused (`G999`); the firmware goes on with what it has buffered.
        drip(
            &address,
            &[
                "G21",
                "G90",
                "G0 Z5",
                "G0 X20 Y20",
                "G1 Z-1 F600",
                "G1 X120 F600",
                "G1 Y70 F600",
                "G999",
            ],
            &[],
        );
    });
    let picture = shoot_sender(
        "sender-running",
        &[
            "--job",
            "probe-demo",
            "--speed",
            "1",
            "--tcp",
            "0.0.0.0:0",
            "--open-to-network",
        ],
        Some(script),
        &["--screenshot-key", "g", "--screenshot-job", "wait:9"],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

/// Spec anjs part A1, criterion 34: a sender jogs the Volksfräse away from its switches and sends `$H`; the picture shows the
/// Received log with `$H` and the firmware's answers, `Homed X Y Z` and the machine at 0, 0, 0.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs_c34_a_sender_that_homes_the_volksfraese_fills_the_received_log_and_shows_homed() {
    let script: SenderScript = Box::new(|address| {
        drip(
            &address,
            &["$J=G91 X20 Y20 Z-5 F3000", WAIT_IDLE, "$H"],
            &[],
        );
    });
    let picture = shoot_sender(
        "homing-vf1-homed",
        &VF1_SENDER,
        Some(script),
        &["--screenshot-key", "g", "--screenshot-job", "wait:16"],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

const VF1_SENDER: [&str; 6] = [
    "--machine",
    "db:unclephil-volksfraese-vf1",
    "--speed",
    "1",
    "--tcp",
    "127.0.0.1:0",
];

/// Spec anjs part A1, criterion 34: the Volksfräse at rest, with its three assumed switches beside the travel box.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs_c34_the_volksfraese_at_rest_shows_its_switches() {
    let picture = shoot_sender(
        "homing-vf1-rest",
        &VF1_SENDER,
        None,
        &["--screenshot-key", "g"],
    );
    // Issue 90: three tags told apart at the tool tip, none covering it.
    markers::assert_tags(&picture, &["X\u{2212}", "Y\u{2212}", "Z+"], &[]);
}

/// Criterion 34: Z is on its way up to its switch: the chip says `Homing Z · seek`.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs_c34_the_chip_names_the_seek_of_z_while_the_volksfraese_homes() {
    let script: SenderScript = Box::new(|address| {
        // `$25=60` makes the seek last a minute: the picture falls into it however long the app takes to start.
        drip(
            &address,
            &["$25=60", "$J=G91 X20 Y20 Z-60 F6000", WAIT_IDLE, "$H"],
            &[],
        );
    });
    let picture = shoot_sender(
        "homing-vf1-seek",
        &VF1_SENDER,
        Some(script),
        &["--screenshot-key", "g", "--screenshot-job", "wait:10"],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

/// The three home switches of `limits-router`.
const LIMITS_ROUTER_TAGS: [&str; 3] = ["X\u{2212}", "Y\u{2212}", "Z+"];

/// Issue 90: X and Y seek together and X reaches its switch first; it stays on it, lit, while Y seeks on (`$25=300` and
/// 600 mm to go make that two minutes in real time). The picture waits for that state in the stream, not for a time.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs_c34_homing_lights_the_x_switch_while_y_still_seeks() {
    let script: SenderScript = Box::new(|address| {
        drip(
            &address,
            &["$25=300", "$J=G91 X5 Y600 Z-5 F6000", WAIT_IDLE, "$H"],
            &[],
        );
    });
    let picture = shoot_sender(
        "homing-vf1-pressed",
        &VF1_SENDER,
        Some(script),
        &[
            "--screenshot-key",
            "g",
            "--screenshot-job",
            "wait-pressed:x-min@y",
        ],
    );
    markers::assert_tags(&picture, &LIMITS_ROUTER_TAGS, &["X\u{2212}"]);
}

/// Criterion 34: a move into the X switch with the hard limits on: `ALARM 1` under the chip, the switch lit.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs_c34_a_hard_limit_shows_the_alarm_and_the_pressed_switch() {
    let script: SenderScript = Box::new(|address| {
        drip(&address, &["$H", "G0 X-5"], &[]);
    });
    let mut args = vec![
        "--machine",
        "limits-router",
        "--speed",
        "1",
        "--tcp",
        "127.0.0.1:0",
    ];
    for setting in [
        "$21=1", "$22=9", "$23=3", "$24=100", "$25=1000", "$26=25", "$27=1", "$130=300",
        "$131=200", "$132=100",
    ] {
        args.extend(["--setup", setting]);
    }
    let picture = shoot_sender(
        "homing-hard-limit",
        &args,
        Some(script),
        &["--screenshot-key", "g", "--screenshot-job", "wait:40"],
    );
    markers::assert_tags(&picture, &LIMITS_ROUTER_TAGS, &["X\u{2212}"]);
}

/// Spec anjs part B: a recording of a run that stands behind its open door (the door fault of `door.toml`, cut where the machine
/// has stopped): the chip names the state, `Door`.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs_b_a_recorded_run_behind_its_open_door_shows_the_door_state() {
    let (pixels, channels, _) = shoot(
        "inputs-door",
        &["--events", "tests/fixtures/door-open.events.txt.gz"],
        &["--screenshot-key", "g"],
    );
    let first = &pixels[..channels];
    assert!(
        pixels.chunks(channels).any(|pixel| pixel != first),
        "a single colour"
    );
}

/// Spec anjs part B: a recording of a run that an e-stop at X 30 ended: `Alarm 10` in the chip and the alarm's line under it.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs_b_a_recorded_run_that_an_estop_ended_shows_the_alarm() {
    let (pixels, channels, _) = shoot(
        "inputs-estop",
        &["--events", "tests/fixtures/estop-alarm.events.txt.gz"],
        &["--screenshot-key", "g"],
    );
    let first = &pixels[..channels];
    assert!(
        pixels.chunks(channels).any(|pixel| pixel != first),
        "a single colour"
    );
}

/// Criterion 34 and Frage 8jfp: a machine without home switches has homing off; the firmware answers `$H` with `error:5`
/// and the app says that the machine has no home switches.
#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn anjs_c34_a_machine_without_switches_refuses_h_and_the_app_says_why() {
    let script: SenderScript = Box::new(|address| {
        drip(&address, &["G0 X20 Y20", WAIT_IDLE, "$H"], &[]);
    });
    let picture = shoot_sender(
        "homing-refused",
        &[
            "--machine",
            "hobby-router",
            "--speed",
            "1",
            "--tcp",
            "127.0.0.1:0",
        ],
        Some(script),
        &["--screenshot-key", "g", "--screenshot-job", "wait:8"],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s2vw2_c24_a_manual_tool_change_shows_the_hold_card_without_continue() {
    let script: SenderScript = Box::new(|address| {
        drip(&address, &["G21", "G90", "G0 Z5", "T2 M6"], &[]);
    });
    let picture = shoot_sender(
        "sender-hold",
        &["--job", "probe-demo", "--speed", "1"],
        Some(script),
        &["--screenshot-key", "g", "--screenshot-job", "wait-hold"],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s2vw2_c24_the_controller_is_off_after_stop() {
    let script: SenderScript = Box::new(|address| {
        drip(&address, &["G21", "G90", "G0 Z5", "G0 X30 Y30"], &[]);
    });
    let picture = shoot_sender(
        "sender-off",
        &["--job", "probe-demo"],
        Some(script),
        &[
            "--screenshot-key",
            "g",
            "--screenshot-job",
            "wait:2",
            "--screenshot-job",
            "stop",
        ],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

// ---- the start screen (spec s9ke part B criterion 36, spec 2vw2 part B, spec 95sn part C) -----------------------------------

/// Runs `machsim-app --serve` (an idle server of its own, on the stand-in when the grblHAL simulator is not built) with the
/// start-screen `steps`, a recent file in a scratch `XDG_STATE_HOME`, and returns the picture. The steps are what a person does.
fn shoot_start(name: &str, steps: &[&str], recent: Option<&str>) -> std::path::PathBuf {
    shoot_start_with(name, steps, recent, &[])
}

/// [`shoot_start`] with more flags for the server the app starts (a copy of `config/`, for instance).
fn shoot_start_with(
    name: &str,
    steps: &[&str],
    recent: Option<&str>,
    server_flags: &[&str],
) -> std::path::PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(dir.join("state/machsim")).unwrap();
    if let Some(text) = recent {
        std::fs::write(dir.join("state/machsim/recent.toml"), text).unwrap();
    }
    let picture = dir.join("out.png");
    let mut command = Command::new(env!("CARGO_BIN_EXE_machsim-app"));
    command
        .current_dir(&root)
        .env("XDG_STATE_HOME", dir.join("state"))
        .arg("--serve")
        .arg("--server-bin")
        .arg(root.join("target/debug/machsim-server"))
        .arg("--screenshot-start")
        .arg(&picture);
    for step in steps {
        command.arg("--start-step").arg(step);
    }
    command
        .arg("--")
        .args(server_flags)
        .args(stand_in_when_no_firmware(&root));
    let mut app = crate::reap::Reaped(command.spawn().unwrap());
    let end = Instant::now() + Duration::from_secs(300);
    let status = loop {
        if let Some(status) = app.0.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            crate::reap::kill_tree(&mut app.0);
            break app.0.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    assert!(status.success(), "{status}");
    keep(&picture, name);
    assert!(
        picture.metadata().unwrap().len() > 1000,
        "{name}: an empty picture"
    );
    picture
}

const RECENT: &str = "[[setup]]\nmachine = \"probe-router\"\ncontroller = \"grblhal\"\nprogram = \"plate-at-job.nc\"\njob = \"probe-demo\"\npace = \"real_time\"\nat = 1765814400\n\n[[setup]]\nmachine = \"atc-router\"\nrecording = \"3axis-lines.events.txt.gz\"\npace = \"real_time\"\nat = 1765720000\n";

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c36_the_start_screen_with_the_catalog_filtered_to_cnc_and_a_catalog_machine_chosen() {
    shoot_start(
        "start-cnc",
        &[
            "kind:cnc",
            "machine:db:sienci-longmill-mk2-30x30",
            "file:plate-at-job.nc",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c36_the_picker_with_a_search_typed_and_the_laser_entries_disabled() {
    shoot_start("start-search", &["search:sienci", "kind:cnc"], None);
    shoot_start(
        "start-laser",
        &["kind:laser", "machine:db:creality-falcon2-22w"],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c36_a_recent_setup_fills_the_form_of_a_config_machine_with_its_job() {
    shoot_start("start-recent", &["wait:1"], Some(RECENT));
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s2vw2_c28_nothing_a_sender_connects_shows_the_address_fields_and_the_network_warning() {
    shoot_start(
        "start-sender",
        &[
            "machine:probe-router",
            "controller:grblhal",
            "sender",
            "tcp:0.0.0.0:5000",
            "pty",
            "network",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s2vw2_c29_open_in_sender_mode_shows_the_connect_strip_waiting_for_a_sender() {
    shoot_start(
        "start-sender-open",
        &[
            "machine:probe-router",
            "controller:grblhal",
            "sender",
            "open",
            "wait-run",
            "wait:3",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c33_open_with_a_program_starts_the_run() {
    shoot_start(
        "start-program",
        &[
            "machine:probe-router",
            "controller:grblhal",
            "file:plate-at-job.nc",
            "open",
            "wait-run",
            "start",
            "wait:5",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c33_an_open_the_server_refuses_shows_its_text_above_the_button() {
    shoot_start(
        "start-refused",
        &[
            "machine:hobby-router",
            "controller:grblhal",
            "path:/nonexistent/x.nc",
            "open",
            "wait-refusal",
        ],
        None,
    );
}

// ---- switching the setup later (spec s9ke part C) -----------------------------------------------------------------------------

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c37_the_start_screen_opened_over_a_run_has_its_setup_chosen() {
    shoot_start(
        "switch-reopen",
        &[
            "machine:hobby-router",
            "controller:grblhal",
            "file:plate-at-job.nc",
            "open",
            "wait-run",
            "wait-live:setup",
            "reopen",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c41_a_run_that_is_held_shows_its_setup_in_the_chip_and_refuses_the_screen() {
    shoot_start(
        "switch-held",
        &[
            "machine:hobby-router",
            "controller:grblhal",
            "file:m0-change.nc",
            "open",
            "wait-run",
            "start",
            "wait-live:held",
            "reopen",
            "hint:chip",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c39_a_recorded_cnc_run_is_switched_to_a_laser_in_sender_mode() {
    shoot_start(
        "switch-sender",
        &[
            "machine:atc-router",
            "controller:recording",
            "file:3axis-lines.events.txt.gz",
            "open",
            "wait-run",
            "reopen",
            "machine:diode-laser-10w",
            "controller:grblhal",
            "sender",
            "open",
            "wait-run",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c39_an_unsaved_tool_library_asks_discard_changes_before_the_switch() {
    shoot_start(
        "switch-discard",
        &[
            "machine:hobby-router",
            "controller:grblhal",
            "file:plate-at-job.nc",
            "library:hobby-tools",
            "open",
            "wait-run",
            "wait-live:setup",
            "tools-select:1",
            "tools-type:diameter=4",
            "wait-tools",
            "reopen",
            "machine:atc-router",
            "open",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn s9ke_c37_the_chip_of_a_sender_run_with_the_volksfraese_names_machine_controller_and_address() {
    shoot_start(
        "switch-vf1-sender",
        &[
            "machine:volksfraese-vf1",
            "controller:grblhal",
            "sender",
            "open",
            "wait-run",
        ],
        None,
    );
}

// ---- the laser (spec qrdr part B) ---------------------------------------------------------------------------------------------

/// The server arguments of the laser fixture run: its recording on the demo job.
const LASER_RUN: [&str; 6] = [
    "--events",
    "tests/fixtures/laser-square.events.txt.gz",
    "--config",
    "config",
    "--job",
    "laser-demo",
];

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_b_the_start_screen_with_a_catalog_laser_chosen_and_enabled() {
    shoot_start(
        "laser-start",
        &[
            "kind:laser",
            "machine:db:creality-falcon2-40w",
            "controller:grblhal",
            "file:laser-square.nc",
        ],
        None,
    );
}

/// A picture of the laser run at `at` seconds; the beam's colour (the `BEAM` token) is on screen when `lit`, and not when not.
fn shoot_laser(name: &str, at: &str, lit: bool) {
    let (pixels, channels, picture) = shoot(name, &LASER_RUN, &["--screenshot-at", at]);
    // The beam and its glow are the token colour (1.0, 0.23, 0.19): red clearly above green and blue.
    let beam = pixels
        .chunks(channels)
        .filter(|p| p[0] > 200 && p[1] < 120 && p[2] < 110)
        .count();
    if lit {
        assert!(beam >= 20, "{name}: {beam} beam-coloured pixels");
    } else {
        assert!(
            beam < 20,
            "{name}: {beam} beam-coloured pixels while the beam is off"
        );
    }
    println!("picture: {}", picture.display());
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_b_a_laser_run_shows_the_beam_of_m4_s500_at_its_plateau() {
    // 8 s: the `M4 S500` square at its plateau, S500 of 1000.
    shoot_laser("laser-beam-m4", "8", true);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_b_a_laser_run_shows_the_beam_of_m3_s500_on_the_diagonal() {
    // 33 s: the `M3 S500` diagonal, 50 percent.
    shoot_laser("laser-beam-m3-s500", "33", true);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_b_a_laser_run_shows_the_beam_of_m3_s1000_at_full_power() {
    // 43 s: the `M3 S1000` line, 100 percent.
    shoot_laser("laser-beam-s1000", "43", true);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_b_a_laser_run_draws_no_beam_while_the_head_travels() {
    // 27 s: the `G0` between the square and the diagonal, `Q 0.000`.
    shoot_laser("laser-travel", "27", false);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_b_a_cnc_program_on_a_laser_gives_the_two_warnings() {
    // 8 s: after the `T2 M6` (5.8 s) and the first Z step (6.8 s); the Job tab lists the warnings.
    let picture = shoot(
        "laser-warnings",
        &[
            "--events",
            "tests/fixtures/laser-cnc-program.events.txt.gz",
            "--config",
            "config",
            "--job",
            "laser-demo",
        ],
        &["--screenshot-at", "8"],
    )
    .2;
    println!("picture: {}", picture.display());
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_b_a_sender_on_a_laser_fills_the_received_log_with_the_s_values() {
    let script: SenderScript = Box::new(|address| {
        drip(
            &address,
            &[
                "G21",
                "G90",
                "M8",
                "M4 S500",
                "G0 X20 Y20",
                "G1 X120 F600",
                "M3 S250",
                "G1 Y80",
            ],
            &[],
        );
    });
    let picture = shoot_sender(
        "laser-sender",
        &[
            "--job",
            "laser-demo",
            "--speed",
            "1",
            "--tcp",
            "127.0.0.1:0",
        ],
        Some(script),
        &["--screenshot-key", "g", "--screenshot-job", "wait:14"],
    );
    assert!(picture.metadata().unwrap().len() > 1000);
}

// ---- the dose map and the framing view (spec qrdr parts C and D) ---------------------------------------------------------------

/// The server arguments of a laser recording on a small sheet, so that the marks are large enough to count.
fn dose_run<'a>(events: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "--events",
        events,
        "--config",
        "config",
        "--job",
        "laser-demo",
        "--stock",
        "0,0,120,90,3",
    ];
    args.extend(extra);
    args
}

/// How many pixels are within `tolerance` of `colour` in every channel.
fn count_near(pixels: &[u8], channels: usize, colour: [u8; 3], tolerance: u8) -> usize {
    pixels
        .chunks(channels)
        .filter(|p| (0..3).all(|c| p[c].abs_diff(colour[c]) <= tolerance))
        .count()
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_c_the_engraved_raster_and_the_cut_circle_show_on_the_plywood() {
    let (pixels, channels, picture) = shoot(
        "dose-plywood",
        &dose_run("tests/fixtures/laser-engrave-cut.events.txt.gz", &[]),
        &["--screenshot-key", "t"],
    );
    // The sheet's own colour (#d9b98c) is most of the sheet; the cut's outline is the `CUT` token (#FFD166) or the dark bed.
    assert!(
        count_near(&pixels, channels, [0xd9, 0xb9, 0x8c], 12) >= 20_000,
        "the plywood is drawn"
    );
    println!("picture: {}", picture.display());
    keep(&picture, "qrdr-c-plywood-engraved-and-cut");
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_c_the_same_program_on_acrylic_darkens_differently() {
    let (pixels, channels, picture) = shoot(
        "dose-acrylic",
        &dose_run(
            "tests/fixtures/laser-engrave-cut.events.txt.gz",
            &["--material", "acrylic-3mm"],
        ),
        &["--screenshot-key", "t"],
    );
    // The opaque black acrylic (#202020) is the sheet; the marked raster is pale (#e8e8e8), which plywood never shows.
    assert!(
        count_near(&pixels, channels, [0x20, 0x20, 0x20], 12) >= 5_000,
        "the black acrylic is drawn"
    );
    assert!(
        count_near(&pixels, channels, [0xd9, 0xb9, 0x8c], 12) < 2_000,
        "no plywood colour on the acrylic"
    );
    keep(&picture, "qrdr-c-acrylic-engraved-and-cut");
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_d_the_frame_toggle_draws_the_travel_and_the_marked_box() {
    let (pixels, channels, picture) = shoot(
        "dose-frame",
        &[
            "--events",
            "tests/fixtures/laser-frame.events.txt.gz",
            "--config",
            "config",
            "--job",
            "laser-demo",
        ],
        &["--screenshot-job", "frame"],
    );
    // The `TRAVEL` token (#9BE564) is the box and the dashed travel; the `MARKED` token (#B88CFF) the box of the raster.
    assert!(
        count_near(&pixels, channels, [0x9b, 0xe5, 0x64], 40) >= 150,
        "the travel box"
    );
    assert!(
        count_near(&pixels, channels, [0xb8, 0x8c, 0xff], 40) >= 20,
        "the marked box"
    );
    keep(&picture, "qrdr-d-frame-boxes");
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn qrdr_d_the_three_warnings_are_listed_in_the_job_tab() {
    for (name, events) in [
        ("beam-on-still", "tests/fixtures/laser-still.events.txt.gz"),
        (
            "beam-outside-sheet",
            "tests/fixtures/laser-outside.events.txt.gz",
        ),
        (
            "cut-without-air",
            "tests/fixtures/laser-line-2pass.events.txt.gz",
        ),
    ] {
        let (_, _, picture) = shoot(
            &format!("dose-warning-{name}"),
            &[
                "--events",
                events,
                "--config",
                "config",
                "--job",
                "laser-demo",
            ],
            // The default window: the warnings must show without scrolling the Job tab.
            &[],
        );
        keep(&picture, &format!("qrdr-d-warning-{name}"));
    }
}

// ---- the current machine database on the start screen (spec mr92 part A) ---------------------------------------------------

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn mr92_a_the_start_screen_with_the_volksfraese_vf1_chosen() {
    shoot_start(
        "mr92-start-vf1",
        &[
            "search:volks",
            "machine:db:unclephil-volksfraese-vf1",
            "controller:grblhal",
            "file:grblhal-3axis.nc",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn mr92_a_a_placeholder_row_is_disabled_and_says_why() {
    shoot_start(
        "mr92-start-placeholder",
        &["search:sculpfun", "hint:db:sculpfun-s30"],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn mr92_a_an_entry_with_variants_offers_a_selector_per_axis() {
    shoot_start(
        "mr92-start-variants",
        &[
            "search:ortur",
            "machine:db:ortur-laser-master-3",
            "variant:module:lr4-1a",
            "variant:extension:y-850",
            "controller:grblhal",
            "file:laser-square.nc",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn mr92_a_a_combination_without_a_work_area_disables_open() {
    shoot_start(
        "mr92-start-no-area",
        &[
            "search:ortur",
            "machine:db:ortur-laser-master-3",
            "variant:module:lu3-20a",
            "variant:extension:y-850",
            "controller:grblhal",
            "file:laser-square.nc",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn mr92_a_a_controller_without_a_simulator_runs_on_grblhal_and_says_so() {
    shoot_start(
        "mr92-start-stand-in",
        &[
            "search:onefinity",
            "machine:db:onefinity-elite-foreman",
            "controller:grblhal",
            "file:grblhal-3axis.nc",
        ],
        None,
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn mr92_a_the_volksfraese_runs_a_program_after_open() {
    shoot_start(
        "mr92-vf1-running",
        &[
            "machine:db:unclephil-volksfraese-vf1",
            "controller:grblhal",
            "file:grblhal-3axis.nc",
            "open",
            "wait-run",
            "start",
            "wait:5",
        ],
        None,
    );
}
