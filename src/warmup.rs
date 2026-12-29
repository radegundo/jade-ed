use bevy::prelude::*;

pub fn install(app: &mut App) {
    use bevy::render::{Render, RenderApp, RenderSystems};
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
