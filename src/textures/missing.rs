//! Preserve the authored image handles when an optional legacy photo is missing.
//! Fill the failed ID in memory only. Saving still serializes its original path.
use crate::map::Map;
use bevy::{
    asset::{
        AssetEvent, AssetLoadError, AssetLoadFailedEvent, RenderAssetUsages, io::AssetReaderError,
    },
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
#[derive(Resource, Default)]
pub(crate) struct MissingPhotos {
    files: HashMap<AssetId<Image>, String>,
    pub current: BTreeSet<String>,
}
fn legacy(path: &Path) -> bool {
    path.starts_with("TEXTURES")
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"))
}
fn checker() -> Image {
    let mut pixels = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            pixels.extend(if (x / 8 + y / 8) % 2 == 0 {
                [249, 177, 71, 255]
            } else {
                [44, 27, 42, 255]
            });
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::nearest()
    });
    image
}
impl MissingPhotos {
    fn gather(&self, map: &Map) -> BTreeSet<String> {
        let mut current = BTreeSet::new();
        if self.files.is_empty() {
            return current;
        }
        let mut add = |h: &Handle<Image>| {
            if let Some(name) = self.files.get(&h.id()) {
                current.insert(name.clone());
            }
        };
        for sector in &map.sectors {
            add(&sector.floor_texture);
            add(&sector.ceiling_texture);
            for obstacle in &sector.obstacles {
                add(&obstacle.side_texture);
                add(&obstacle.top_texture);
                add(&obstacle.bottom_texture);
            }
            for wall in sector
                .walls
                .iter()
                .chain(sector.obstacles.iter().flat_map(|o| &o.edges))
            {
                for side in std::iter::once(&wall.front_side_def).chain(wall.back_side_def.iter()) {
                    let t = &side.textures;
                    for image in [&t.middle, &t.upper, &t.lower].into_iter().flatten() {
                        add(image);
                    }
                }
            }
        }
        current
    }
}
pub(super) fn restore(
    mut failed: MessageReader<AssetLoadFailedEvent<Image>>,
    mut changed: MessageReader<AssetEvent<Image>>,
    mut images: ResMut<Assets<Image>>,
    mut missing: ResMut<MissingPhotos>,
    map: Res<Map>,
) {
    let mut dirty = map.is_changed();
    for event in changed.read() {
        if let AssetEvent::Removed { id } | AssetEvent::LoadedWithDependencies { id } = event {
            dirty |= missing.files.remove(id).is_some();
        }
    }
    for event in failed.read() {
        let path = event.path.path();
        if matches!(
            event.error,
            AssetLoadError::AssetReaderError(AssetReaderError::NotFound(_))
        ) && legacy(path)
            && images.insert(event.id, checker()).is_ok()
        {
            missing.files.insert(event.id, path.display().to_string());
            dirty = true;
        }
    }
    if dirty {
        missing.current = missing.gather(&map);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_legacy_photos_use_the_two_colour_repeatable_diagnostic() {
        for n in ["TEXTURES/BAMBOO/BAM70002.jpg", "TEXTURES/Stone/edge.JPEG"] {
            assert!(legacy(Path::new(n)))
        }
        for n in [
            "jade/eye.png",
            "floor_texture.png",
            "TEXTURES2/t.jpg",
            "TEXTURES/BAMBOO/readme.txt",
        ] {
            assert!(!legacy(Path::new(n)))
        }
        let im = checker();
        assert_eq!((im.width(), im.height()), (16, 16));
        let data = im.data.unwrap();
        assert_eq!(&data[0..4], &[249, 177, 71, 255]);
        assert_eq!(&data[8 * 4..9 * 4], &[44, 27, 42, 255]);
        let ImageSampler::Descriptor(s) = im.sampler else {
            panic!("missing repeat sampler")
        };
        assert_eq!(s.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(s.address_mode_v, ImageAddressMode::Repeat);
    }
}
