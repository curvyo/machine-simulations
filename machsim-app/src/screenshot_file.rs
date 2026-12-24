//! Asks the renderer for the picture, waits for the file and writes the switch tags beside it.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::screenshot::ScreenshotJob;

/// Frames to wait for the file after asking for the picture.
const WRITE_FRAMES: u32 = 600;

/// Writes the switch tags the latest frame drew to `<picture stem>.markers.txt`; nothing for a machine without switches.
pub(crate) fn write_markers(ctx: &bevy_egui::egui::Context, picture: &std::path::Path) {
    let shown = ctx.data(|data| {
        data.get_temp::<crate::ui::switch_dump::Shown>(crate::ui::switch_dump::shown_id())
    });
    if let Some(shown) = shown {
        let path = picture.with_extension("markers.txt");
        if let Err(error) = std::fs::write(&path, shown.text()) {
            eprintln!("machsim-app: {}: {error}", path.display());
        }
    }
}

/// Asks for the picture once, then ends the app with success when the file is written.
pub(crate) fn picture(
    job: &mut ScreenshotJob,
    commands: &mut Commands,
    exit: &mut MessageWriter<AppExit>,
) {
    match job.requested {
        None => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(job.path.clone()));
            job.requested = Some(0);
        }
        Some(waited) => {
            if job.path.metadata().is_ok_and(|meta| meta.len() > 0) {
                exit.write(AppExit::Success);
            } else if waited > WRITE_FRAMES {
                eprintln!(
                    "machsim-app: the screenshot {} was not written",
                    job.path.display()
                );
                exit.write(AppExit::error());
            } else {
                job.requested = Some(waited + 1);
            }
        }
    }
}
