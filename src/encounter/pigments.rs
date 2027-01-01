//! Eight packed sRGB swatches, shared on disk with Nightfall.
use crate::save::{SaveLine, SaveMap};
use serde::{Deserialize, Deserializer};
use std::sync::OnceLock;

pub(super) type Inks = [u32; 8];

// Order follows ROOMS and Nightfall's default stock in nightfall/light.rs.
pub(super) const PRESETS: [Inks; super::ROOMS.len()] = [
    [
        0x0b0b11, 0x1b1924, 0x33303c, 0x555360, 0x96939b, 0x58202a, 0xa7302a, 0xf3ac87,
    ],
    [
        0x0b0c13, 0x151b26, 0x293443, 0x485565, 0x8996a1, 0x553535, 0xb77253, 0xffdb9c,
    ],
    [
        0x0d0b13, 0x211c29, 0x3b303e, 0x645566, 0xa69397, 0x60262f, 0xc84837, 0xffbb87,
    ],
    [
        0x0c0d10, 0x191e21, 0x2a3a3b, 0x4c6060, 0x95a3a0, 0x612f25, 0xbb5530, 0xffcd86,
    ],
    [
        0x0e0b0c, 0x211c1a, 0x393336, 0x625451, 0xa2998c, 0x632122, 0xba3924, 0xffcb82,
    ],
    [
        0x080e13, 0x141e25, 0x273b42, 0x425d62, 0x829e9d, 0x54232a, 0xa7342b, 0xf5c584,
    ],
    [
        0x09090f, 0x171720, 0x323441, 0x51556a, 0x9295a7, 0x611c29, 0xc93225, 0xffce97,
    ],
];

// Only omission selects the game's stock. Explicit null and partial palettes fail.
pub(super) fn read_present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Inks>, D::Error> {
    let palette = Inks::deserialize(d)?;
    validate(&palette).map_err(serde::de::Error::custom)?;
    Ok(Some(palette))
}

fn luma(rgb: u32) -> u32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    2126 * u32::from(r) + 7152 * u32::from(g) + 722 * u32::from(b)
}

pub(super) fn validate(palette: &Inks) -> Result<(), String> {
    for (i, &rgb) in palette.iter().enumerate() {
        if rgb > 0xffffff {
            return Err(format!("Swatch {} needs six hex digits.", i + 1));
        }
        if let Some(j) = palette[..i].iter().position(|&other| other == rgb) {
            return Err(format!("Swatches {} and {} must differ.", j + 1, i + 1));
        }
        if i != 0 && i != 5 && luma(palette[i - 1]) >= luma(rgb) {
            return Err(format!("Swatch {} must be lighter than {}.", i + 1, i));
        }
    }
    Ok(())
}

// The game recognises its architecture by geometry. A renamed station keeps
// its stock. A new drawing uses Boiler Floor, including after a sector edit.
pub(super) fn stock(map: &SaveMap) -> usize {
    static PLANS: OnceLock<[SaveMap; super::ROOMS.len()]> = OnceLock::new();
    let plans = PLANS.get_or_init(|| {
        [
            include_str!("../../assets/maps/nightfall.json"),
            include_str!("../../assets/maps/nf_gallery.json"),
            include_str!("../../assets/maps/nf_platform.json"),
            include_str!("../../assets/maps/nf_siding.json"),
            include_str!("../../assets/maps/nf_freight.json"),
            include_str!("../../assets/maps/nf_spillway.json"),
            include_str!("../../assets/maps/nf_viaduct.json"),
        ]
        .map(|json| serde_json::from_str(json).expect("bundled station plan"))
    });
    let edges = |a: &[SaveLine], b: &[SaveLine]| {
        a.len() == b.len()
            && a.iter().zip(b).all(|(w, r)| {
                w.start_idx == r.start_idx
                    && w.end_idx == r.end_idx
                    && w.front.facing == r.front.facing
                    && w.back.as_ref().map(|s| s.facing) == r.back.as_ref().map(|s| s.facing)
            })
    };
    plans
        .iter()
        .position(|plan| {
            map.vertices == plan.vertices
                && map.sectors.len() == plan.sectors.len()
                && map.sectors.iter().zip(&plan.sectors).all(|(s, r)| {
                    s.floor_height == r.floor_height
                        && s.ceiling_height == r.ceiling_height
                        && edges(&s.walls, &r.walls)
                        && s.obstacles.len() == r.obstacles.len()
                        && s.obstacles.iter().zip(&r.obstacles).all(|(o, p)| {
                            o.bottom == p.bottom && o.top == p.top && edges(&o.edges, &p.edges)
                        })
                })
        })
        .unwrap_or(0)
}
