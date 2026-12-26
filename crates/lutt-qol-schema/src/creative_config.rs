//! Opt-in creative and flight settings (`creative.toml`).

use crate::config::{CONFIG_SCHEMA_VERSION, FlightMode, TimeOfDayPreset};
use crate::game_data::{
    MIN_JUMP_BOOST_PCT, MIN_MOVE_SPEED_PCT, clamp_jump_boost_pct, clamp_move_speed_pct,
};
use serde::{Deserialize, Serialize};

/// Persisted creative options separated from vanilla-faithful quality-of-life settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CreativeConfig {
    pub schema_version: u32,
    pub solo_creative_opt_in: bool,
    pub flight_mode: FlightMode,
    pub solo_time_of_day: TimeOfDayPreset,
    pub solo_free_shopping: bool,
    pub solo_unlimited_lights: bool,
    pub solo_walk_speed_pct: u16,
    pub solo_jump_boost_pct: u16,
    pub creative_tainted_profiles: Vec<String>,
}

impl Default for CreativeConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            solo_creative_opt_in: false,
            flight_mode: FlightMode::Off,
            solo_time_of_day: TimeOfDayPreset::Auto,
            solo_free_shopping: false,
            solo_unlimited_lights: false,
            solo_walk_speed_pct: MIN_MOVE_SPEED_PCT,
            solo_jump_boost_pct: MIN_JUMP_BOOST_PCT,
            creative_tainted_profiles: Vec::new(),
        }
    }
}

impl CreativeConfig {
    /// Returns true if the given solo profile ID has ever used opt-in creative tools.
    pub fn is_profile_tainted(&self, profile_id: &str) -> bool {
        let needle = profile_id.trim();
        self.creative_tainted_profiles
            .iter()
            .any(|p| p.eq_ignore_ascii_case(needle))
    }

    /// Marks a profile ID as tainted so organic achievement repair stays paused for it.
    /// Returns true when newly added.
    pub fn mark_profile_tainted(&mut self, profile_id: &str) -> bool {
        let trimmed = profile_id.trim();
        if trimmed.is_empty() || self.is_profile_tainted(trimmed) {
            return false;
        }
        self.creative_tainted_profiles.push(trimmed.to_string());
        true
    }

    pub fn sanitize(&mut self) {
        self.schema_version = CONFIG_SCHEMA_VERSION;
        self.solo_walk_speed_pct = clamp_move_speed_pct(self.solo_walk_speed_pct);
        self.solo_jump_boost_pct = clamp_jump_boost_pct(self.solo_jump_boost_pct);
        let mut dedup: Vec<String> = Vec::with_capacity(self.creative_tainted_profiles.len());
        for raw in self.creative_tainted_profiles.drain(..) {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !dedup.iter().any(|existing| existing.eq_ignore_ascii_case(trimmed)) {
                dedup.push(trimmed.to_string());
            }
        }
        self.creative_tainted_profiles = dedup;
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
