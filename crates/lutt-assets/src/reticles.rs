//! Embedded `128x128` RGBA8 snow-contrast reticles with white cores and dark midnight halos.

/// Pre-baked `128x128` RGBA8 reticle PNG intended for runtime tinting via `UImage::SetColorAndOpacity`.
pub struct ReticleAsset {
    pub id: &'static str,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
    pub png_bytes: &'static [u8],
}

static RETICLES: &[ReticleAsset] = &[
    ReticleAsset {
        id: "reticle_ring_outline",
        label: "Ring Outline",
        width: 128,
        height: 128,
        png_bytes: include_bytes!("../assets/reticles/reticle_ring_outline.png"),
    },
    ReticleAsset {
        id: "reticle_dot_halo",
        label: "Dot Halo",
        width: 128,
        height: 128,
        png_bytes: include_bytes!("../assets/reticles/reticle_dot_halo.png"),
    },
    ReticleAsset {
        id: "reticle_crosshair_cozy",
        label: "Crosshair",
        width: 128,
        height: 128,
        png_bytes: include_bytes!("../assets/reticles/reticle_crosshair_cozy.png"),
    },
    ReticleAsset {
        id: "reticle_diamond",
        label: "Diamond",
        width: 128,
        height: 128,
        png_bytes: include_bytes!("../assets/reticles/reticle_diamond.png"),
    },
    ReticleAsset {
        id: "reticle_star_pip",
        label: "Star Pip",
        width: 128,
        height: 128,
        png_bytes: include_bytes!("../assets/reticles/reticle_star_pip.png"),
    },
    ReticleAsset {
        id: "reticle_bracket",
        label: "Bracket",
        width: 128,
        height: 128,
        png_bytes: include_bytes!("../assets/reticles/reticle_bracket.png"),
    },
];

/// Returns all 6 embedded reticle PNG assets in menu display order.
pub fn all_reticles() -> &'static [ReticleAsset] {
    RETICLES
}

/// Looks up an embedded reticle PNG by manifest ID (for example `"reticle_ring_outline"`).
pub fn reticle_png(id: &str) -> Option<&'static [u8]> {
    RETICLES.iter().find(|r| r.id == id).map(|r| r.png_bytes)
}
