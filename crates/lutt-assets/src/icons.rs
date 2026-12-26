//! Embedded `64x64` RGBA8 flat white UI icons designed for runtime tinting in Night-Sky cards.

/// Pre-baked `64x64` RGBA8 icon PNG with at least a 4px transparent margin.
pub struct UiIconAsset {
    pub id: &'static str,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
    pub png_bytes: &'static [u8],
}

static UI_ICONS: &[UiIconAsset] = &[
    UiIconAsset {
        id: "icon_display_perf",
        label: "Display & Perf",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_display_perf.png"),
    },
    UiIconAsset {
        id: "icon_laptop_upscale",
        label: "Laptop Upscale",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_laptop_upscale.png"),
    },
    UiIconAsset {
        id: "icon_visuals_audio",
        label: "Visuals & Audio",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_visuals_audio.png"),
    },
    UiIconAsset {
        id: "icon_deco_saves",
        label: "Deco & Saves",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_deco_saves.png"),
    },
    UiIconAsset {
        id: "icon_fixes_shield",
        label: "Fixes",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_fixes_shield.png"),
    },
    UiIconAsset {
        id: "icon_creative_star",
        label: "Creative",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_creative_star.png"),
    },
    UiIconAsset {
        id: "icon_star_fav",
        label: "Favorite",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_star_fav.png"),
    },
    UiIconAsset {
        id: "icon_search",
        label: "Search",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_search.png"),
    },
    UiIconAsset {
        id: "icon_backup_clock",
        label: "Backups",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_backup_clock.png"),
    },
    UiIconAsset {
        id: "icon_lock_safe",
        label: "Safe",
        width: 64,
        height: 64,
        png_bytes: include_bytes!("../assets/icons/icon_lock_safe.png"),
    },
];

/// Returns all 10 embedded UI icon PNG assets.
pub fn all_icons() -> &'static [UiIconAsset] {
    UI_ICONS
}

/// Looks up an embedded UI icon PNG by manifest ID (for example `"icon_search"`).
pub fn icon_png(id: &str) -> Option<&'static [u8]> {
    UI_ICONS.iter().find(|i| i.id == id).map(|i| i.png_bytes)
}
