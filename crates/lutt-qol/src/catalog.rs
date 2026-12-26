//! Decoration, clothing, location, and solo save-profile catalog helpers.

use std::fs;
use std::path::{Path, PathBuf};

use lutt_gvas::decode;
use lutt_gvas::lutt_ops::extract_user_summary;
use lutt_qol_schema::game_data::{
    is_known_location, is_valid_clothing_asset_path, is_valid_decoration_class_path,
    is_valid_decoration_style_path, ALL_CLOTHING_ITEM_PATHS, ALL_DECORATION_STYLES,
    CAMPAIGN_LOCATIONS, NON_MAP_LOCATIONS,
};
use lutt_qol_schema::profiles::{validate_profile_id, SoloProfileCatalog, SoloProfileEntry};

use crate::save_router::{atomic_write_bytes, SaveRouterError};
use crate::world_state::now_unix_ms;

pub const PROFILES_DIR_NAME: &str = "Profiles";
pub const PROFILES_CATALOG_FILE: &str = "profiles_catalog.json";
pub const DEFAULT_PROFILE_ID: &str = "default";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSummaryHint {
    pub current_location: String,
    pub unlocked_locations_count: usize,
}

pub fn profiles_root_dir(save_games_dir: &Path) -> PathBuf {
    save_games_dir.join(PROFILES_DIR_NAME)
}

pub fn profiles_catalog_path(save_games_dir: &Path) -> PathBuf {
    profiles_root_dir(save_games_dir).join(PROFILES_CATALOG_FILE)
}

pub fn solo_profile_dir(save_games_dir: &Path, profile_id: &str) -> Result<PathBuf, SaveRouterError> {
    if profile_id.eq_ignore_ascii_case(DEFAULT_PROFILE_ID) {
        return Ok(save_games_dir.to_path_buf());
    }
    if validate_profile_id(profile_id).is_err() {
        return Err(SaveRouterError::InvalidProfileId(profile_id.to_string()));
    }
    Ok(profiles_root_dir(save_games_dir).join(profile_id))
}

pub fn load_profiles_catalog(save_games_dir: &Path) -> Result<SoloProfileCatalog, SaveRouterError> {
    let path = profiles_catalog_path(save_games_dir);
    if !path.is_file() {
        let mut cat = SoloProfileCatalog::default();
        cat.sanitize();
        return Ok(cat);
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| SaveRouterError::Io(format!("read {}: {e}", path.display())))?;
    let mut cat: SoloProfileCatalog = serde_json::from_str(&raw)
        .map_err(|e| SaveRouterError::Catalog(format!("parse {}: {e}", path.display())))?;
    cat.sanitize();
    Ok(cat)
}

pub fn save_profiles_catalog(
    save_games_dir: &Path,
    catalog: &SoloProfileCatalog,
) -> Result<(), SaveRouterError> {
    let path = profiles_catalog_path(save_games_dir);
    let json = serde_json::to_string_pretty(catalog)
        .map_err(|e| SaveRouterError::Catalog(format!("serialize catalog: {e}")))?;
    atomic_write_bytes(&path, json.as_bytes())
}

/// Read-only inspection of `<dir>/user_0.sav` for zone summary metadata.
pub fn read_user_summary_hint(dir: &Path) -> SaveSummaryHint {
    let user_sav = dir.join("user_0.sav");
    let Ok(bytes) = fs::read(&user_sav) else {
        return SaveSummaryHint { current_location: String::new(), unlocked_locations_count: 0 };
    };
    let Ok(gvas) = decode(&bytes) else {
        return SaveSummaryHint { current_location: String::new(), unlocked_locations_count: 0 };
    };
    let summary = extract_user_summary(&gvas);
    SaveSummaryHint {
        current_location: summary.current_location,
        unlocked_locations_count: summary.unlocked_locations.len(),
    }
}

pub fn create_solo_profile(
    save_games_dir: &Path,
    profile_id: &str,
    display_name: &str,
) -> Result<SoloProfileEntry, SaveRouterError> {
    if validate_profile_id(profile_id).is_err() || profile_id.eq_ignore_ascii_case(DEFAULT_PROFILE_ID) {
        return Err(SaveRouterError::InvalidProfileId(profile_id.to_string()));
    }
    let mut cat = load_profiles_catalog(save_games_dir)?;
    if cat.profiles.iter().any(|p| p.id.eq_ignore_ascii_case(profile_id)) {
        return Err(SaveRouterError::ProfileAlreadyExists(profile_id.to_string()));
    }
    let dir = solo_profile_dir(save_games_dir, profile_id)?;
    fs::create_dir_all(&dir)
        .map_err(|e| SaveRouterError::Io(format!("create {}: {e}", dir.display())))?;
    let entry = SoloProfileEntry {
        id: profile_id.to_string(),
        display_name: if display_name.trim().is_empty() {
            profile_id.to_string()
        } else {
            display_name.trim().to_string()
        },
        created_unix_sec: now_unix_ms() / 1000,
        last_played_unix_sec: now_unix_ms() / 1000,
        current_location: String::new(),
        creative_tainted: false,
    };
    cat.profiles.push(entry.clone());
    cat.sanitize();
    save_profiles_catalog(save_games_dir, &cat)?;
    Ok(entry)
}

/// Clone top-level vanilla `SaveGames/*.sav` files (read-only) into a named solo profile.
pub fn clone_default_to_profile(
    save_games_dir: &Path,
    profile_id: &str,
    display_name: &str,
) -> Result<SoloProfileEntry, SaveRouterError> {
    if validate_profile_id(profile_id).is_err() || profile_id.eq_ignore_ascii_case(DEFAULT_PROFILE_ID) {
        return Err(SaveRouterError::InvalidProfileId(profile_id.to_string()));
    }
    let mut cat = load_profiles_catalog(save_games_dir)?;
    if cat.profiles.iter().any(|p| p.id.eq_ignore_ascii_case(profile_id)) {
        return Err(SaveRouterError::ProfileAlreadyExists(profile_id.to_string()));
    }
    let mut files = Vec::new();
    if save_games_dir.is_dir() {
        for ent in fs::read_dir(save_games_dir)
            .map_err(|e| SaveRouterError::Io(format!("read_dir {}: {e}", save_games_dir.display())))?
            .flatten()
        {
            let p = ent.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("sav")) {
                files.push(p);
            }
        }
    }
    if files.is_empty() {
        return Err(SaveRouterError::SourceSaveNotFound(save_games_dir.display().to_string()));
    }
    let dst_dir = solo_profile_dir(save_games_dir, profile_id)?;
    fs::create_dir_all(&dst_dir)
        .map_err(|e| SaveRouterError::Io(format!("create {}: {e}", dst_dir.display())))?;
    for src in &files {
        if let Some(name) = src.file_name() {
            let bytes = fs::read(src)
                .map_err(|e| SaveRouterError::Io(format!("read {}: {e}", src.display())))?;
            atomic_write_bytes(&dst_dir.join(name), &bytes)?;
        }
    }
    let entry = SoloProfileEntry {
        id: profile_id.to_string(),
        display_name: if display_name.trim().is_empty() {
            format!("{profile_id} (Copy)")
        } else {
            display_name.trim().to_string()
        },
        created_unix_sec: now_unix_ms() / 1000,
        last_played_unix_sec: now_unix_ms() / 1000,
        current_location: String::new(),
        creative_tainted: false,
    };
    cat.profiles.push(entry.clone());
    cat.sanitize();
    save_profiles_catalog(save_games_dir, &cat)?;
    Ok(entry)
}

pub fn decoration_style_count() -> usize { ALL_DECORATION_STYLES.len() }
pub fn clothing_item_count() -> usize { ALL_CLOTHING_ITEM_PATHS.len() }
pub fn campaign_location_count() -> usize { CAMPAIGN_LOCATIONS.len() }
pub fn non_map_location_count() -> usize { NON_MAP_LOCATIONS.len() }

pub fn is_valid_decoration_style(path: &str) -> bool { is_valid_decoration_style_path(path) }
pub fn is_valid_decoration_class(path: &str) -> bool { is_valid_decoration_class_path(path) }
pub fn is_valid_clothing_asset(path: &str) -> bool { is_valid_clothing_asset_path(path) }
pub fn is_known_zone(loc_id: &str) -> bool { is_known_location(loc_id) }

/// Derive a short human-readable label from a `DS_*` asset path or name.
pub fn decoration_short_name(style_path: &str) -> String {
    let tail = style_path.rsplit('/').next().unwrap_or(style_path);
    let stem = tail.split('.').next().unwrap_or(tail);
    let stripped = stem.strip_prefix("DS_").unwrap_or(stem);
    stripped.replace('_', " ")
}

/// Insert spaces at camelCase boundaries for cleaner display in the Deco Picker.
pub fn decoration_pretty_name(style_path: &str) -> String {
    let raw = decoration_short_name(style_path);
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len() + 8);
    for i in 0..chars.len() {
        let ch = chars[i];
        if i > 0 && ch.is_ascii_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            if prev.is_ascii_lowercase() || prev.is_ascii_digit() || (prev.is_ascii_uppercase() && next_lower) {
                out.push(' ');
            }
        } else if i > 0 && ch.is_ascii_digit() && chars[i - 1].is_ascii_alphabetic() {
            out.push(' ');
        }
        out.push(ch);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_helpers_cover_game_tables() {
        assert_eq!(decoration_style_count(), 66);
        assert_eq!(clothing_item_count(), 36);
        assert_eq!(decoration_short_name("/Game/Decs/DS_StringLight_Warm.DS_StringLight_Warm"), "StringLight Warm");
        assert_eq!(decoration_pretty_name("/Game/Decs/DS_StringLight_BigBulb.DS_StringLight_BigBulb"), "String Light Big Bulb");
        assert_eq!(decoration_pretty_name("/Game/Decs/DS_Cable_TinselGold.DS_Cable_TinselGold"), "Cable Tinsel Gold");
        assert_eq!(decoration_pretty_name("/Game/Decs/DS_StringLight_RGB.DS_StringLight_RGB"), "String Light RGB");
    }
}
