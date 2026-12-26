//! Configuration schemas for controls, hotkeys, flight trails, and time-of-day presets.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// Prompt icon platform selector (`Auto | KBM | Xbox | PlayStation | Nintendo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PromptPlatform {
    Auto,
    #[serde(rename = "KBM")]
    Kbm,
    Xbox,
    PlayStation,
    Nintendo,
}

impl Default for PromptPlatform {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SprintMode {
    Hold,
    Toggle,
    ToggleAutoStop,
}

impl Default for SprintMode {
    fn default() -> Self {
        Self::Hold
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldToggleMode {
    Hold,
    Toggle,
}

impl Default for HoldToggleMode {
    fn default() -> Self {
        Self::Hold
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutsceneSkipInputMode {
    Hold,
    SinglePress,
}

impl Default for CutsceneSkipInputMode {
    fn default() -> Self {
        Self::Hold
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PromptsConfig {
    pub platform: PromptPlatform,
    pub nintendo_ab_swap: bool,
}

impl Default for PromptsConfig {
    fn default() -> Self {
        Self {
            platform: PromptPlatform::Auto,
            nintendo_ab_swap: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookConfig {
    pub mouse_invert_y: bool,
    pub mouse_invert_x: bool,
    pub controller_invert_y: bool,
    pub controller_invert_x: bool,
    pub invert_25d_stick_cursor: bool,
}

impl Default for LookConfig {
    fn default() -> Self {
        Self {
            mouse_invert_y: false,
            mouse_invert_x: false,
            controller_invert_y: false,
            controller_invert_x: false,
            invert_25d_stick_cursor: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibilityConfig {
    pub sprint_mode: SprintMode,
    pub aim_mode: HoldToggleMode,
    pub tips_mode: HoldToggleMode,
    pub cutscene_skip_mode: CutsceneSkipInputMode,
    pub scissor_hold_seconds: f32,
    pub throw_adjust_toggle: bool,
    pub auto_swap_conflicts: bool,
}

impl Default for AccessibilityConfig {
    fn default() -> Self {
        Self {
            sprint_mode: SprintMode::Hold,
            aim_mode: HoldToggleMode::Hold,
            tips_mode: HoldToggleMode::Hold,
            cutscene_skip_mode: CutsceneSkipInputMode::Hold,
            scissor_hold_seconds: 0.50,
            throw_adjust_toggle: false,
            auto_swap_conflicts: false,
        }
    }
}

/// Optional quality-of-life hotkeys layered onto `controls.toml` without touching vanilla bindings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QolHotkeysConfig {
    pub hide_hud: String,
    pub camera_reset: String,
    pub deco_picker: String,
    pub deco_redo: String,
    pub deco_rotate_90: String,
    pub quick_backup: String,
}

impl Default for QolHotkeysConfig {
    fn default() -> Self {
        Self {
            hide_hud: "F10".to_string(),
            camera_reset: "None".to_string(),
            deco_picker: "F3".to_string(),
            deco_redo: "None".to_string(),
            deco_rotate_90: "None".to_string(),
            quick_backup: "None".to_string(),
        }
    }
}

impl QolHotkeysConfig {
    pub fn sanitize(&mut self) {
        let normalize = |field: &mut String, fallback: &str| {
            let trimmed = field.trim();
            if trimmed.is_empty() {
                *field = fallback.to_string();
            } else if trimmed != field.as_str() {
                *field = trimmed.to_string();
            }
        };
        normalize(&mut self.hide_hud, "F10");
        normalize(&mut self.camera_reset, "None");
        normalize(&mut self.deco_picker, "F3");
        normalize(&mut self.deco_redo, "None");
        normalize(&mut self.deco_rotate_90, "None");
        normalize(&mut self.quick_backup, "None");
    }
}

/// Isolated controls, accessibility, and QoL hotkey configuration (`controls.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlsConfig {
    pub schema_version: u32,
    pub prompts: PromptsConfig,
    pub look: LookConfig,
    pub accessibility: AccessibilityConfig,
    #[serde(default)]
    pub qol_hotkeys: QolHotkeysConfig,
    /// Map of IMC name (for example `IMC_HolidayDefault`) to (`<ActionName>:<SlotId>` -> UE `FKey`).
    pub bindings: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for ControlsConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            prompts: PromptsConfig::default(),
            look: LookConfig::default(),
            accessibility: AccessibilityConfig::default(),
            qol_hotkeys: QolHotkeysConfig::default(),
            bindings: BTreeMap::new(),
        }
    }
}

impl ControlsConfig {
    pub fn sanitize(&mut self) {
        self.schema_version = CONFIG_SCHEMA_VERSION;
        if !self.accessibility.scissor_hold_seconds.is_finite() {
            self.accessibility.scissor_hold_seconds = 0.50;
        }
        self.accessibility.scissor_hold_seconds =
            self.accessibility.scissor_hold_seconds.clamp(0.15, 1.0);
        self.qol_hotkeys.sanitize();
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

/// Local Starlight Flight trail style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlightMode {
    Off,
    Gold,
    Silver,
    Rgb,
    Plain,
}

impl Default for FlightMode {
    fn default() -> Self {
        Self::Off
    }
}

impl FlightMode {
    pub const ALL: [Self; 5] = [Self::Off, Self::Gold, Self::Silver, Self::Rgb, Self::Plain];

    #[inline]
    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Off)
    }

    #[inline]
    pub const fn has_sparkles(self) -> bool {
        matches!(self, Self::Gold | Self::Silver | Self::Rgb)
    }

    #[inline]
    pub const fn to_pose_sparkle_u8(self) -> u8 {
        match self {
            Self::Gold => 1,
            Self::Silver => 2,
            Self::Rgb => 3,
            Self::Off | Self::Plain => 0,
        }
    }

    #[inline]
    pub const fn from_pose_sparkle_u8(code: u8) -> Self {
        match code {
            1 => Self::Gold,
            2 => Self::Silver,
            3 => Self::Rgb,
            _ => Self::Plain,
        }
    }

    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Gold,
            Self::Gold => Self::Silver,
            Self::Silver => Self::Rgb,
            Self::Rgb => Self::Plain,
            Self::Plain => Self::Off,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Gold => "GOLD",
            Self::Silver => "SILVER",
            Self::Rgb => "RGB",
            Self::Plain => "PLAIN",
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Gold => "gold",
            Self::Silver => "silver",
            Self::Rgb => "rgb",
            Self::Plain => "plain",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" | "false" | "0" => Some(Self::Off),
            "gold" | "on" | "true" | "warm" | "amber" | "1" => Some(Self::Gold),
            "silver" | "ice" | "frost" | "2" => Some(Self::Silver),
            "rgb" | "rainbow" | "chromatic" | "3" => Some(Self::Rgb),
            "plain" | "none" | "clean" | "no_sparkles" | "nosparkles" | "4" => Some(Self::Plain),
            _ => None,
        }
    }
}

/// Time-of-day lighting preset (`Auto` leaves the neighborhood default active).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TimeOfDayPreset {
    Auto,
    Day,
    Evening,
    Night,
    Snowy,
}

impl Default for TimeOfDayPreset {
    fn default() -> Self {
        Self::Auto
    }
}

impl TimeOfDayPreset {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Day,
        Self::Evening,
        Self::Night,
        Self::Snowy,
    ];

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "AUTO",
            Self::Day => "DAY",
            Self::Evening => "EVENING",
            Self::Night => "NIGHT",
            Self::Snowy => "SNOWY",
        }
    }

    #[inline]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Day => "Day",
            Self::Evening => "Evening",
            Self::Night => "Night",
            Self::Snowy => "Snowy",
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Day => "day",
            Self::Evening => "evening",
            Self::Night => "night",
            Self::Snowy => "snowy",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" | "default" | "zone_default" | "zone-default" => Some(Self::Auto),
            "day" | "morning" | "daytime" => Some(Self::Day),
            "evening" | "dusk" | "sunset" => Some(Self::Evening),
            "night" | "nighttime" => Some(Self::Night),
            "snowy" | "snow" | "foggy" => Some(Self::Snowy),
            _ => None,
        }
    }
}
