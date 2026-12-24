//! Counts the frames the renderer ended with no pipeline still compiling, for the screenshot run to wait on.

use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};

/// How many rendered frames in a row ended with no render pipeline waiting for the GPU; the render thread counts, the
/// screenshot run reads.
#[derive(Resource, Clone, Default)]
pub struct RenderIdle(pub(crate) Option<std::sync::Arc<std::sync::atomic::AtomicU32>>);

impl RenderIdle {
    /// The renderer's idle frames; without a renderer (a headless app: `None`) there is no pipeline to wait for.
    pub(crate) fn frames(&self) -> u32 {
        self.0.as_ref().map_or(u32::MAX, |count| {
            count.load(std::sync::atomic::Ordering::Relaxed)
        })
    }

    pub(crate) fn restart(&self) {
        if let Some(count) = &self.0 {
            count.store(0, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Counts the idle frames of the renderer into [`RenderIdle`].
pub struct RenderIdlePlugin;

impl Plugin for RenderIdlePlugin {
    fn build(&self, app: &mut App) {
        let idle = RenderIdle(Some(std::sync::Arc::default()));
        app.insert_resource(idle.clone());
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(idle)
                .add_systems(Render, count_idle.in_set(RenderSystems::Cleanup));
        }
    }
}

/// After the pipeline queue of this frame was processed: no waiting pipeline means every mesh and gizmo that was
/// queued so far can be drawn.
fn count_idle(cache: Option<Res<PipelineCache>>, idle: Res<RenderIdle>) {
    let Some(cache) = cache else { return };
    if cache.waiting_pipelines().next().is_some() {
        idle.restart();
    } else if let Some(count) = &idle.0 {
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}
