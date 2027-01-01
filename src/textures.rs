//! Texture catalog + thumbnail infrastructure.
//!
//! Scans `assets/jade` and `assets/TEXTURES` for paintable textures, provides a single Repeat-sampler
//! loader for tiling, and manages a bounded LRU cache of egui thumbnails so the
//! texture browser can lazily preview thousands of textures without loading them
//! all into GPU memory at once.

use bevy::asset::AssetServer;
use bevy::image::{
    Image, ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy_egui::egui;
use std::collections::{HashMap, HashSet, VecDeque};

/// Folder (relative to the crate root) containing the texture pack.
pub const TEXTURES_DIR: &str = "assets/TEXTURES";

pub const ORIGINALS: &str = "Jade originals";

/// Upper bound on the number of thumbnails uploaded to egui at once.
const THUMB_CAP: usize = 256;

//------------------------------CATALOG-------------------------------

/// Directory scan result: category name -> sorted texture paths (assets-relative).
#[derive(Resource, Default)]
pub struct TextureCatalog {
    pub categories: Vec<String>,
    pub paths: Vec<Vec<String>>,
}

impl TextureCatalog {
    /// Paths for one category, or `None` if the category doesn't exist.
    pub fn category_paths(&self, category: &str) -> Option<&Vec<String>> {
        self.categories
            .iter()
            .position(|c| c == category)
            .map(|i| &self.paths[i])
    }
}

/// Keep the original materials first, then the legacy pack in alphabetical order.
fn scan_texture_catalog() -> TextureCatalog {
    const EXTS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];
    let mut catalog = TextureCatalog::default();
    let mut add_category = |label: String, folder: &str, extensions: &[&str]| {
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(format!("assets/{folder}")) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && let Some(ext) = path.extension().and_then(|e| e.to_str())
                    && extensions.iter().any(|e| ext.eq_ignore_ascii_case(e))
                    && let Some(name) = entry.file_name().to_str()
                {
                    files.push(format!("{folder}/{name}"));
                }
            }
        }
        files.sort();
        if !files.is_empty() {
            catalog.categories.push(label);
            catalog.paths.push(files);
        }
    };
    add_category(ORIGINALS.into(), "jade", &["png"]);
    if let Ok(entries) = std::fs::read_dir(TEXTURES_DIR) {
        let mut dirs: Vec<_> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        dirs.sort();
        for dir in dirs {
            let folder = format!("TEXTURES/{dir}");
            add_category(dir, &folder, &EXTS);
        }
    }
    catalog
}

//------------------------------LOADING-------------------------------

/// Load a texture with a Repeat sampler so it tiles in the 3D preview. This is
/// the single entry point for every texture the editor assigns, so the sampler
/// stays consistent (including after a save/load round trip).
pub fn load_repeat(server: &AssetServer, path: &str) -> Handle<Image> {
    let repeat = |s: &mut ImageLoaderSettings| {
        s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            ..default()
        });
    };
    server
        .load_builder()
        .with_settings(repeat)
        .load(path.to_string())
}

//------------------------------THUMBNAILS----------------------------

/// Bounded LRU cache of egui thumbnails keyed by texture path.
///
/// The UI asks for a texture via [`ThumbnailCache::ensure`] while rendering a
/// cell. The bevy handle is stored as soon as the path is requested so the asset
/// load isn't cancelled by the handle being dropped, and once the asset has
/// finished loading the (downscaled) pixels are uploaded straight into the egui
/// context so the image shows up in the same frame. Dropping a
/// [`egui::TextureHandle`] frees the egui texture, so evicting a stale entry
/// past the cap reclaims its VRAM. Must be called every frame that uses the
/// cache, and `end_frame` runs the eviction pass.
#[derive(Resource, Default)]
pub struct ThumbnailCache {
    entries: HashMap<String, ThumbEntry>,
    order: VecDeque<String>,
    used: HashSet<String>,
}

struct ThumbEntry {
    /// Bevy handle; kept alive so the load finishes. Dropped on eviction.
    handle: Handle<Image>,
    /// Managed texture IDs belong to one context, not a window. Re-upload
    /// if the UI host is ever replaced, even for the same Bevy image.
    texture: Option<(egui::Context, egui::TextureHandle)>,
}

impl ThumbnailCache {
    /// Get the egui texture id for `path`, uploading it first if the bevy asset
    /// has loaded. Returns `None` while the asset is still loading. Marks the
    /// path as used this frame so `end_frame` doesn't evict it.
    pub fn ensure(
        &mut self,
        ctx: &egui::Context,
        asset_server: &AssetServer,
        images: &Assets<Image>,
        path: &str,
    ) -> Option<egui::TextureId> {
        self.used.insert(path.to_string());
        if let Some(entry) = self.entries.get(path)
            && let Some((owner, texture)) = &entry.texture
            && owner == ctx
        {
            return Some(texture.id());
        }
        let handle = match self.entries.get(path) {
            Some(entry) => entry.handle.clone(),
            None => {
                let handle = load_repeat(asset_server, path);
                self.entries.insert(
                    path.to_string(),
                    ThumbEntry {
                        handle: handle.clone(),
                        texture: None,
                    },
                );
                self.order.push_back(path.to_string());
                handle
            }
        };
        let image = images.get(handle.id())?;
        let color = image_to_color_image(image)?;
        let uploaded = ctx.load_texture(path.to_string(), color, egui::TextureOptions::LINEAR);
        let id = uploaded.id();
        self.entries.get_mut(path)?.texture = Some((ctx.clone(), uploaded));
        Some(id)
    }

    /// Evict the oldest entries no longer visible this frame once the cap is
    /// exceeded. Call once per frame after the texture window has rendered.
    pub fn end_frame(&mut self) {
        while self.entries.len() > THUMB_CAP {
            let Some(evict) = self.order.iter().find(|p| !self.used.contains(*p)).cloned() else {
                break;
            };
            self.order.retain(|p| p != &evict);
            self.entries.remove(&evict);
        }
        self.used.clear();
    }
}

/// Convert a loaded bevy image into an egui color image, downscaled to at most
/// 256px so thumbnails stay cheap on GPU memory. Only the default decode format
/// (`Rgba8UnormSrgb`, straight alpha) is handled; anything else yields `None`.
fn image_to_color_image(image: &Image) -> Option<egui::ColorImage> {
    const MAX_DIM: usize = 256;
    let format = image.texture_descriptor.format;
    if format != TextureFormat::Rgba8UnormSrgb && format != TextureFormat::Rgba8Unorm {
        return None;
    }
    let (w, h) = (image.width() as usize, image.height() as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let data = image.data.as_ref()?;
    if data.len() < w * h * 4 {
        return None;
    }
    let (dw, dh) = if w.max(h) > MAX_DIM {
        let scale = MAX_DIM as f32 / w.max(h) as f32;
        (
            ((w as f32) * scale).round().max(1.0) as usize,
            ((h as f32) * scale).round().max(1.0) as usize,
        )
    } else {
        (w, h)
    };
    let mut pixels = Vec::with_capacity(dw * dh);
    for j in 0..dh {
        let sy = ((j as f32 * h as f32) / dh as f32).floor() as usize;
        let row = sy * w;
        for i in 0..dw {
            let sx = ((i as f32 * w as f32) / dw as f32).floor() as usize;
            let p = (row + sx) * 4;
            pixels.push(egui::Color32::from_rgba_unmultiplied(
                data[p],
                data[p + 1],
                data[p + 2],
                data[p + 3],
            ));
        }
    }
    Some(egui::ColorImage {
        size: [dw, dh],
        source_size: egui::vec2(dw as f32, dh as f32),
        pixels,
    })
}

//------------------------------PLUGIN-------------------------------

mod missing;
pub(crate) use missing::MissingPhotos;

pub struct TexturePlugin;

impl Plugin for TexturePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(scan_texture_catalog())
            .init_resource::<ThumbnailCache>()
            .init_resource::<MissingPhotos>()
            .add_systems(Update, missing::restore);
    }
}

//------------------------------TESTS-------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_scan_is_sorted_and_assets_relative() {
        let catalog = scan_texture_catalog();
        if catalog.categories.is_empty() {
            // No TEXTURES dir present in this checkout; nothing to verify.
            return;
        }
        assert_eq!(catalog.categories.len(), catalog.paths.len());
        for (cat, paths) in catalog.categories.iter().zip(catalog.paths.iter()) {
            assert!(!paths.is_empty(), "category {cat} is empty");
            assert!(
                paths.windows(2).all(|w| w[0] < w[1]),
                "category {cat} not sorted"
            );
            if cat == ORIGINALS {
                assert!(paths.iter().all(|p| p.starts_with("jade/") && p.to_ascii_lowercase().ends_with(".png")));
                continue;
            }
            for p in paths {
                assert!(
                    p.starts_with(&format!("TEXTURES/{cat}/")),
                    "path {p} not under its category"
                );
            }
        }
    }

    #[test]
    fn catalog_categories_are_sorted() {
        let catalog = scan_texture_catalog();
        assert!(
            catalog
                .categories
                .iter()
                .filter(|c| *c != ORIGINALS)
                .is_sorted_by(|a, b| a < b),
            "categories must be sorted"
        );
    }

    #[test]
    fn originals_lead_the_browser_without_hiding_legacy_materials() {
        let catalog = scan_texture_catalog();
        // A legacy-only fixture must remain usable without the original pack.
        let mut originals: Vec<_> = std::fs::read_dir("assets/jade")
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
            })
            .map(|path| {
                path.strip_prefix("assets")
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        originals.sort();
        if originals.is_empty() {
            assert!(catalog.category_paths(ORIGINALS).is_none());
        } else {
            assert_eq!(
                catalog.categories.first().map(String::as_str),
                Some(ORIGINALS)
            );
            assert_eq!(catalog.category_paths(ORIGINALS), Some(&originals));
        }
        if std::path::Path::new("assets/TEXTURES/BAMBOO/BAM70001.jpg").is_file() {
            assert!(
                catalog
                    .category_paths("BAMBOO")
                    .unwrap()
                    .iter()
                    .any(|p| p == "TEXTURES/BAMBOO/BAM70001.jpg")
            );
        }
    }

    #[test]
    fn switching_to_plan_uploads_each_thumbnail_to_the_visible_context() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>().clone();
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let mut cache = ThumbnailCache::default();
        let path = "texture.png";
        let view = egui::Context::default();
        let plan = egui::Context::default();
        // Force a real id collision: a texture with this number can exist in
        // the other context and still refer to the wrong artwork.
        let unrelated = plan.load_texture(
            "other",
            egui::ColorImage::filled([1, 1], egui::Color32::RED),
            egui::TextureOptions::LINEAR,
        );
        assert_eq!(cache.ensure(&view, &server, &images, path), None);
        let handle = cache.entries[path].handle.clone();
        images.insert(handle.id(), Image::default()).unwrap();
        for (mode, ctx) in [("view", &view), ("plan", &plan), ("return", &view)] {
            let id = cache.ensure(ctx, &server, &images, path).unwrap();
            assert_eq!(
                ctx.tex_manager()
                    .read()
                    .meta(id)
                    .map(|meta| meta.name.clone())
                    .as_deref(),
                Some(path),
                "wrong material in {mode}"
            );
            assert_eq!(cache.ensure(ctx, &server, &images, path), Some(id));
            cache.end_frame();
        }
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(unrelated.name(), "other");
    }

    #[test]
    fn decodes_a_jpeg_tile_without_a_local_texture_library() {
        use bevy::asset::RenderAssetUsages;
        use bevy::image::{CompressedImageFormats, ImageType};
        let img = Image::from_buffer(
            include_bytes!("fixtures/red-tile.jpg"),
            ImageType::Extension("jpg"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::default(),
            RenderAssetUsages::default(),
        )
        .expect("decode JPEG through the editor image loader");
        assert_eq!((img.width(), img.height()), (16, 8));
        let rgba = img.data.as_deref().unwrap();
        assert_eq!(rgba.len(), 16 * 8 * 4);
        for px in rgba.as_chunks::<4>().0 {
            assert!(px[0] > px[1] && px[1] > px[2]);
            assert_eq!(px[3], 255);
        }
    }
}
