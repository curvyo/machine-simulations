//! Spec s9ke part A, the UI half: the keys, the buttons' effect on the host, and the cards and the drawer in a headless
//! egui window at 1280 x 800 (nothing clipped, nothing overlapping).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::KeyCode;
use bevy_egui::egui::{self, Pos2, RawInput, Rect, Shape, vec2};
use machsim_app::controls::{Intent, Intents, key_intent};
use machsim_app::model::{Connection, Sim};
use machsim_app::net::NetConfig;
use machsim_app::server_host::{Host, Spec};
use machsim_app::server_plugin::{LinkTarget, LogDrawer, OWNED_RETRY, ServerHost, ServerPlugin};
use machsim_app::server_state::{Card, ServerNote};
use machsim_app::ui::{server, theme};

use crate::support::Harness;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("s9ui-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn host_with(dir: &Path, body: &str) -> Host {
    let bin = dir.join("fake-server");
    std::fs::write(&bin, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    Host::new(Spec {
        bin,
        flags: Vec::new(),
        dir: dir.join("app"),
        log_dir: dir.join("logs"),
        ready_within: Duration::from_secs(15),
    })
}

#[test]
fn the_keys_are_shift_l_for_the_log_and_enter_for_the_primary_button_and_l_stays_the_tools_tab() {
    assert_eq!(key_intent(KeyCode::KeyL, true), Some(Intent::ToggleLog));
    assert_eq!(key_intent(KeyCode::KeyL, false), Some(Intent::ToggleTools));
    assert_eq!(
        key_intent(KeyCode::Enter, false),
        Some(Intent::ServerPrimary)
    );
}

#[test]
fn start_server_starts_the_host_and_points_the_link_at_its_socket_and_the_log_key_toggles_the_drawer()
 {
    let dir = scratch("start");
    let host = host_with(&dir, "cat > /dev/null");
    let socket = host.socket();
    let shared = Arc::new(Mutex::new(host));
    let target = Arc::new(Mutex::new(NetConfig {
        socket: PathBuf::from("/run/u/machsim.sock"),
        retry: Duration::from_secs(1),
    }));
    let mut h = Harness::new();
    h.app
        .add_plugins(ServerPlugin)
        .insert_resource(ServerHost(Arc::clone(&shared)))
        .insert_resource(LinkTarget(Arc::clone(&target)));
    h.app.update();
    assert_eq!(h.sim().server, ServerNote::NotStarted);
    assert!(!h.app.world().resource::<LogDrawer>().shown);

    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ToggleLog);
    h.app.update();
    assert!(
        h.app.world().resource::<LogDrawer>().shown,
        "Shift+L shows the drawer"
    );

    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ServerPrimary);
    h.app.update();
    assert_eq!(h.sim().server, ServerNote::Starting);
    assert_eq!(h.sim().socket, socket);
    let config = target.lock().unwrap().clone();
    assert_eq!((config.socket, config.retry), (socket, OWNED_RETRY));

    h.event(machsim_app::net::NetEvent::Connected);
    h.app.update();
    assert_eq!(h.sim().server, ServerNote::Running);
    shared.lock().unwrap().shutdown();
}

#[test]
fn restart_on_the_stopped_card_starts_the_child_again() {
    let dir = scratch("restart");
    let mut host = host_with(&dir, "exit 3");
    host.start();
    let shared = Arc::new(Mutex::new(host));
    let target = Arc::new(Mutex::new(NetConfig {
        socket: PathBuf::from("/x"),
        retry: Duration::from_secs(1),
    }));
    let mut h = Harness::new();
    h.app
        .add_plugins(ServerPlugin)
        .insert_resource(ServerHost(Arc::clone(&shared)))
        .insert_resource(LinkTarget(target));
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while !matches!(h.sim().server, ServerNote::Stopped { .. }) {
        assert!(std::time::Instant::now() < end, "never stopped");
        h.app.update();
        std::thread::sleep(Duration::from_millis(20));
    }
    let first = shared.lock().unwrap().log_path.clone();
    h.app
        .world_mut()
        .resource_mut::<Intents>()
        .0
        .push(Intent::ServerPrimary);
    h.app.update();
    assert_ne!(
        shared.lock().unwrap().log_path,
        first,
        "a new log file: a new child"
    );
    shared.lock().unwrap().shutdown();
}

// ---- the layout -----------------------------------------------------------------------------------------------------------

struct Text {
    words: String,
    rect: Rect,
    clip: Rect,
    elided: bool,
}

fn texts(output: &egui::FullOutput) -> Vec<Text> {
    fn walk(shape: &Shape, clip: Rect, out: &mut Vec<Text>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, clip, out)),
            Shape::Text(text) => out.push(Text {
                words: text.galley.text().to_owned(),
                rect: text.galley.rect.translate(text.pos.to_vec2()),
                clip,
                elided: text.galley.elided,
            }),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out
}

/// Draws the cards and the drawer for four frames; the texts of the last and what is left for the view.
fn draw(
    sim: &Sim,
    host: Option<&Host>,
    drawer: bool,
    size: (f32, f32),
) -> (Vec<Text>, Rect, Vec<Intent>) {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut out = (Vec::new(), Rect::NOTHING, Vec::new());
    for frame in 0..4 {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1))),
            ..RawInput::default()
        };
        input.time = Some(f64::from(frame) * 0.1);
        let mut asked = Vec::new();
        let mut free = Rect::NOTHING;
        let output = ctx.run_ui(input, |ui| {
            let area = Rect::from_min_max(
                Pos2::new(300.0, 0.0),
                Pos2::new(size.0 - 220.0, size.1 - 40.0),
            );
            free = server::show(ui.ctx(), sim, host, drawer, area, &mut |intent| {
                asked.push(intent);
            });
        });
        out = (texts(&output), free, asked);
        output.drop_without_applying_deltas();
    }
    out
}

fn assert_fits(name: &str, texts: &[Text], size: (f32, f32)) {
    let window = Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1));
    let shown: Vec<&Text> = texts
        .iter()
        .filter(|t| !t.words.trim().is_empty())
        .collect();
    for text in &shown {
        assert!(!text.elided, "{name}: elided {:?}", text.words);
        let visible = text.clip.intersect(text.rect).is_positive();
        assert!(
            !visible
                || text.clip.expand(0.6).contains_rect(text.rect)
                || text.words.starts_with("line "),
            "{name}: cut {:?} {:?} in {:?}",
            text.words,
            text.rect,
            text.clip
        );
        assert!(
            window.expand(0.6).contains_rect(text.rect) || !visible,
            "{name}: outside {:?}",
            text.words
        );
    }
    // What the eye sees of a text is its rectangle cut by its clip: lines scrolled out of the drawer are not seen.
    let seen = |text: &Text| text.rect.intersect(text.clip).shrink(1.0);
    for (index, a) in shown.iter().enumerate() {
        for b in &shown[index + 1..] {
            assert!(
                !seen(a).intersect(seen(b)).is_positive(),
                "{name}: {:?} {:?} overlaps {:?} {:?} (clips {:?}, {:?})",
                a.words,
                seen(a),
                b.words,
                seen(b),
                a.clip,
                b.clip
            );
        }
    }
}

fn words(texts: &[Text]) -> Vec<&str> {
    texts.iter().map(|t| t.words.as_str()).collect()
}

#[test]
fn the_no_server_card_names_the_socket_and_offers_start_server_only_when_the_app_may_start_one() {
    let mut sim = Sim::new(PathBuf::from("/run/user/1000/machsim.sock"));
    sim.server = ServerNote::NotStarted;
    let (shown, _, _) = draw(&sim, None, false, (1280.0, 800.0));
    let all = words(&shown);
    assert!(
        all.iter().any(|w| w.eq_ignore_ascii_case("no server")),
        "{all:?}"
    );
    assert!(
        all.contains(&"No server at /run/user/1000/machsim.sock"),
        "{all:?}"
    );
    assert!(
        all.contains(&"Start server") && all.contains(&"Enter"),
        "{all:?}"
    );
    assert_fits("no server", &shown, (1280.0, 800.0));

    sim.server = ServerNote::Outside;
    let (shown, _, _) = draw(&sim, None, false, (1280.0, 800.0));
    assert!(
        !words(&shown).contains(&"Start server"),
        "--socket: no button"
    );
}

#[test]
fn the_stopped_card_has_the_exit_the_last_line_and_both_buttons_and_the_drawer_the_path_and_the_lines()
 {
    let dir = scratch("cards");
    let mut host = host_with(&dir, "exit 1");
    host.start();
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while !matches!(host.note, ServerNote::Stopped { .. }) {
        assert!(std::time::Instant::now() < end);
        host.poll(false);
        std::thread::sleep(Duration::from_millis(20));
    }
    for number in 1..=40 {
        host.tail.push(format!("line {number}"));
    }
    host.tail
        .push("machsim-server: firmware exited early (status 1)".to_owned());
    let mut sim = Sim::new(dir.join("s.sock"));
    sim.connection = Connection::Disconnected;
    sim.server = ServerNote::Stopped {
        how: "exit code 1".to_owned(),
        last_line: host.tail.last().map(str::to_owned),
    };
    let (shown, free, asked) = draw(&sim, Some(&host), true, (1280.0, 800.0));
    let all = words(&shown);
    for needed in [
        "Exit code 1",
        "Show log",
        "Restart server",
        "Shift+L",
        "Copy path",
    ] {
        assert!(all.contains(&needed), "{needed}: {all:?}");
    }
    assert!(
        all.iter()
            .any(|w| w.starts_with("machsim-server: firmware exited")),
        "{all:?}"
    );
    let path = host.log_path.as_ref().unwrap().display().to_string();
    assert!(
        all.iter().any(|w| path.ends_with(w) || *w == path),
        "the log path: {all:?}"
    );
    assert!(
        all.contains(&"line 40"),
        "the newest line is visible: {all:?}"
    );
    assert!(
        free.height() < 760.0 - 200.0,
        "the drawer takes room from the view: {free:?}"
    );
    assert!(asked.is_empty());
    assert_fits("stopped + drawer", &shown, (1280.0, 800.0));
}

#[test]
fn the_drawer_of_a_server_the_app_did_not_start_says_so_and_has_no_path() {
    let mut sim = Sim::new(PathBuf::from("/run/u/s.sock"));
    sim.connection = Connection::Connected;
    let (shown, _, _) = draw(&sim, None, true, (1280.0, 800.0));
    let all = words(&shown);
    assert!(all.contains(&server::OUTSIDE), "{all:?}");
    assert!(!all.contains(&"Copy path"));
}

#[test]
fn the_card_words_are_plain_values() {
    let card = Card::Stopped {
        how: "Signal 9".to_owned(),
        last_line: None,
    };
    let words = server::text(&card, Path::new("/s"));
    assert_eq!(words.buttons, ["Show log", "Restart server"]);
    assert_eq!(
        server::text(&Card::Starting, Path::new("/s")).buttons,
        Vec::<&str>::new()
    );
}
