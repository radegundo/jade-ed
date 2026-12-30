use bevy::prelude::*;

pub fn install(app: &mut App) {
    use bevy::render::{Render, RenderApp, RenderSystems};
    app.add_systems(Last, show_editor);
    app.sub_app_mut(RenderApp).add_systems(
        Render,
        clear_during_warmup
            .after(RenderSystems::PrepareViews)
            .before(RenderSystems::Render),
    );
}

/// A camera can request presentation before its output pipeline is compiled.
/// Clear acquired images until the pipeline queue has settled across both
/// the extraction and render frames. This avoids presenting undefined images.
fn clear_during_warmup(
    windows: Res<bevy::render::view::window::ExtractedWindows>,
    device: Res<bevy::render::renderer::RenderDevice>,
    queue: Res<bevy::render::renderer::RenderQueue>,
    pipelines: Res<bevy::render::render_resource::PipelineCache>,
    mut settled: Local<u8>,
) {
    use bevy::render::render_resource::{
        LoadOp, Operations, RenderPassColorAttachment, RenderPassDescriptor, StoreOp,
    };
    if *settled >= 2 {
        return;
    }
    let Some(view) = windows
        .primary
        .and_then(|id| windows.get(&id))
        .and_then(|w| w.swap_chain_texture_view.as_ref())
    else {
        return;
    };
    let mut encoder = device.create_command_encoder(&default());
    drop(encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("Jade-ed startup clear"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view,
            resolve_target: None,
            depth_slice: None,
            ops: Operations {
                load: LoadOp::Clear(default()),
                store: StoreOp::Store,
            },
        })],
        ..default()
    }));
    queue.submit([encoder.finish()]);
    if pipelines.pipelines().next().is_some() && pipelines.waiting_pipelines().next().is_none() {
        *settled += 1;
    } else {
        *settled = 0;
    }
}

/// The starter room and the editor panels are extracted independently of the
/// grid. Don't map the window while the grid is still the only thing to draw.
/// Missing practice textures must never lock the user out of their editor.
#[derive(Default)]
struct Opening {
    ready_frames: u8,
    shown: bool,
}

impl Opening {
    fn reveal(&mut self, ready: bool, elapsed: f32) -> bool {
        if self.shown {
            return false;
        }
        // Allow both the upload and the following pipelined frame to finish.
        self.ready_frames = if ready { self.ready_frames + 1 } else { 0 };
        self.shown = self.ready_frames >= 3 || elapsed >= 8.0;
        self.shown
    }
}

fn show_editor(
    mut opening: Local<Opening>,
    assets: Res<crate::map::MapAssets>,
    server: Res<AssetServer>,
    time: Res<Time<Real>>,
    mut window: Single<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    if opening.shown {
        return;
    }
    let ready = [&assets.wall, &assets.floor].into_iter().all(|tex| {
        matches!(
            server.load_state(tex.id()),
            bevy::asset::LoadState::Loaded | bevy::asset::LoadState::Failed(_)
        )
    });
    if opening.reveal(ready, time.elapsed_secs()) {
        window.visible = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_show_waits_for_a_complete_pipeline_then_releases_control() {
        let mut opening = Opening::default();
        for ready in [false, true, true, false, true, true] {
            assert!(!opening.reveal(ready, 0.1));
        }
        assert!(opening.reveal(true, 0.2));
        assert!(!opening.reveal(true, 9.0));
    }

    #[test]
    fn stuck_starter_load_cannot_hide_editor_indefinitely() {
        let mut opening = Opening::default();
        assert!(!opening.reveal(false, 7.9));
        assert!(opening.reveal(false, 8.0));
        assert!(!opening.reveal(false, 9.0));
    }
}
