//! Dual-defense UE 5.4.4 save-isolation hooks (`ProcessEvent` + `FGenericSaveGameSystem::GetSaveGamePath`),
//! `UpdateUserOptionWithNewValue` live reflection mirror, and game-thread native save flush.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::OnceLock;

use lutt_ue5::{
    find_function_on_class, global_name_pool, is_engine_ready, is_readable_range, EngineGlobals,
    FMemory, FUObjectArray, UeFString, UObject,
};

use crate::logger;
use crate::sync::save_isolation::{
    active_rel_prefix, is_coop_save_active, record_flush_completed, resolve_save_games_dir,
};

pub use lutt_qol::save_router::{install_save_path_guard, scan_get_save_game_path_va};

thread_local! {
    static IN_MOD_SAVE_READ: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}

/// Verified RVA of `FGenericSaveGameSystem::GetSaveGamePath` in `LightUpTheTown-Win64-Shipping.exe`.
pub const GET_SAVE_GAME_PATH_EXPECTED_RVA: usize = 0x03a1_ca80;

/// Verified 1-of-1 unique AOB for `FGenericSaveGameSystem::GetSaveGamePath`
/// (RIP-relative `LEA RDX` at offset +42 points to UTF-16LE `L"%sSaveGames/%s.sav"`).
pub const GET_SAVE_GAME_PATH_AOB: &str =
    "48 89 5C 24 08 57 48 83 EC 20 49 8B F8 48 8B DA E8 ?? ?? ?? ?? \
     83 78 08 00 74 05 4C 8B 00 EB 07 4C 8D 05 ?? ?? ?? ?? 4C 8B CF \
     48 8D 15 ?? ?? ?? ?? 48 8B CB E8 ?? ?? ?? ?? 48 8B C3";

type FnRawProcessEvent = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

#[derive(Debug, Clone, Copy, Default)]
pub struct FlushDetails {
    pub flushed_game_instance: bool,
    pub flushed_decorations: bool,
}

static SYNC_GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static ORIG_GET_SAVE_GAME_PATH: AtomicUsize = AtomicUsize::new(0);
static HOOKED_GET_SAVE_GAME_PATH_VA: AtomicUsize = AtomicUsize::new(0);
static HOOKED_GET_SAVE_GAME_PATH_RVA: AtomicUsize = AtomicUsize::new(0);
static GAME_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static PENDING_GT_FLUSH: AtomicBool = AtomicBool::new(false);
static LAST_GT_FLUSH_DONE_SEQ: AtomicU32 = AtomicU32::new(0);

/// Store `EngineGlobals`.
/// `lutt_qol::save_router` owns the single `FGenericSaveGameSystem::GetSaveGamePath` MinHook detour.
pub fn init(globals: &'static EngineGlobals) {
    let _ = SYNC_GLOBALS.set(globals);
    logger::info(
        "SAVE_ISO_HOOK",
        &format!(
            "delegated_to=lutt_qol::save_router installed={} rva={:?}",
            is_save_path_guard_installed(),
            save_path_guard_rva().map(|r| format!("0x{r:x}"))
        ),
    );
}

/// Clear cached game thread ID (`lutt_qol::save_router` removes the detour on shutdown).
pub fn shutdown() {
    ORIG_GET_SAVE_GAME_PATH.store(0, Ordering::Release);
    HOOKED_GET_SAVE_GAME_PATH_VA.store(0, Ordering::Release);
    HOOKED_GET_SAVE_GAME_PATH_RVA.store(0, Ordering::Release);
    GAME_THREAD_ID.store(0, Ordering::Release);
}

pub fn is_save_path_guard_installed() -> bool {
    lutt_qol::save_router::is_save_path_guard_installed()
}

pub fn save_path_guard_rva() -> Option<usize> {
    lutt_qol::save_router::save_path_guard_rva()
}

/// Optional per-tick hook (records UE game thread ID and drains any deferred flush requests).
pub fn on_engine_tick() {
    let tid = unsafe { GetCurrentThreadId() };
    GAME_THREAD_ID.store(tid, Ordering::Relaxed);
    if PENDING_GT_FLUSH.swap(false, Ordering::AcqRel) {
        if let Some(g) = SYNC_GLOBALS.get().copied() {
            let _ = invoke_native_coop_flush(g);
        }
        LAST_GT_FLUSH_DONE_SEQ.fetch_add(1, Ordering::Release);
    }
}

/// Save routing and `UpdateUserOptionWithNewValue` mirroring are handled by
/// `lutt_qol::save_router::on_process_event` so only one hook path intercepts saves.
pub fn on_process_event(_obj: *mut c_void, _func: *mut c_void, _parms: *mut c_void) -> bool {
    // Layer 1 save routing and UpdateUserOptionWithNewValue mirroring are owned by
    // `lutt_qol::save_router::on_process_event` so only one hook path intercepts saves.
    false
}

/// Safely flush active co-op world via native `GameInstance_LUTT_C::SaveGame()` and
/// `Gamemode_HolidayDefault_C::SaveAllDecorations()` while `COOP_SAVE_ACTIVE == true`.
///
/// Only calls UE `ProcessEvent` on the game thread (or requests a game-thread flush if
/// called off-thread while `on_engine_tick` is active).
pub fn invoke_native_coop_flush(globals: &EngineGlobals) -> Result<FlushDetails, String> {
    if !is_coop_save_active() {
        return Ok(FlushDetails::default());
    }
    if !is_engine_ready(globals) || globals.process_event == 0 || globals.guobject_array == 0 {
        return Ok(FlushDetails::default());
    }

    let gt_id = GAME_THREAD_ID.load(Ordering::Relaxed);
    let cur_tid = unsafe { GetCurrentThreadId() };
    if gt_id != 0 && cur_tid != gt_id {
        let before = LAST_GT_FLUSH_DONE_SEQ.load(Ordering::Acquire);
        PENDING_GT_FLUSH.store(true, Ordering::Release);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < deadline {
            if LAST_GT_FLUSH_DONE_SEQ.load(Ordering::Acquire) != before {
                return Ok(FlushDetails {
                    flushed_game_instance: true,
                    flushed_decorations: true,
                });
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        return Ok(FlushDetails::default());
    }

    let mut details = FlushDetails::default();
    unsafe {
        let Some(pool) = global_name_pool(globals) else {
            return Ok(details);
        };
        if !is_readable_range(globals.guobject_array, size_of::<FUObjectArray>()) {
            return Ok(details);
        }
        let array = &*(globals.guobject_array as *const FUObjectArray);
        let pe: FnRawProcessEvent = core::mem::transmute(globals.process_event);

        // Call raw ProcessEvent (IN_MOD_CALL == false) so Layer 1 + Layer 2 BOTH enforce isolation.
        let n = array.num_elements();
        for idx in 0..n {
            let Some(obj) = array.get_object(idx) else {
                continue;
            };
            let cls = (*obj).class_private;
            if cls.is_null() {
                continue;
            }
            // Skip Class Default Objects (`RF_ClassDefaultObject = 0x10`).
            if ((*obj).object_flags & 0x10) != 0 {
                continue;
            }
            let Some(cls_name) = pool.resolve_name((*cls).base.base.base.name_private) else {
                continue;
            };
            if !details.flushed_game_instance && cls_name == "GameInstance_LUTT_C" {
                if let Some(save_fn) = find_function_on_class(cls, pool, "SaveGame") {
                    pe(obj as *mut c_void, save_fn as *mut c_void, core::ptr::null_mut());
                    details.flushed_game_instance = true;
                }
            } else if !details.flushed_decorations && cls_name == "Gamemode_HolidayDefault_C" {
                if let Some(dec_fn) = find_function_on_class(cls, pool, "SaveAllDecorations") {
                    pe(obj as *mut c_void, dec_fn as *mut c_void, core::ptr::null_mut());
                    details.flushed_decorations = true;
                }
            }
            if details.flushed_game_instance && details.flushed_decorations {
                break;
            }
        }
    }
    if details.flushed_game_instance || details.flushed_decorations {
        record_flush_completed();
    }
    Ok(details)
}

/// Reloads `MasterSaveGameData` and `CurrentUserSave` on the live `GameInstance_LUTT_C`
/// from the currently active save directory (either the isolated co-op campaign/guest-cache
/// folder when `COOP_SAVE_ACTIVE == true`, or solo `SaveGames/` when `false`).
/// Only loads slots whose `.sav` files actually exist on disk so fresh 0-file campaigns stay clean.
pub fn reload_game_instance_saves(globals: &EngineGlobals) -> (bool, bool) {
    use crate::ui::registry::ue_ui;

    if !is_engine_ready(globals) || globals.process_event == 0 || globals.guobject_array == 0 {
        return (false, false);
    }
    let gt_id = GAME_THREAD_ID.load(Ordering::Relaxed);
    let cur_tid = unsafe { GetCurrentThreadId() };
    if gt_id != 0 && cur_tid != gt_id {
        return (false, false);
    }

    let coop_active = is_coop_save_active();
    let base_dir = resolve_save_games_dir();
    let active_dir = if coop_active {
        match active_rel_prefix() {
            Some(rel) => base_dir.join(rel),
            None => return (false, false),
        }
    } else {
        base_dir
    };

    let has_master = active_dir.join("MasterSaveData.sav").is_file();
    let has_user = active_dir.join("user_0.sav").is_file();
    if !has_master && !has_user {
        return (false, false);
    }

    let mut reloaded_master = false;
    let mut reloaded_user = false;
    unsafe {
        let Some(gi) = ue_ui::find_live_objects_by_class(globals, "GameInstance_LUTT_C")
            .into_iter()
            .next()
        else {
            return (false, false);
        };
        let gs_cdo =
            ue_ui::find_object_cached_safe(globals, "/Script/Engine.Default__GameplayStatics", false);
        if gs_cdo.is_null() {
            return (false, false);
        }
        let Some(load_fn) = ue_ui::find_fn_on_obj(globals, gs_cdo, "LoadGameFromSlot") else {
            return (false, false);
        };
        let fmem = FMemory::from_globals(globals);

        let load_slot = |slot_name: &str| -> Option<*mut UObject> {
            let ue_slot = UeFString::from_str(fmem, slot_name).ok()?;
            let mut p = ue_ui::DynParams::new();
            let wrote = p.write_prop(globals, load_fn, "SlotName", *ue_slot.as_raw());
            p.write_prop(globals, load_fn, "UserIndex", 0i32);
            IN_MOD_SAVE_READ.with(|c| c.set(true));
            let ok = wrote && p.call(globals, gs_cdo, load_fn).is_ok();
            IN_MOD_SAVE_READ.with(|c| c.set(false));
            if !ok {
                drop(ue_slot);
                return None;
            }
            drop(ue_slot);
            let ret = p.read_prop::<*mut UObject>(globals, load_fn, "ReturnValue")?;
            (!ret.is_null()).then_some(ret)
        };

        if has_master {
            if let Some(save_obj) = load_slot("MasterSaveData") {
                reloaded_master =
                    ue_ui::write_obj_prop(globals, gi, "MasterSaveGameData", save_obj);
            }
        }
        if has_user {
            if let Some(user_obj) = load_slot("user_0") {
                reloaded_user = ue_ui::write_obj_prop(globals, gi, "CurrentUserSave", user_obj);
            }
        }
    }

    logger::info(
        "SAVE_ISO_RELOAD",
        &format!(
            "coop_active={coop_active} master={reloaded_master} user={reloaded_user}"
        ),
    );
    (reloaded_master, reloaded_user)
}
