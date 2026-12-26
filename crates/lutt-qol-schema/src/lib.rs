//! Pure-Rust configuration, input conflict, game table, save profile, and blueprint schemas.

pub mod blueprint;
pub mod config;
pub mod creative_config;
pub mod game_data;
mod game_data_tables;
pub mod input_conflict;
mod input_conflict_defaults;
pub mod profiles;
pub mod qol_config;

pub use blueprint::{
    BLUEPRINT_SCHEMA_VERSION, BlueprintItem, DECO_META_SCHEMA_VERSION, DecoMetaEntry,
    DecoMetaStore, MAX_BLUEPRINT_ITEMS, MAX_BULB_DENSITY, MAX_BULB_SPACING, MIN_BULB_DENSITY,
    MIN_BULB_SPACING, TownBlueprintV1,
};
pub use config::{
    AccessibilityConfig, CONFIG_SCHEMA_VERSION, ControlsConfig, CutsceneSkipInputMode, FlightMode,
    HoldToggleMode, LookConfig, PromptPlatform, PromptsConfig, QolHotkeysConfig, SprintMode,
    TimeOfDayPreset,
};
pub use creative_config::CreativeConfig;
pub use game_data::{
    ALL_CLOTHING_ITEM_PATHS, ALL_DECORATION_STYLES, AMBIENT_BP_SEQUENCES, CAMPAIGN_LOCATIONS,
    Guid, MAX_GRANT_COINS, MAX_JUMP_BOOST_PCT, MAX_MOVE_SPEED_PCT, MIN_JUMP_BOOST_PCT,
    MIN_MOVE_SPEED_PCT, NON_MAP_LOCATIONS, STEAM_APP_ID, STORY_CUTSCENE_NAMES, clamp_grant_coins,
    clamp_jump_boost_pct, clamp_move_speed_pct, hash_location_id, is_known_location,
    is_story_cutscene_allowed, is_valid_clothing_asset_path, is_valid_decoration_class_path,
    is_valid_decoration_style_path,
};
pub use input_conflict::{
    ALLOW_SHARED_PAIRS, AUTO_LINKED_GAMEPLAY_PHOTO_ACTIONS, ActionSlot, BindCheck, DeviceSlot,
    ImcContext, InputConflictSolver, LookNegatePlan, resolve_look_invert_negate,
};
pub use profiles::{
    DEFAULT_PROFILE_ID, MAX_PROFILE_ID_LEN, PROFILE_CATALOG_SCHEMA_VERSION, SoloProfileCatalog,
    SoloProfileEntry, validate_profile_id,
};
pub use qol_config::{
    AaMethod, AudioConfig, BugfixConfig, CameraConfig, DecoQolConfig, DisplayConfig,
    FullscreenPref, GraphicsConfig, GraphicsPreset, LumenGiMode, LumenReflMode,
    MAX_BACKUP_KEEP_COUNT, MAX_RECENT_DECORATIONS, QolConfig, ReticleColor, ReticleHudConfig,
    ReticleStyle, SavesConfig, TriToggle, UltrawideMode, UpscalePreset, ViewModePref, VsyncMode,
};
