//! Quality-of-life TOML configuration schema (`qol.toml`).

use crate::config::CONFIG_SCHEMA_VERSION;
use serde::{Deserialize, Serialize};

pub const MAX_RECENT_DECORATIONS: usize = 8;
pub const MAX_BACKUP_KEEP_COUNT: u32 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VsyncMode {
    Vanilla,
    Off,
    On,
}

impl Default for VsyncMode {
    fn default() -> Self {
        Self::Vanilla
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FullscreenPref {
    Vanilla,
    Fullscreen,
    Borderless,
    Windowed,
}

impl Default for FullscreenPref {
    fn default() -> Self {
        Self::Vanilla
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UltrawideMode {
    Off,
    Auto,
    Always,
}

impl Default for UltrawideMode {
    fn default() -> Self {
        Self::Off
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphicsPreset {
    Vanilla,
    Balanced,
    LaptopSaver,
    LowEndIgpu,
    D3DMetalMac,
    Custom,
}

impl Default for GraphicsPreset {
    fn default() -> Self {
        Self::Vanilla
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpscalePreset {
    Vanilla,
    Native100,
    Quality67,
    Balanced58,
    Performance50,
    Custom,
}

impl Default for UpscalePreset {
    fn default() -> Self {
        Self::Vanilla
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AaMethod {
    Vanilla,
    Tsr,
    Taa,
    Fxaa,
    Off,
}

impl Default for AaMethod {
    fn default() -> Self {
        Self::Vanilla
    }
}

impl AaMethod {
    #[inline]
    pub const fn cvar_value(self) -> Option<i32> {
        match self {
            Self::Vanilla => None,
            Self::Tsr => Some(4),
            Self::Taa => Some(2),
            Self::Fxaa => Some(1),
            Self::Off => Some(0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriToggle {
    Vanilla,
    On,
    Off,
}

impl Default for TriToggle {
    fn default() -> Self {
        Self::Vanilla
    }
}

impl TriToggle {
    #[inline]
    pub const fn cvar_value(self) -> Option<i32> {
        match self {
            Self::Vanilla => None,
            Self::On => Some(1),
            Self::Off => Some(0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LumenGiMode {
    Vanilla,
    Lumen,
    FastLumen,
    UltraLowLumen,
    Off,
}

impl Default for LumenGiMode {
    fn default() -> Self {
        Self::Vanilla
    }
}

impl LumenGiMode {
    #[inline]
    pub const fn cvar_value(self) -> Option<i32> {
        match self {
            Self::Vanilla => None,
            Self::Lumen | Self::FastLumen | Self::UltraLowLumen => Some(1),
            Self::Off => Some(0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LumenReflMode {
    Vanilla,
    Lumen,
    Ssr,
    Off,
}

impl Default for LumenReflMode {
    fn default() -> Self {
        Self::Vanilla
    }
}

impl LumenReflMode {
    #[inline]
    pub const fn cvar_value(self) -> Option<i32> {
        match self {
            Self::Vanilla => None,
            Self::Lumen => Some(1),
            Self::Ssr => Some(2),
            Self::Off => Some(0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewModePref {
    Vanilla,
    Cinematic,
    ThirdPerson,
    FirstPerson,
    Isometric25D,
}

impl Default for ViewModePref {
    fn default() -> Self {
        Self::Vanilla
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReticleStyle {
    Vanilla,
    RingOutline,
    DotHalo,
    CrosshairCozy,
    Diamond,
    StarPip,
    Bracket,
    Hidden,
}

impl Default for ReticleStyle {
    fn default() -> Self {
        Self::Vanilla
    }
}

impl ReticleStyle {
    pub const fn asset_id(self) -> Option<&'static str> {
        match self {
            Self::RingOutline => Some("reticle_ring_outline"),
            Self::DotHalo => Some("reticle_dot_halo"),
            Self::CrosshairCozy => Some("reticle_crosshair_cozy"),
            Self::Diamond => Some("reticle_diamond"),
            Self::StarPip => Some("reticle_star_pip"),
            Self::Bracket => Some("reticle_bracket"),
            Self::Vanilla | Self::Hidden => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReticleColor {
    White,
    WarmGold,
    SkyBlue,
    Mint,
    Coral,
    Lilac,
}

impl Default for ReticleColor {
    fn default() -> Self {
        Self::White
    }
}

impl ReticleColor {
    pub const fn linear_rgba(self) -> [f32; 4] {
        match self {
            Self::White => [1.0, 1.0, 1.0, 1.0],
            Self::WarmGold => [1.0, 0.672, 0.195, 1.0],
            Self::SkyBlue => [0.156, 0.565, 1.0, 1.0],
            Self::Mint => [0.202, 0.807, 0.462, 1.0],
            Self::Coral => [1.0, 0.100, 0.112, 1.0],
            Self::Lilac => [0.584, 0.386, 1.0, 1.0],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayConfig {
    pub fps_cap: u32,
    pub main_menu_fps_cap: u32,
    pub vsync: VsyncMode,
    pub persist_resolution: bool,
    pub fullscreen_mode: FullscreenPref,
    pub width: u32,
    pub height: u32,
    pub ultrawide_vert_plus: UltrawideMode,
    pub fov_degrees: f32,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            fps_cap: 0,
            main_menu_fps_cap: 0,
            vsync: VsyncMode::Vanilla,
            persist_resolution: false,
            fullscreen_mode: FullscreenPref::Vanilla,
            width: 0,
            height: 0,
            ultrawide_vert_plus: UltrawideMode::Off,
            fov_degrees: 0.0,
        }
    }
}

impl DisplayConfig {
    pub fn sanitize(&mut self) {
        if self.fps_cap != 0 {
            self.fps_cap = self.fps_cap.clamp(24, 360);
        }
        if self.main_menu_fps_cap != 0 {
            self.main_menu_fps_cap = self.main_menu_fps_cap.clamp(24, 120);
        }
        if !self.fov_degrees.is_finite() || self.fov_degrees <= 0.0 {
            self.fov_degrees = 0.0;
        } else {
            self.fov_degrees = self.fov_degrees.clamp(60.0, 110.0);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphicsConfig {
    pub preset: GraphicsPreset,
    pub upscale_preset: UpscalePreset,
    pub screen_percentage: f32,
    pub aa_method: AaMethod,
    pub tsr_history_pct: u32,
    pub sharpen: f32,
    pub volumetric_fog: TriToggle,
    pub fog_scattering_ssfs: TriToggle,
    pub snow_particles: TriToggle,
    pub lumen_gi: LumenGiMode,
    pub lumen_reflections: LumenReflMode,
    pub shadow_quality: i32,
    pub virtual_shadow_maps: TriToggle,
    pub view_distance_quality: i32,
    pub effects_quality: i32,
    pub foliage_quality: i32,
    pub post_process_quality: i32,
    pub motion_blur: TriToggle,
}

impl Default for GraphicsConfig {
    fn default() -> Self {
        Self {
            preset: GraphicsPreset::Vanilla,
            upscale_preset: UpscalePreset::Vanilla,
            screen_percentage: 0.0,
            aa_method: AaMethod::Vanilla,
            tsr_history_pct: 0,
            sharpen: -1.0,
            volumetric_fog: TriToggle::Vanilla,
            fog_scattering_ssfs: TriToggle::Vanilla,
            snow_particles: TriToggle::Vanilla,
            lumen_gi: LumenGiMode::Vanilla,
            lumen_reflections: LumenReflMode::Vanilla,
            shadow_quality: -1,
            virtual_shadow_maps: TriToggle::Vanilla,
            view_distance_quality: -1,
            effects_quality: -1,
            foliage_quality: -1,
            post_process_quality: -1,
            motion_blur: TriToggle::Vanilla,
        }
    }
}

impl GraphicsConfig {
    /// Applies a named TSR upscale preset to resolution percentage and history scale.
    pub fn apply_upscale_preset(&mut self, upscale: UpscalePreset) {
        self.upscale_preset = upscale;
        match upscale {
            UpscalePreset::Vanilla => {
                self.screen_percentage = 0.0;
                self.tsr_history_pct = 0;
            }
            UpscalePreset::Native100 => {
                self.screen_percentage = 100.0;
                self.tsr_history_pct = 200;
            }
            UpscalePreset::Quality67 => {
                self.screen_percentage = 67.0;
                self.tsr_history_pct = 200;
            }
            UpscalePreset::Balanced58 => {
                self.screen_percentage = 58.0;
                self.tsr_history_pct = 100;
            }
            UpscalePreset::Performance50 => {
                self.screen_percentage = 50.0;
                self.tsr_history_pct = 100;
            }
            UpscalePreset::Custom => {}
        }
    }

    /// Expands a graphics preset into concrete scalability, TSR, fog, and Lumen settings.
    pub fn apply_preset(&mut self, preset: GraphicsPreset) {
        match preset {
            GraphicsPreset::Vanilla => {
                *self = Self::default();
            }
            GraphicsPreset::Balanced => {
                self.preset = preset;
                self.apply_upscale_preset(UpscalePreset::Quality67);
                self.aa_method = AaMethod::Tsr;
                self.sharpen = -1.0;
                self.volumetric_fog = TriToggle::On;
                self.fog_scattering_ssfs = TriToggle::On;
                self.snow_particles = TriToggle::Vanilla;
                self.lumen_gi = LumenGiMode::Vanilla;
                self.lumen_reflections = LumenReflMode::Ssr;
                self.shadow_quality = 2;
                self.virtual_shadow_maps = TriToggle::Vanilla;
                self.view_distance_quality = 2;
                self.effects_quality = 2;
                self.foliage_quality = 2;
                self.post_process_quality = 2;
                self.motion_blur = TriToggle::Vanilla;
            }
            GraphicsPreset::LaptopSaver => {
                self.preset = preset;
                self.apply_upscale_preset(UpscalePreset::Balanced58);
                self.aa_method = AaMethod::Tsr;
                self.sharpen = -1.0;
                self.volumetric_fog = TriToggle::Off;
                self.fog_scattering_ssfs = TriToggle::Off;
                self.snow_particles = TriToggle::Vanilla;
                self.lumen_gi = LumenGiMode::Vanilla;
                self.lumen_reflections = LumenReflMode::Ssr;
                self.shadow_quality = 1;
                self.virtual_shadow_maps = TriToggle::Vanilla;
                self.view_distance_quality = 1;
                self.effects_quality = 1;
                self.foliage_quality = 1;
                self.post_process_quality = 1;
                self.motion_blur = TriToggle::Off;
            }
            GraphicsPreset::LowEndIgpu => {
                self.preset = preset;
                self.apply_upscale_preset(UpscalePreset::Performance50);
                self.aa_method = AaMethod::Tsr;
                self.sharpen = -1.0;
                self.volumetric_fog = TriToggle::Off;
                self.fog_scattering_ssfs = TriToggle::Off;
                self.snow_particles = TriToggle::Off;
                self.lumen_gi = LumenGiMode::Vanilla;
                self.lumen_reflections = LumenReflMode::Off;
                self.shadow_quality = 0;
                self.virtual_shadow_maps = TriToggle::Off;
                self.view_distance_quality = 0;
                self.effects_quality = 0;
                self.foliage_quality = 0;
                self.post_process_quality = 0;
                self.motion_blur = TriToggle::Off;
            }
            GraphicsPreset::D3DMetalMac => {
                self.preset = preset;
                self.apply_upscale_preset(UpscalePreset::Quality67);
                self.aa_method = AaMethod::Tsr;
                self.sharpen = -1.0;
                self.volumetric_fog = TriToggle::Off;
                self.fog_scattering_ssfs = TriToggle::Off;
                self.snow_particles = TriToggle::Vanilla;
                self.lumen_gi = LumenGiMode::Vanilla;
                self.lumen_reflections = LumenReflMode::Off;
                self.shadow_quality = 1;
                self.virtual_shadow_maps = TriToggle::Off;
                self.view_distance_quality = 1;
                self.effects_quality = 1;
                self.foliage_quality = 1;
                self.post_process_quality = 1;
                self.motion_blur = TriToggle::Off;
            }
            GraphicsPreset::Custom => {
                self.preset = GraphicsPreset::Custom;
            }
        }
    }

    pub fn sanitize(&mut self) {
        if !self.screen_percentage.is_finite() || self.screen_percentage <= 0.0 {
            self.screen_percentage = 0.0;
        } else {
            self.screen_percentage = self.screen_percentage.clamp(50.0, 100.0);
        }
        self.tsr_history_pct = match self.tsr_history_pct {
            0 | 100 | 200 => self.tsr_history_pct,
            v if v < 150 => 100,
            _ => 200,
        };
        if !self.sharpen.is_finite() || self.sharpen < 0.0 {
            self.sharpen = -1.0;
        } else {
            self.sharpen = self.sharpen.clamp(0.0, 1.0);
        }
        let clamp_sg = |v: &mut i32| {
            if *v < 0 {
                *v = -1;
            } else {
                *v = (*v).clamp(0, 3);
            }
        };
        clamp_sg(&mut self.shadow_quality);
        clamp_sg(&mut self.view_distance_quality);
        clamp_sg(&mut self.effects_quality);
        clamp_sg(&mut self.foliage_quality);
        clamp_sg(&mut self.post_process_quality);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraConfig {
    pub remember_view_mode: bool,
    pub last_view_mode: ViewModePref,
    pub photo_freecam_speed: f32,
    pub photo_hide_hud: bool,
}

impl Default for CameraConfig {
    fn default() -> Self {
        Self {
            remember_view_mode: false,
            last_view_mode: ViewModePref::Vanilla,
            photo_freecam_speed: 1.0,
            photo_hide_hud: false,
        }
    }
}

impl CameraConfig {
    pub fn sanitize(&mut self) {
        if !self.photo_freecam_speed.is_finite() {
            self.photo_freecam_speed = 1.0;
        }
        self.photo_freecam_speed = self.photo_freecam_speed.clamp(0.25, 4.0);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReticleHudConfig {
    pub reticle_style: ReticleStyle,
    pub reticle_color: ReticleColor,
    pub reticle_scale: f32,
    pub hud_scale: f32,
    pub subtitle_scale: f32,
}

impl Default for ReticleHudConfig {
    fn default() -> Self {
        Self {
            reticle_style: ReticleStyle::Vanilla,
            reticle_color: ReticleColor::White,
            reticle_scale: 1.0,
            hud_scale: 1.0,
            subtitle_scale: 1.0,
        }
    }
}

impl ReticleHudConfig {
    pub fn sanitize(&mut self) {
        let clamp_f = |v: &mut f32, min: f32, max: f32| {
            if !v.is_finite() {
                *v = 1.0;
            }
            *v = v.clamp(min, max);
        };
        clamp_f(&mut self.reticle_scale, 0.75, 2.0);
        clamp_f(&mut self.hud_scale, 0.85, 1.50);
        clamp_f(&mut self.subtitle_scale, 0.85, 1.50);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub master_pct: u8,
    pub music_pct: u8,
    pub sfx_pct: u8,
    pub dialogue_pct: u8,
    pub mute_unfocused: bool,
    pub enforce_intro_mute: bool,
    pub fix_looping_footsteps: bool,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            master_pct: 100,
            music_pct: 100,
            sfx_pct: 100,
            dialogue_pct: 100,
            mute_unfocused: false,
            enforce_intro_mute: true,
            fix_looping_footsteps: true,
        }
    }
}

impl AudioConfig {
    pub fn sanitize(&mut self) {
        self.master_pct = self.master_pct.min(100);
        self.music_pct = self.music_pct.min(100);
        self.sfx_pct = self.sfx_pct.min(100);
        self.dialogue_pct = self.dialogue_pct.min(100);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecoQolConfig {
    pub picker_drawer_enabled: bool,
    pub scroll_cable_tension: bool,
    pub flush_wall_align: bool,
    pub quick_rotate_90_enabled: bool,
    pub bulb_density_multiplier: f32,
    pub favorites: Vec<String>,
    pub recent: Vec<String>,
}

impl Default for DecoQolConfig {
    fn default() -> Self {
        Self {
            picker_drawer_enabled: true,
            scroll_cable_tension: true,
            flush_wall_align: true,
            quick_rotate_90_enabled: true,
            bulb_density_multiplier: 1.0,
            favorites: Vec::new(),
            recent: Vec::new(),
        }
    }
}

impl DecoQolConfig {
    pub fn sanitize(&mut self) {
        if !self.bulb_density_multiplier.is_finite() {
            self.bulb_density_multiplier = 1.0;
        }
        self.bulb_density_multiplier = self.bulb_density_multiplier.clamp(0.5, 2.0);
        self.favorites.retain(|s| !s.trim().is_empty());
        self.recent.retain(|s| !s.trim().is_empty());
        if self.recent.len() > MAX_RECENT_DECORATIONS {
            self.recent.truncate(MAX_RECENT_DECORATIONS);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavesConfig {
    pub active_solo_profile: String,
    pub rolling_backup_enabled: bool,
    pub rolling_backup_interval_mins: u32,
    pub rolling_backup_keep_count: u32,
}

impl Default for SavesConfig {
    fn default() -> Self {
        Self {
            active_solo_profile: crate::profiles::DEFAULT_PROFILE_ID.to_string(),
            rolling_backup_enabled: true,
            rolling_backup_interval_mins: 5,
            rolling_backup_keep_count: 10,
        }
    }
}

impl SavesConfig {
    pub fn sanitize(&mut self) {
        let trimmed = self.active_solo_profile.trim();
        if crate::profiles::validate_profile_id(trimmed).is_ok() {
            self.active_solo_profile = trimmed.to_string();
        } else {
            self.active_solo_profile = crate::profiles::DEFAULT_PROFILE_ID.to_string();
        }
        self.rolling_backup_interval_mins = self.rolling_backup_interval_mins.clamp(1, 120);
        self.rolling_backup_keep_count = self
            .rolling_backup_keep_count
            .clamp(1, MAX_BACKUP_KEEP_COUNT);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BugfixConfig {
    pub guard_v_key_fullscreen: bool,
    pub fix_cursor_and_pause_stick: bool,
    pub solo_pause_world: bool,
    pub clip_cursor_in_gameplay: bool,
    pub auto_dismiss_stuck_tips: bool,
    pub fix_cable_slack_lock: bool,
    pub repair_unlit_bulbs: bool,
    pub solo_cutscene_skip: bool,
    pub repair_achievements: bool,
}

impl Default for BugfixConfig {
    fn default() -> Self {
        Self {
            guard_v_key_fullscreen: true,
            fix_cursor_and_pause_stick: true,
            solo_pause_world: false,
            clip_cursor_in_gameplay: false,
            auto_dismiss_stuck_tips: true,
            fix_cable_slack_lock: true,
            repair_unlit_bulbs: true,
            solo_cutscene_skip: true,
            repair_achievements: true,
        }
    }
}

/// Complete vanilla-faithful quality-of-life configuration (`qol.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QolConfig {
    pub schema_version: u32,
    pub display: DisplayConfig,
    pub graphics: GraphicsConfig,
    pub camera: CameraConfig,
    pub reticle_hud: ReticleHudConfig,
    pub audio: AudioConfig,
    pub deco_qol: DecoQolConfig,
    pub saves: SavesConfig,
    pub bugfixes: BugfixConfig,
}

impl Default for QolConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            display: DisplayConfig::default(),
            graphics: GraphicsConfig::default(),
            camera: CameraConfig::default(),
            reticle_hud: ReticleHudConfig::default(),
            audio: AudioConfig::default(),
            deco_qol: DecoQolConfig::default(),
            saves: SavesConfig::default(),
            bugfixes: BugfixConfig::default(),
        }
    }
}

impl QolConfig {
    /// Applies a preset across both `[graphics]` and the matching `[display]` FPS defaults.
    pub fn apply_graphics_preset(&mut self, preset: GraphicsPreset) {
        self.graphics.apply_preset(preset);
        match preset {
            GraphicsPreset::Vanilla => {
                self.display.fps_cap = 0;
                self.display.main_menu_fps_cap = 0;
            }
            GraphicsPreset::Balanced | GraphicsPreset::LaptopSaver | GraphicsPreset::D3DMetalMac => {
                self.display.fps_cap = 60;
                self.display.main_menu_fps_cap = 30;
            }
            GraphicsPreset::LowEndIgpu => {
                self.display.fps_cap = 40;
                self.display.main_menu_fps_cap = 30;
            }
            GraphicsPreset::Custom => {}
        }
    }

    pub fn sanitize(&mut self) {
        self.schema_version = CONFIG_SCHEMA_VERSION;
        self.display.sanitize();
        self.graphics.sanitize();
        self.camera.sanitize();
        self.reticle_hud.sanitize();
        self.audio.sanitize();
        self.deco_qol.sanitize();
        self.saves.sanitize();
    }

    pub fn to_toml_string(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    pub fn from_toml_str(s: &str) -> Result<Self, toml::de::Error> {
        let mut cfg: Self = toml::from_str(s)?;
        cfg.sanitize();
        Ok(cfg)
    }
}
