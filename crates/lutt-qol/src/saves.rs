//! Rolling background `.sav` ZIP backups and main-menu solo profile management.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use lutt_gvas::{decode, GVAS_MAGIC};
use lutt_qol_schema::{SoloProfileCatalog, MAX_BACKUP_KEEP_COUNT};
use lutt_ue5::EngineGlobals;

use crate::bridge::host_bridge;
use crate::catalog;
use crate::config_store;
use crate::runtime::logger;
use crate::runtime::win32;
use crate::runtime::zip_backup::{dos_time_date, ZipStoreWriter};
use crate::save_router;
use crate::world_state;

const BACKUPS_DIR_NAME: &str = "Backups";
const FILE_SHARE_ALL: u32 = 0x0000_0007; // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
const DEBOUNCE_SECS: f32 = 2.5;
const MIN_SETTLE_DELAY: Duration = Duration::from_millis(250);

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static BACKUP_SEQ: AtomicU64 = AtomicU64::new(1);
static WORKER: OnceLock<Mutex<Option<BackupWorkerHandle>>> = OnceLock::new();
static STATE: OnceLock<Mutex<SavesState>> = OnceLock::new();

#[derive(Default)]
struct SavesState {
    data_dir: PathBuf,
    dirty_since_secs: Option<f32>,
    elapsed_since_last_backup_secs: f32,
    last_observed_fingerprint: Vec<(String, u64, u64)>,
}

struct WorkerQueue {
    stop: bool,
    pending_reason: Option<String>,
}

struct BackupWorkerHandle {
    queue: Arc<(Mutex<WorkerQueue>, Condvar)>,
    join: JoinHandle<()>,
}

fn state_lock() -> &'static Mutex<SavesState> {
    STATE.get_or_init(|| Mutex::new(SavesState::default()))
}

fn worker_lock() -> &'static Mutex<Option<BackupWorkerHandle>> {
    WORKER.get_or_init(|| Mutex::new(None))
}

fn backups_dir() -> PathBuf {
    let dir = state_lock()
        .lock()
        .map(|s| s.data_dir.clone())
        .unwrap_or_default();
    let base = if dir.as_os_str().is_empty() {
        config_store::data_dir()
    } else {
        dir
    };
    base.join(BACKUPS_DIR_NAME)
}

fn is_main_menu_active() -> bool {
    let loc = world_state::current_location_id();
    (loc.eq_ignore_ascii_case("Home_Int_MENU") || loc.eq_ignore_ascii_case("MainMenu"))
        && !world_state::is_local_loading_screen()
}

pub fn init(globals: &'static EngineGlobals, data_dir: &Path) {
    let _ = GLOBALS.set(globals);
    if let Ok(mut st) = state_lock().lock() {
        st.data_dir = data_dir.to_path_buf();
        st.dirty_since_secs = None;
        st.elapsed_since_last_backup_secs = 0.0;
        st.last_observed_fingerprint = snapshot_save_fingerprint(&save_router::active_save_dir());
    }
    let _ = fs::create_dir_all(data_dir.join(BACKUPS_DIR_NAME));
    INITIALIZED.store(true, Ordering::Release);
    spawn_backup_worker();
}

pub fn on_engine_tick(dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !INITIALIZED.load(Ordering::Acquire) {
            return;
        }
        let cfg = config_store::qol_snapshot().saves;
        if !cfg.rolling_backup_enabled {
            return;
        }
        let safe_dt = world_state::sanitize_dt(dt, 0.25);
        let interval_secs = (cfg.rolling_backup_interval_mins.max(1) as f32) * 60.0;
        let mut reason_to_enqueue = None;
        if let Ok(mut st) = state_lock().lock() {
            st.elapsed_since_last_backup_secs += safe_dt;
            if let Some(dirty_secs) = st.dirty_since_secs.as_mut() {
                *dirty_secs += safe_dt;
                if *dirty_secs >= DEBOUNCE_SECS {
                    st.dirty_since_secs = None;
                    st.elapsed_since_last_backup_secs = 0.0;
                    reason_to_enqueue = Some("autosave".to_string());
                }
            } else if st.elapsed_since_last_backup_secs >= interval_secs {
                let fp = snapshot_save_fingerprint(&save_router::active_save_dir());
                if fp != st.last_observed_fingerprint && !fp.is_empty() {
                    st.last_observed_fingerprint = fp;
                    st.dirty_since_secs = Some(0.0);
                } else {
                    st.elapsed_since_last_backup_secs = 0.0;
                }
            }
        }
        if let Some(reason) = reason_to_enqueue {
            enqueue_backup_reason(reason);
        }
    }));
}

pub fn shutdown() {
    INITIALIZED.store(false, Ordering::Release);
    let handle = worker_lock().lock().ok().and_then(|mut slot| slot.take());
    if let Some(wh) = handle {
        let (lock, cv) = &*wh.queue;
        if let Ok(mut q) = lock.lock() {
            q.stop = true;
            cv.notify_all();
        }
        let _ = wh.join.join();
    }
}

fn spawn_backup_worker() {
    let Ok(mut slot) = worker_lock().lock() else {
        return;
    };
    if slot.is_some() {
        return;
    }
    let queue = Arc::new((
        Mutex::new(WorkerQueue { stop: false, pending_reason: None }),
        Condvar::new(),
    ));
    let q_clone = Arc::clone(&queue);
    let Ok(join) = thread::Builder::new()
        .name("lutt-save-backup".to_string())
        .spawn(move || {
            let _ = catch_unwind(AssertUnwindSafe(|| backup_worker_loop(q_clone)));
        })
    else {
        return;
    };
    *slot = Some(BackupWorkerHandle { queue, join });
}

fn enqueue_backup_reason(reason: String) {
    let Ok(slot) = worker_lock().lock() else {
        return;
    };
    if let Some(ref wh) = *slot {
        let (lock, cv) = &*wh.queue;
        if let Ok(mut q) = lock.lock() {
            q.pending_reason = Some(reason);
            cv.notify_one();
        }
    }
}

fn backup_worker_loop(queue: Arc<(Mutex<WorkerQueue>, Condvar)>) {
    let (lock, cv) = &*queue;
    loop {
        let reason = {
            let Ok(mut q) = lock.lock() else { return };
            while q.pending_reason.is_none() && !q.stop {
                q = match cv.wait(q) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
            if q.stop {
                return;
            }
            q.pending_reason.take()
        };
        if let Some(r) = reason {
            let save_dir = save_router::active_save_dir();
            if wait_for_save_settle(&save_dir) {
                match write_verified_backup_zip(&save_dir, &backups_dir(), &r, keep_cap()) {
                    Ok(path) => logger::info("SAVES", &format!("backup created: {path}")),
                    Err(e) => logger::warn("SAVES", &format!("backup skipped: {e}")),
                }
            }
        }
    }
}

fn keep_cap() -> usize {
    let cfg = config_store::qol_snapshot().saves;
    cfg.rolling_backup_keep_count.clamp(1, MAX_BACKUP_KEEP_COUNT) as usize
}

fn snapshot_save_fingerprint(save_dir: &Path) -> Vec<(String, u64, u64)> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(save_dir) else {
        return out;
    };
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() || !is_sav_file(&p) {
            continue;
        }
        let Ok(meta) = ent.metadata() else { continue };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            out.push((name.to_string(), meta.len(), mtime));
        }
    }
    out.sort();
    out
}

fn is_sav_file(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("sav"))
}

fn wait_for_save_settle(save_dir: &Path) -> bool {
    let fp1 = snapshot_save_fingerprint(save_dir);
    if fp1.is_empty() {
        return false;
    }
    thread::sleep(MIN_SETTLE_DELAY);
    let fp2 = snapshot_save_fingerprint(save_dir);
    !fp2.is_empty() && fp1 == fp2
}

/// Validates GVAS magic header, trailing four zero bytes, and full decodeability.
pub fn validate_sav_bytes(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 8 {
        return Err("save file too short".to_string());
    }
    if bytes[..4] != GVAS_MAGIC {
        return Err("missing GVAS header magic".to_string());
    }
    if bytes[bytes.len() - 4..] != [0, 0, 0, 0] {
        return Err("missing GVAS zero trailer".to_string());
    }
    decode(bytes).map(|_| ()).map_err(|e| format!("GVAS decode failed: {e}"))
}

fn read_shared_file(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut f = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_ALL)
        .open(path)?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(buf)
}

fn sanitize_slug(raw: &str, fallback: &str, max_len: usize) -> String {
    let mut out = String::new();
    let mut last_sep = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_sep = false;
        } else if (ch == '-' || ch == '_' || ch == ' ') && !last_sep && !out.is_empty() {
            out.push('_');
            last_sep = true;
        }
        if out.len() >= max_len {
            break;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn write_verified_backup_zip(
    save_dir: &Path,
    out_dir: &Path,
    reason: &str,
    max_keep: usize,
) -> Result<String, String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create backups dir: {e}"))?;
    let mut sav_paths = Vec::new();
    let rd = fs::read_dir(save_dir).map_err(|e| format!("read save dir: {e}"))?;
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_file() && is_sav_file(&p) {
            sav_paths.push(p);
        }
    }
    sav_paths.sort();
    if sav_paths.is_empty() {
        return Err("no .sav files found to back up".to_string());
    }

    let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(sav_paths.len());
    for p in sav_paths {
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "invalid .sav filename".to_string())?
            .to_string();
        let bytes = read_shared_file(&p).map_err(|e| format!("read {name}: {e}"))?;
        validate_sav_bytes(&bytes).map_err(|e| format!("{name}: {e}"))?;
        entries.push((name, bytes));
    }

    let now_sec = world_state::now_unix_ms() / 1000;
    let seq = BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
    let safe_reason = sanitize_slug(reason, "manual", 24);
    let file_name = format!("backup_{now_sec}_{seq:04}_{safe_reason}.zip");
    let final_path = out_dir.join(&file_name);
    let tmp_path = out_dir.join(format!("{file_name}.tmp.{}", win32::current_process_id()));

    let (dos_t, dos_d) = dos_time_date(2026, 12, 25, 12, 0, 0);
    {
        let f = File::create(&tmp_path).map_err(|e| format!("create temp zip: {e}"))?;
        let mut zw = ZipStoreWriter::new(f);
        for (name, bytes) in &entries {
            zw.add_file(name, bytes, dos_t, dos_d)
                .map_err(|e| format!("zip add {name}: {e}"))?;
        }
        let f = zw.finish().map_err(|e| format!("zip finish: {e}"))?;
        f.sync_all().map_err(|e| format!("zip sync: {e}"))?;
    }
    win32::replace_file_atomic(&tmp_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("atomic zip move: {e}")
    })?;

    prune_old_backups(out_dir, max_keep.clamp(1, MAX_BACKUP_KEEP_COUNT as usize));
    Ok(final_path.display().to_string())
}

fn list_backup_files(out_dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(rd) = fs::read_dir(out_dir) else {
        return files;
    };
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            files.push(p);
        }
    }
    files.sort();
    files
}

fn prune_old_backups(out_dir: &Path, max_keep: usize) {
    let files = list_backup_files(out_dir);
    if files.len() <= max_keep {
        return;
    }
    let remove_count = files.len() - max_keep;
    for old in &files[..remove_count] {
        let _ = fs::remove_file(old);
    }
}

pub fn trigger_backup_now(reason: &str) -> Result<String, String> {
    let save_dir = save_router::active_save_dir();
    let out_dir = backups_dir();
    write_verified_backup_zip(&save_dir, &out_dir, reason, keep_cap())
}

pub fn backup_count() -> usize {
    list_backup_files(&backups_dir()).len()
}

pub fn list_profiles() -> SoloProfileCatalog {
    let save_games = save_router::resolve_save_games_dir();
    catalog::load_profiles_catalog(&save_games).unwrap_or_default()
}

pub fn create_solo_profile(display_name: &str) -> Result<String, String> {
    let clean_name = display_name.trim();
    if clean_name.is_empty() {
        return Err("Enter a name for the new save profile.".to_string());
    }
    let save_games = save_router::resolve_save_games_dir();
    let base_slug = sanitize_slug(clean_name, "slot", 36);
    let existing = catalog::load_profiles_catalog(&save_games).map_err(|e| e.to_string())?;
    let mut candidate = base_slug.clone();
    let mut n = 2u32;
    while candidate.eq_ignore_ascii_case(catalog::DEFAULT_PROFILE_ID)
        || existing.profiles.iter().any(|p| p.id.eq_ignore_ascii_case(&candidate))
    {
        candidate = format!("{base_slug}_{n}");
        n += 1;
    }
    let entry = catalog::create_solo_profile(&save_games, &candidate, clean_name)
        .map_err(|e| e.to_string())?;
    Ok(entry.id)
}

pub fn switch_solo_profile(profile_id: &str) -> Result<(), String> {
    if !is_main_menu_active() {
        return Err("Switch solo save profiles from the Main Menu.".to_string());
    }
    if !host_bridge().can_switch_solo_profiles() {
        return Err("Profile switching is unavailable right now.".to_string());
    }
    let save_games = save_router::resolve_save_games_dir();
    let mut cat = catalog::load_profiles_catalog(&save_games).map_err(|e| e.to_string())?;
    let target = profile_id.trim();
    if !cat.profiles.iter().any(|p| p.id == target) {
        return Err(format!("Unknown save profile '{target}'."));
    }
    save_router::set_solo_profile((target != catalog::DEFAULT_PROFILE_ID).then_some(target))
        .map_err(|e| e.to_string())?;
    cat.active_profile_id = target.to_string();
    cat.sanitize();
    catalog::save_profiles_catalog(&save_games, &cat).map_err(|e| e.to_string())?;
    config_store::update_qol(|c| {
        c.saves.active_solo_profile = target.to_string();
    })?;
    if let Some(g) = GLOBALS.get().copied() {
        let _ = save_router::reload_game_instance_saves(g);
    }
    if let Ok(mut st) = state_lock().lock() {
        st.last_observed_fingerprint = snapshot_save_fingerprint(&save_router::active_save_dir());
        st.dirty_since_secs = None;
    }
    logger::info("SAVES", &format!("switched solo profile to {target}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lutt_gvas::{encode, CustomVersion, GvasFile, GvasHeader, GvasString};

    fn make_valid_gvas_bytes() -> Vec<u8> {
        let file = GvasFile {
            header: GvasHeader {
                save_game_file_version: 3,
                package_version_ue4: 522,
                package_version_ue5: 1012,
                engine_major: 5,
                engine_minor: 4,
                engine_patch: 4,
                engine_changelist: 35_576_357,
                engine_branch: GvasString::new("++UE5+Release-5.4"),
                custom_version_format: 3,
                custom_versions: Vec::<CustomVersion>::new(),
                save_game_class_name: GvasString::new("/Script/Engine.SaveGame"),
                header_prefix_byte: 0,
            },
            properties: Vec::new(),
            trailer: vec![0, 0, 0, 0],
        };
        encode(&file)
    }

    #[test]
    fn backup_validation_cap_and_profile_menu_guard() {
        let _guard = crate::ui_core::UI_TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("lutt_saves_test_{}", win32::current_process_id()));
        let _ = fs::remove_dir_all(&root);
        let save_dir = root.join("SaveGames");
        let data_dir = root.join("Data");
        fs::create_dir_all(&save_dir).unwrap();
        config_store::init(&data_dir);
        let valid = make_valid_gvas_bytes();
        assert!(validate_sav_bytes(&valid).is_ok());
        assert!(validate_sav_bytes(b"BAD!0000").is_err());
        let mut no_trailer = valid.clone();
        no_trailer.truncate(no_trailer.len() - 4);
        assert!(validate_sav_bytes(&no_trailer).is_err());
        let mut bad_trailer = valid.clone();
        if let Some(last) = bad_trailer.last_mut() {
            *last = 0xFF;
        }
        assert!(validate_sav_bytes(&bad_trailer).is_err());

        fs::write(save_dir.join("user_0.sav"), &valid).unwrap();
        let out_dir = data_dir.join("Backups");
        for i in 0..17 {
            let _ = write_verified_backup_zip(&save_dir, &out_dir, &format!("run_{i}"), 15).unwrap();
        }
        assert_eq!(list_backup_files(&out_dir).len(), 15);

        save_router::set_save_games_dir_override(Some(save_dir.clone()));
        world_state::set_current_location("Suburb01");
        let id = create_solo_profile("Winter Run!").unwrap();
        assert_eq!(id, "winter_run");
        assert!(switch_solo_profile(&id).is_err());
        world_state::set_current_location("MainMenu");
        switch_solo_profile(&id).unwrap();
        assert_eq!(list_profiles().active_profile_id, "winter_run");
        let _ = switch_solo_profile("default");
        save_router::set_save_games_dir_override(None);
        let _ = fs::remove_dir_all(&root);
    }
}
