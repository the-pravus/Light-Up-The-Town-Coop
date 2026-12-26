//! Thread-safe shared store and atomic TOML persistence for QoL and Creative configs.

use core::sync::atomic::{AtomicU64, Ordering};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::{CreativeConfig, QolConfig};

use crate::runtime::{logger, win32};

struct StoreInner {
    data_dir: PathBuf,
    qol: QolConfig,
    creative: CreativeConfig,
    initialized: bool,
}

impl Default for StoreInner {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::new(),
            qol: QolConfig::default(),
            creative: CreativeConfig::default(),
            initialized: false,
        }
    }
}

static STORE: OnceLock<Mutex<StoreInner>> = OnceLock::new();
static QOL_REV: AtomicU64 = AtomicU64::new(1);
static CREATIVE_REV: AtomicU64 = AtomicU64::new(1);
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn lock_store() -> &'static Mutex<StoreInner> {
    STORE.get_or_init(|| Mutex::new(StoreInner::default()))
}

pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pid = win32::current_process_id();
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{pid}.{seq}"));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    win32::replace_file_atomic(&tmp, path)
}

pub fn init(data_dir: &Path) {
    let _ = fs::create_dir_all(data_dir);
    let qol_path = data_dir.join("qol.toml");
    let creative_path = data_dir.join("creative.toml");

    let mut qol = match fs::read_to_string(&qol_path) {
        Ok(raw) => match QolConfig::from_toml_str(&raw) {
            Ok(c) => c,
            Err(e) => {
                logger::warn("CONFIG_STORE", &format!("qol.toml parse failed ({e}); using defaults"));
                QolConfig::default()
            }
        },
        Err(_) => QolConfig::default(),
    };
    qol.sanitize();

    let mut creative = match fs::read_to_string(&creative_path) {
        Ok(raw) => match CreativeConfig::from_toml_str(&raw) {
            Ok(c) => c,
            Err(e) => {
                logger::warn("CONFIG_STORE", &format!("creative.toml parse failed ({e}); using defaults"));
                CreativeConfig::default()
            }
        },
        Err(_) => CreativeConfig::default(),
    };
    creative.sanitize();

    if let Ok(mut st) = lock_store().lock() {
        st.data_dir = data_dir.to_path_buf();
        st.qol = qol;
        st.creative = creative;
        st.initialized = true;
    }
    QOL_REV.fetch_add(1, Ordering::Release);
    CREATIVE_REV.fetch_add(1, Ordering::Release);
}

pub fn data_dir() -> PathBuf {
    lock_store()
        .lock()
        .map(|s| s.data_dir.clone())
        .unwrap_or_default()
}

pub fn qol_revision() -> u64 {
    QOL_REV.load(Ordering::Acquire)
}

pub fn creative_revision() -> u64 {
    CREATIVE_REV.load(Ordering::Acquire)
}

pub fn qol_snapshot() -> QolConfig {
    lock_store()
        .lock()
        .map(|s| s.qol.clone())
        .unwrap_or_default()
}

pub fn creative_snapshot() -> CreativeConfig {
    lock_store()
        .lock()
        .map(|s| s.creative.clone())
        .unwrap_or_default()
}

pub fn update_qol<F: FnOnce(&mut QolConfig)>(f: F) -> Result<QolConfig, String> {
    let (cfg, path, initialized) = {
        let mut st = lock_store().lock().map_err(|_| "config store poisoned".to_string())?;
        f(&mut st.qol);
        st.qol.sanitize();
        (st.qol.clone(), st.data_dir.join("qol.toml"), st.initialized)
    };
    QOL_REV.fetch_add(1, Ordering::Release);
    if initialized && !path.as_os_str().is_empty() {
        let text = cfg.to_toml_string().map_err(|e| format!("qol serialize: {e}"))?;
        atomic_write_bytes(&path, text.as_bytes()).map_err(|e| format!("qol write: {e}"))?;
    }
    Ok(cfg)
}

pub fn update_creative<F: FnOnce(&mut CreativeConfig)>(f: F) -> Result<CreativeConfig, String> {
    let (cfg, path, initialized) = {
        let mut st = lock_store().lock().map_err(|_| "config store poisoned".to_string())?;
        f(&mut st.creative);
        st.creative.sanitize();
        (st.creative.clone(), st.data_dir.join("creative.toml"), st.initialized)
    };
    CREATIVE_REV.fetch_add(1, Ordering::Release);
    if initialized && !path.as_os_str().is_empty() {
        let text = cfg.to_toml_string().map_err(|e| format!("creative serialize: {e}"))?;
        atomic_write_bytes(&path, text.as_bytes()).map_err(|e| format!("creative write: {e}"))?;
    }
    Ok(cfg)
}

pub fn is_active_profile_creative_tainted() -> bool {
    let profile = qol_snapshot().saves.active_solo_profile;
    creative_snapshot().is_profile_tainted(&profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_store_roundtrip_and_revision_bump() {
        let _guard = crate::ui_core::UI_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("lutt_cfg_store_test_{}", win32::current_process_id()));
        let _ = fs::remove_dir_all(&dir);
        init(&dir);
        let r0 = qol_revision();
        let updated = update_qol(|c| {
            c.display.fps_cap = 60;
            c.display.main_menu_fps_cap = 30;
        })
        .expect("update_qol");
        assert_eq!(updated.display.fps_cap, 60);
        assert!(qol_revision() > r0);
        assert!(dir.join("qol.toml").exists());

        let c0 = creative_revision();
        let cu = update_creative(|c| {
            c.mark_profile_tainted("default");
        })
        .expect("update_creative");
        assert!(cu.is_profile_tainted("default"));
        assert!(creative_revision() > c0);
        assert!(is_active_profile_creative_tainted());
        let _ = fs::remove_dir_all(&dir);
    }
}
