//! Solo save profile catalog schema (`SaveGames/Profiles/profiles_catalog.json`).

use serde::{Deserialize, Serialize};

pub const PROFILE_CATALOG_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_PROFILE_ID: &str = "default";
pub const MAX_PROFILE_ID_LEN: usize = 48;

const RESERVED_WINDOWS_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validates a filesystem-safe solo profile ID.
pub fn validate_profile_id(id: &str) -> Result<(), &'static str> {
    if id.is_empty() {
        return Err("profile id cannot be empty");
    }
    if id.len() > MAX_PROFILE_ID_LEN {
        return Err("profile id exceeds maximum length of 48 characters");
    }
    if id.contains("..") || id.starts_with('.') || id.ends_with('.') || id.ends_with(' ') {
        return Err("profile id contains invalid path segments");
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("profile id may only contain ASCII letters, digits, '-', and '_'");
    }
    let upper = id.to_ascii_uppercase();
    if RESERVED_WINDOWS_NAMES.contains(&upper.as_str()) {
        return Err("profile id uses a reserved Windows device name");
    }
    Ok(())
}

/// Metadata for a single solo save profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoloProfileEntry {
    pub id: String,
    pub display_name: String,
    pub created_unix_sec: u64,
    pub last_played_unix_sec: u64,
    pub current_location: String,
    pub creative_tainted: bool,
}

impl Default for SoloProfileEntry {
    fn default() -> Self {
        Self {
            id: DEFAULT_PROFILE_ID.to_string(),
            display_name: "Vanilla Save".to_string(),
            created_unix_sec: 0,
            last_played_unix_sec: 0,
            current_location: String::new(),
            creative_tainted: false,
        }
    }
}

/// Catalog of solo save slots persisted outside vanilla `.sav` files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoloProfileCatalog {
    pub schema_version: u32,
    pub active_profile_id: String,
    pub profiles: Vec<SoloProfileEntry>,
}

impl Default for SoloProfileCatalog {
    fn default() -> Self {
        Self {
            schema_version: PROFILE_CATALOG_SCHEMA_VERSION,
            active_profile_id: DEFAULT_PROFILE_ID.to_string(),
            profiles: vec![SoloProfileEntry::default()],
        }
    }
}

impl SoloProfileCatalog {
    /// Ensures `"default"` exists, drops invalid/duplicate IDs, and keeps `active_profile_id` valid.
    pub fn sanitize(&mut self) {
        self.schema_version = PROFILE_CATALOG_SCHEMA_VERSION;
        let mut clean: Vec<SoloProfileEntry> = Vec::with_capacity(self.profiles.len().max(1));
        for mut entry in self.profiles.drain(..) {
            entry.id = entry.id.trim().to_string();
            if validate_profile_id(&entry.id).is_err() {
                continue;
            }
            if clean
                .iter()
                .any(|existing| existing.id.eq_ignore_ascii_case(&entry.id))
            {
                continue;
            }
            entry.display_name = entry.display_name.trim().to_string();
            if entry.display_name.is_empty() {
                entry.display_name = if entry.id == DEFAULT_PROFILE_ID {
                    "Vanilla Save".to_string()
                } else {
                    entry.id.clone()
                };
            }
            clean.push(entry);
        }
        if !clean.iter().any(|e| e.id == DEFAULT_PROFILE_ID) {
            clean.insert(0, SoloProfileEntry::default());
        }
        self.profiles = clean;

        let active = self.active_profile_id.trim();
        if validate_profile_id(active).is_ok()
            && self.profiles.iter().any(|e| e.id == active)
        {
            self.active_profile_id = active.to_string();
        } else {
            self.active_profile_id = DEFAULT_PROFILE_ID.to_string();
        }
    }

    pub fn find_profile(&self, id: &str) -> Option<&SoloProfileEntry> {
        self.profiles.iter().find(|e| e.id == id)
    }

    pub fn find_profile_mut(&mut self, id: &str) -> Option<&mut SoloProfileEntry> {
        self.profiles.iter_mut().find(|e| e.id == id)
    }

    pub fn active_profile(&self) -> Option<&SoloProfileEntry> {
        self.find_profile(&self.active_profile_id)
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json_str(s: &str) -> Result<Self, serde_json::Error> {
        let mut catalog: Self = serde_json::from_str(s)?;
        catalog.sanitize();
        Ok(catalog)
    }
}
