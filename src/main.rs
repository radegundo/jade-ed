use bevy::prelude::*;
use bevy::window::{PresentMode, WindowResolution};
mod editor;
mod encounter;
mod height_handles;
mod lighting;
mod map;
mod map_gizmos;
mod map_handles;
mod map_preview;
mod mode;
mod picking;
mod save;
mod scene;
mod stairs;
mod surface;
mod textures;
mod tools;
mod ui;
mod viewport;
mod warmup;

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(bevy::render::RenderPlugin {
                    // Compile before presenting the first frame, not after acquiring an unused image.
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Jade-ed · Sector Editor".to_string(),
                        resolution: WindowResolution::new(1920, 1080),
                        present_mode: PresentMode::AutoVsync,
                        visible: false,
                        ..default()
                    }),
                    ..default()
                }),
        )
        .add_plugins(surface::install)
        .add_plugins(warmup::install)
        .add_plugins(editor::EditorPlugin)
        .run();
}
