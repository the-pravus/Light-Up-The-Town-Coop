//! Pre-flight safety operations: streaming file SHA-256, edition marker scanning,
//! legacy UE4SS mod / loader detection & non-destructive move to `_disabled_mods/`,
//! and read-only solo-save `.zip` backup to `%LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\Backups\`.

use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::sha256::{to_hex_lower, Sha256};
use crate::win32;
use crate::zip_writer::{dos_time_date, ZipStoreWriter};

pub const EDITION_MARKER_PREFIX: &[u8] = b"LUTT_MOD_EDITION=";
pub const COOP_EDITION: &str = "coop";

const LEGACY_REL_PATHS: &[&str] = &[
    r"LightUpTheTown\Binaries\Win64\dwmapi.dll",
    r"LightUpTheTown\Binaries\Win64\xinput1_3.dll",
    r"LightUpTheTown\Binaries\Win64\ue4ss",
    r"LightUpTheTown\Binaries\Win64\Mods",
    r"ue4ss",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExistingDllKind {
    None,
    Coop { version: String },
    OtherEdition { edition: String, version: String },
    ThirdParty,
}

impl ExistingDllKind {
    pub fn as_json_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Coop { .. } => "coop",
            Self::OtherEdition { .. } => "other_edition",
            Self::ThirdParty => "third_party",
        }
    }

    pub fn edition_label(&self) -> Option<String> {
        match self {
            Self::Coop { version } => Some(format!("{COOP_EDITION}:{version}")),
            Self::OtherEdition { edition, version } => Some(format!("{edition}:{version}")),
            Self::None | Self::ThirdParty => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyModItem {
    pub rel_path: PathBuf,
    pub full_path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyMoveReport {
    pub archive_dir: PathBuf,
    pub moved_rel_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveBackupReport {
    pub zip_path: PathBuf,
    pub file_count: usize,
    pub total_bytes: u64,
}

/// Inspect raw DLL bytes for the embedded `LUTT_MOD_EDITION=<edition>:<ver>` marker.
pub fn detect_dll_edition_bytes(bytes: &[u8]) -> ExistingDllKind {
    let mut start = 0usize;
    while start + EDITION_MARKER_PREFIX.len() <= bytes.len() {
        let Some(rel) = bytes[start..]
            .windows(EDITION_MARKER_PREFIX.len())
            .position(|w| w == EDITION_MARKER_PREFIX)
        else {
            break;
        };
        let val_start = start + rel + EDITION_MARKER_PREFIX.len();
        let mut val_end = val_start;
        while val_end < bytes.len() && val_end - val_start < 96 {
            let b = bytes[val_end];
            if b == 0 || b == b'\n' || b == b'\r' || b == b' ' {
                break;
            }
            if !b.is_ascii_graphic() {
                val_end = val_start;
                break;
            }
            val_end += 1;
        }
        if val_end > val_start {
            let raw = String::from_utf8_lossy(&bytes[val_start..val_end]);
            let (edition, version) = match raw.split_once(':') {
                Some((ed, ver)) if !ed.is_empty() && !ver.is_empty() => (ed.trim(), ver.trim()),
                _ => (raw.trim(), "unknown"),
            };
            if edition.eq_ignore_ascii_case(COOP_EDITION) {
                return ExistingDllKind::Coop {
                    version: version.to_string(),
                };
            }
            if !edition.is_empty() {
                return ExistingDllKind::OtherEdition {
                    edition: edition.to_string(),
                    version: version.to_string(),
                };
            }
        }
        start = val_start + 1;
    }
    ExistingDllKind::ThirdParty
}

/// Read an existing `winhttp.dll` (if present) and classify its edition marker.
pub fn detect_dll_edition_file(path: &Path) -> io::Result<ExistingDllKind> {
    if !path.is_file() {
        return Ok(ExistingDllKind::None);
    }
    let bytes = fs::read(path)?;
    Ok(detect_dll_edition_bytes(&bytes))
}

/// Compute streaming lowercase SHA-256 hex digest of a file (64 KiB chunks).
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(to_hex_lower(&hasher.finalize()))
}

fn local_app_data() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\AppData\Local"))
}

pub fn default_save_dir() -> PathBuf {
    local_app_data()
        .join("LightUpTheTown")
        .join("Saved")
        .join("SaveGames")
}

pub fn default_backup_dir() -> PathBuf {
    local_app_data()
        .join("LightUpTheTown")
        .join("Saved")
        .join("CoopMod")
        .join("Backups")
}

pub fn default_coop_saves_dir() -> PathBuf {
    default_save_dir().join("Coop")
}

/// Detect legacy UE4SS mod / loader remnants inside `game_dir`.
pub fn detect_legacy_mods(game_dir: &Path) -> Vec<LegacyModItem> {
    let mut found = Vec::new();
    for rel in LEGACY_REL_PATHS {
        let rel_path = PathBuf::from(rel);
        let full_path = game_dir.join(&rel_path);
        if full_path.exists() {
            found.push(LegacyModItem {
                is_dir: full_path.is_dir(),
                rel_path,
                full_path,
            });
        }
    }
    found
}

/// Move all detected legacy remnants into `<game_dir>\_disabled_mods\<timestamp>\`,
/// preserving their relative paths. NEVER deletes any user files.
pub fn disable_legacy_mods(game_dir: &Path, timestamp: &str) -> io::Result<Option<LegacyMoveReport>> {
    let items = detect_legacy_mods(game_dir);
    if items.is_empty() {
        return Ok(None);
    }

    let disabled_root = game_dir.join("_disabled_mods");
    let mut archive_dir = disabled_root.join(timestamp);
    let mut suffix = 1u32;
    while archive_dir.exists() {
        archive_dir = disabled_root.join(format!("{timestamp}_{suffix}"));
        suffix += 1;
    }
    fs::create_dir_all(&archive_dir)?;

    let mut moved = Vec::with_capacity(items.len());
    for item in items {
        let dest = archive_dir.join(&item.rel_path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        win32::move_path(&item.full_path, &dest)?;
        moved.push(item.rel_path);
    }

    Ok(Some(LegacyMoveReport {
        archive_dir,
        moved_rel_paths: moved,
    }))
}

fn collect_sav_files(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            // Never recurse into CoopMod, SaveGames/Coop, or _guest_cache folders.
            let name = entry.file_name();
            if name.eq_ignore_ascii_case("CoopMod")
                || name.eq_ignore_ascii_case("Coop")
                || name.eq_ignore_ascii_case("_guest_cache")
            {
                continue;
            }
            collect_sav_files(root, &path, out)?;
        } else if file_type.is_file() {
            let is_sav = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("sav"))
                .unwrap_or(false);
            if is_sav {
                let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
                out.push((rel, path));
            }
        }
    }
    Ok(())
}

/// Create a timestamped PKZIP Store backup of all `*.sav` files in `save_dir`
/// inside `backup_dir/solo_backup_<timestamp>.zip`. Opens source saves strictly
/// read-only and writes the archive atomically.
pub fn backup_solo_saves(
    save_dir: &Path,
    backup_dir: &Path,
    timestamp: &str,
) -> io::Result<Option<SaveBackupReport>> {
    if !save_dir.is_dir() {
        return Ok(None);
    }

    let mut files = Vec::new();
    collect_sav_files(save_dir, save_dir, &mut files)?;
    if files.is_empty() {
        return Ok(None);
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    fs::create_dir_all(backup_dir)?;
    let mut zip_path = backup_dir.join(format!("solo_backup_{timestamp}.zip"));
    let mut suffix = 1u32;
    while zip_path.exists() {
        zip_path = backup_dir.join(format!("solo_backup_{timestamp}_{suffix}.zip"));
        suffix += 1;
    }

    let tmp_path = backup_dir.join(format!(
        "{}.tmp.{}",
        zip_path.file_name().and_then(|n| n.to_str()).unwrap_or("backup.zip"),
        std::process::id()
    ));

    let lt = win32::local_time();
    let (dos_time, dos_date) = dos_time_date(lt.year, lt.month, lt.day, lt.hour, lt.minute, lt.second);

    let mut total_bytes = 0u64;
    let write_res = (|| -> io::Result<()> {
        let out_file = File::create(&tmp_path)?;
        let mut zw = ZipStoreWriter::new(out_file);
        for (rel, full) in &files {
            let bytes = fs::read(full)?;
            total_bytes += bytes.len() as u64;
            let entry_name = rel.to_string_lossy();
            zw.add_file(&entry_name, &bytes, dos_time, dos_date)?;
        }
        let finished = zw.finish()?;
        finished.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = win32::atomic_replace_file(&tmp_path, &zip_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(Some(SaveBackupReport {
        zip_path,
        file_count: files.len(),
        total_bytes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_coop_saves_dir_matches_save_games_coop_layout() {
        let dir = default_coop_saves_dir();
        assert_eq!(dir, default_save_dir().join("Coop"));
    }
}
