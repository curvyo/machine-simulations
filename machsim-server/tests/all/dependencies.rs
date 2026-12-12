//! Criterion 14: neither the core nor the server depends on Bevy, egui or a windowing crate.

use std::process::Command;

#[test]
fn c14_core_and_server_have_no_ui_dependency() {
    for package in ["machsim-core", "machsim-server"] {
        let output = Command::new(env!("CARGO"))
            .args([
                "tree",
                "--offline",
                "--locked",
                "--prefix",
                "none",
                "--edges",
                "normal,build",
                "-p",
                package,
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree = String::from_utf8(output.stdout).unwrap();
        assert!(
            tree.contains("serde"),
            "the tree walk found nothing: {tree}"
        );
        for banned in [
            "bevy", "egui", "winit", "wgpu", "eframe", "glutin", "sdl2", "x11", "wayland",
        ] {
            let found: Vec<&str> = tree
                .lines()
                .filter(|line| line.starts_with(banned))
                .collect();
            assert!(found.is_empty(), "{package} depends on {found:?}");
        }
    }
}
