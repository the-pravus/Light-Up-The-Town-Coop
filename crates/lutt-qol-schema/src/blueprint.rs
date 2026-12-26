//! Town blueprint (`*.luttbp.json`) and decoration metadata sidecar (`deco_meta.json`) schemas.

use crate::game_data::{ALL_DECORATION_STYLES, is_valid_decoration_class_path};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const BLUEPRINT_SCHEMA_VERSION: u32 = 1;
pub const DECO_META_SCHEMA_VERSION: u32 = 1;
pub const MAX_BLUEPRINT_ITEMS: usize = 2048;
pub const MIN_BULB_SPACING: f32 = 5.0;
pub const MAX_BULB_SPACING: f32 = 10_000.0;
pub const MIN_BULB_DENSITY: f32 = 0.5;
pub const MAX_BULB_DENSITY: f32 = 2.0;

fn is_whitelisted_style(path: &str) -> bool {
    ALL_DECORATION_STYLES.contains(&path)
}

fn is_valid_vec3_f64(v: [f64; 3]) -> bool {
    v.iter().all(|c| c.is_finite())
}

fn is_valid_rgb(rgb: [f32; 3]) -> bool {
    rgb.iter().all(|c| c.is_finite() && (0.0..=1.0).contains(c))
}

fn is_valid_spacing(spacing: f32) -> bool {
    spacing.is_finite() && (MIN_BULB_SPACING..=MAX_BULB_SPACING).contains(&spacing)
}

fn is_valid_density(density: f32) -> bool {
    density.is_finite() && (MIN_BULB_DENSITY..=MAX_BULB_DENSITY).contains(&density)
}

/// Single placed decoration item inside a town blueprint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlueprintItem {
    pub style_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_path: Option<String>,
    pub pos: [f64; 3],
    pub rot_deg: [f64; 3],
    #[serde(default = "default_unit_scale")]
    pub scale: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_pos: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulb_spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<[f32; 3]>,
}

const fn default_unit_scale() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}

impl BlueprintItem {
    pub fn validate(&self) -> Result<(), String> {
        if !is_whitelisted_style(&self.style_path) {
            return Err(format!("unknown decoration style '{}'", self.style_path));
        }
        if let Some(ref cls) = self.class_path {
            if !is_valid_decoration_class_path(cls) {
                return Err(format!("invalid decoration class path '{cls}'"));
            }
        }
        if !is_valid_vec3_f64(self.pos) {
            return Err("non-finite item position".to_string());
        }
        if !is_valid_vec3_f64(self.rot_deg) {
            return Err("non-finite item rotation".to_string());
        }
        if !is_valid_vec3_f64(self.scale) || self.scale.iter().any(|&s| s <= 0.0) {
            return Err("item scale must be finite and positive".to_string());
        }
        if let Some(end) = self.end_pos {
            if !is_valid_vec3_f64(end) {
                return Err("non-finite cable end_pos".to_string());
            }
        }
        if let Some(spacing) = self.bulb_spacing {
            if !is_valid_spacing(spacing) {
                return Err(format!(
                    "bulb_spacing {spacing} out of bounds ({MIN_BULB_SPACING}..={MAX_BULB_SPACING})"
                ));
            }
        }
        if let Some(density) = self.density {
            if !is_valid_density(density) {
                return Err(format!(
                    "density {density} out of bounds ({MIN_BULB_DENSITY}..={MAX_BULB_DENSITY})"
                ));
            }
        }
        if let Some(rgb) = self.rgb {
            if !is_valid_rgb(rgb) {
                return Err("rgb components must be finite within 0.0..=1.0".to_string());
            }
        }
        Ok(())
    }
}

/// Portable JSON town blueprint (`Blueprints/<slug>.luttbp.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownBlueprintV1 {
    pub schema_version: u32,
    pub name: String,
    pub location_id: String,
    pub items: Vec<BlueprintItem>,
}

impl Default for TownBlueprintV1 {
    fn default() -> Self {
        Self {
            schema_version: BLUEPRINT_SCHEMA_VERSION,
            name: String::new(),
            location_id: String::new(),
            items: Vec::new(),
        }
    }
}

impl TownBlueprintV1 {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != BLUEPRINT_SCHEMA_VERSION {
            return Err(format!(
                "unsupported blueprint schema_version {}",
                self.schema_version
            ));
        }
        if self.items.len() > MAX_BLUEPRINT_ITEMS {
            return Err(format!(
                "blueprint item count {} exceeds limit {MAX_BLUEPRINT_ITEMS}",
                self.items.len()
            ));
        }
        for (idx, item) in self.items.iter().enumerate() {
            item.validate()
                .map_err(|err| format!("item[{idx}]: {err}"))?;
        }
        Ok(())
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json_str(s: &str) -> Result<Self, String> {
        let bp: Self = serde_json::from_str(s).map_err(|e| e.to_string())?;
        bp.validate()?;
        Ok(bp)
    }
}

/// Per-decoration visual overrides stored alongside vanilla saves in `deco_meta.json`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DecoMetaEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bulb_rgb: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bulb_spacing: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density_multiplier: Option<f32>,
    pub locked: bool,
}

impl DecoMetaEntry {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(rgb) = self.bulb_rgb {
            if !is_valid_rgb(rgb) {
                return Err("bulb_rgb must be finite within 0.0..=1.0".to_string());
            }
        }
        if let Some(spacing) = self.bulb_spacing {
            if !is_valid_spacing(spacing) {
                return Err(format!(
                    "bulb_spacing {spacing} out of bounds ({MIN_BULB_SPACING}..={MAX_BULB_SPACING})"
                ));
            }
        }
        if let Some(density) = self.density_multiplier {
            if !is_valid_density(density) {
                return Err(format!(
                    "density_multiplier {density} out of bounds ({MIN_BULB_DENSITY}..={MAX_BULB_DENSITY})"
                ));
            }
        }
        Ok(())
    }

    pub fn sanitize(&mut self) {
        if let Some(rgb) = self.bulb_rgb {
            if rgb.iter().all(|c| c.is_finite()) {
                self.bulb_rgb = Some([
                    rgb[0].clamp(0.0, 1.0),
                    rgb[1].clamp(0.0, 1.0),
                    rgb[2].clamp(0.0, 1.0),
                ]);
            } else {
                self.bulb_rgb = None;
            }
        }
        if let Some(spacing) = self.bulb_spacing {
            self.bulb_spacing = spacing
                .is_finite()
                .then(|| spacing.clamp(MIN_BULB_SPACING, MAX_BULB_SPACING));
        }
        if let Some(density) = self.density_multiplier {
            self.density_multiplier = density
                .is_finite()
                .then(|| density.clamp(MIN_BULB_DENSITY, MAX_BULB_DENSITY));
        }
    }
}

/// GUID-keyed decoration metadata store (`deco_meta.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecoMetaStore {
    pub schema_version: u32,
    pub entries: BTreeMap<String, DecoMetaEntry>,
}

impl Default for DecoMetaStore {
    fn default() -> Self {
        Self {
            schema_version: DECO_META_SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl DecoMetaStore {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != DECO_META_SCHEMA_VERSION {
            return Err(format!(
                "unsupported deco_meta schema_version {}",
                self.schema_version
            ));
        }
        for (guid, entry) in &self.entries {
            if guid.trim().is_empty() {
                return Err("empty GUID key in deco_meta.json".to_string());
            }
            entry.validate().map_err(|err| format!("{guid}: {err}"))?;
        }
        Ok(())
    }

    pub fn sanitize(&mut self) {
        self.schema_version = DECO_META_SCHEMA_VERSION;
        self.entries.retain(|k, _| !k.trim().is_empty());
        for entry in self.entries.values_mut() {
            entry.sanitize();
        }
    }

    pub fn get(&self, guid: &str) -> Option<&DecoMetaEntry> {
        self.entries.get(guid)
    }

    pub fn set(&mut self, guid: String, mut entry: DecoMetaEntry) {
        let key = guid.trim().to_string();
        if key.is_empty() {
            return;
        }
        entry.sanitize();
        self.entries.insert(key, entry);
    }

    pub fn remove(&mut self, guid: &str) -> Option<DecoMetaEntry> {
        self.entries.remove(guid)
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json_str(s: &str) -> Result<Self, serde_json::Error> {
        let mut store: Self = serde_json::from_str(s)?;
        store.sanitize();
        Ok(store)
    }
}
