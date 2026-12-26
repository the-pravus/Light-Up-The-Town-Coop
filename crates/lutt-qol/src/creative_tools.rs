//! Opt-in creative utilities, movement scaling, and profile taint tracking.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::game_data::{
    clamp_grant_coins, clamp_jump_boost_pct, clamp_move_speed_pct, ALL_CLOTHING_ITEM_PATHS,
    ALL_DECORATION_STYLES, CAMPAIGN_LOCATIONS,
};
use lutt_ue5::{
    global_name_pool, is_readable_range, resolve_property_offset, with_mod_call_guard,
    EngineGlobals, FMemory, UeFString, UObject,
};

use crate::bridge::{host_bridge, BridgeDecision, QolCreativeAction};
use crate::catalog;
use crate::config_store;
use crate::flight;
use crate::runtime::logger;
use crate::save_router;
use crate::saves;
use crate::ui_core::registry::ue_ui;
use crate::world_state;

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static LAST_CREATIVE_REV: AtomicU64 = AtomicU64::new(0);
static BASE_MOVEMENT: OnceLock<Mutex<BaseMovement>> = OnceLock::new();

#[derive(Default)]
struct BaseMovement {
    pawn_addr: usize,
    walk_speed: Option<f32>,
    jump_z: Option<f32>,
    last_applied_walk_pct: u16,
    last_applied_jump_pct: u16,
}

fn movement_lock() -> &'static Mutex<BaseMovement> {
    BASE_MOVEMENT.get_or_init(|| Mutex::new(BaseMovement::default()))
}

pub fn init(globals: &'static EngineGlobals, _data_dir: &Path) {
    let _ = GLOBALS.set(globals);
    LAST_CREATIVE_REV.store(0, Ordering::Release);
    INITIALIZED.store(true, Ordering::Release);
}

pub fn on_engine_tick(_dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !INITIALIZED.load(Ordering::Acquire) {
            return;
        }
        let Some(g) = GLOBALS.get().copied() else {
            return;
        };
        let cfg = config_store::creative_snapshot();
        let rev = config_store::creative_revision();
        let blocked = world_state::is_in_bike() || flight::current_flight_mode().is_enabled();
        let target_walk = if cfg.solo_creative_opt_in && !blocked {
            clamp_move_speed_pct(cfg.solo_walk_speed_pct)
        } else {
            100
        };
        let target_jump = if cfg.solo_creative_opt_in && !blocked {
            clamp_jump_boost_pct(cfg.solo_jump_boost_pct)
        } else {
            100
        };
        let changed = rev != LAST_CREATIVE_REV.swap(rev, Ordering::AcqRel)
            || movement_lock()
                .lock()
                .map(|m| m.last_applied_walk_pct != target_walk || m.last_applied_jump_pct != target_jump)
                .unwrap_or(false);
        if changed && world_state::is_in_playable_world() {
            unsafe { apply_movement_multipliers_ue(g, target_walk, target_jump) };
        }
    }));
}

pub fn on_process_event(_obj: *mut c_void, _func: *mut c_void, _parms: *mut c_void) -> bool {
    false
}

pub fn shutdown() {
    INITIALIZED.store(false, Ordering::Release);
    if let Ok(mut m) = movement_lock().lock() {
        *m = BaseMovement::default();
    }
}

fn require_creative_opt_in() -> Result<(), String> {
    if !config_store::creative_snapshot().solo_creative_opt_in {
        return Err("Enable Creative Tools before using this action.".to_string());
    }
    Ok(())
}

fn check_bridge(action: QolCreativeAction) -> Result<bool, String> {
    match host_bridge().on_creative_action(action) {
        BridgeDecision::ApplyLocally => Ok(true),
        BridgeDecision::HandledExternally => Ok(false),
        BridgeDecision::Denied(reason) => Err(reason.to_string()),
    }
}

fn mark_active_profile_tainted() {
    let active = config_store::qol_snapshot().saves.active_solo_profile;
    let _ = config_store::update_creative(|c| {
        c.mark_profile_tainted(&active);
    });
    let save_games = save_router::resolve_save_games_dir();
    if let Ok(mut cat) = catalog::load_profiles_catalog(&save_games) {
        if let Some(entry) = cat.find_profile_mut(&active) {
            if !entry.creative_tainted {
                entry.creative_tainted = true;
                let _ = catalog::save_profiles_catalog(&save_games, &cat);
            }
        }
    }
}

/// Enable or disable opt-in creative tools. Enabling backs up `.sav` files and marks the active profile tainted.
pub fn set_creative_opt_in(enabled: bool) -> Result<bool, String> {
    let active = config_store::qol_snapshot().saves.active_solo_profile;
    if enabled {
        match saves::trigger_backup_now("pre_creative") {
            Ok(path) => logger::info("CREATIVE", &format!("pre-creative backup saved: {path}")),
            Err(e) => logger::warn("CREATIVE", &format!("pre-creative backup skipped: {e}")),
        }
        mark_active_profile_tainted();
    }
    let cfg = config_store::update_creative(|c| {
        c.solo_creative_opt_in = enabled;
        if enabled {
            c.mark_profile_tainted(&active);
        }
    })?;
    Ok(cfg.solo_creative_opt_in)
}

pub fn grant_coins(amount: u32) -> Result<(), String> {
    require_creative_opt_in()?;
    let clamped = clamp_grant_coins(amount);
    if clamped == 0 {
        return Ok(());
    }
    if !check_bridge(QolCreativeAction::GrantCoins(clamped as i32))? {
        return Ok(());
    }
    mark_active_profile_tainted();
    if let Some(g) = GLOBALS.get().copied() {
        unsafe { apply_grant_coins_ue(g, clamped) };
    }
    Ok(())
}

pub fn fill_cheer() -> Result<(), String> {
    require_creative_opt_in()?;
    if !check_bridge(QolCreativeAction::FillCheer)? {
        return Ok(());
    }
    mark_active_profile_tainted();
    if let Some(g) = GLOBALS.get().copied() {
        unsafe { apply_fill_cheer_ue(g) };
    }
    Ok(())
}

pub fn unlock_all_decorations() -> Result<(), String> {
    require_creative_opt_in()?;
    if !check_bridge(QolCreativeAction::UnlockAllDecorations)? {
        return Ok(());
    }
    mark_active_profile_tainted();
    if let Some(g) = GLOBALS.get().copied() {
        unsafe { apply_unlock_assets_ue(g, "AddOwnedDecoration", ALL_DECORATION_STYLES) };
    }
    Ok(())
}

pub fn unlock_all_outfits() -> Result<(), String> {
    require_creative_opt_in()?;
    if !check_bridge(QolCreativeAction::UnlockAllOutfits)? {
        return Ok(());
    }
    mark_active_profile_tainted();
    if let Some(g) = GLOBALS.get().copied() {
        let paths: Vec<&str> = ALL_CLOTHING_ITEM_PATHS.iter().map(|(p, _)| *p).collect();
        unsafe { apply_unlock_assets_ue(g, "AddOwnedClothingItem", &paths) };
    }
    Ok(())
}

pub fn unlock_all_towns() -> Result<(), String> {
    require_creative_opt_in()?;
    if !check_bridge(QolCreativeAction::UnlockAllLocations)? {
        return Ok(());
    }
    mark_active_profile_tainted();
    if let Some(g) = GLOBALS.get().copied() {
        unsafe { apply_unlock_towns_ue(g) };
    }
    Ok(())
}

unsafe fn find_current_user_save(g: &EngineGlobals) -> Option<*mut UObject> {
    for gi in ue_ui::find_live_objects_by_class(g, "GameInstance_LUTT_C") {
        if let Some(su) = ue_ui::read_obj_prop(g, gi, "CurrentUserSave") {
            if !su.is_null() {
                return Some(su);
            }
        }
    }
    None
}

unsafe fn apply_grant_coins_ue(g: &EngineGlobals, amount: u32) {
    let Some(su) = find_current_user_save(g) else { return };
    with_mod_call_guard(|| {
        if let Some(f) = ue_ui::find_fn_on_obj(g, su, "AddCoins") {
            let mut p = ue_ui::DynParams::new();
            let _ = p.write_prop::<i32>(g, f, "Amount", amount as i32);
            let _ = p.call(g, su, f);
        }
    });
}

unsafe fn apply_fill_cheer_ue(g: &EngineGlobals) {
    let Some(pool) = global_name_pool(g) else { return };
    for meter in ue_ui::find_live_objects_by_class(g, "UI_CheerMeter_v2_C") {
        if !meter.is_null() && !(*meter).class_private.is_null() {
            let cls = &(*(*meter).class_private).base;
            if let Some(info) = resolve_property_offset(cls, pool, "CurrentCheerFraction") {
                let addr = (meter as usize).saturating_add(info.offset);
                if info.element_size == 8 && is_readable_range(addr, 8) {
                    core::ptr::write_unaligned(addr as *mut f64, 1.0);
                } else if info.element_size == 4 && is_readable_range(addr, 4) {
                    core::ptr::write_unaligned(addr as *mut f32, 1.0);
                }
            }
            with_mod_call_guard(|| {
                if let Some(f) = ue_ui::find_fn_on_obj(g, meter, "FullCheerReachedDispatcher") {
                    let mut p = ue_ui::DynParams::new();
                    let _ = p.call(g, meter, f);
                }
            });
        }
    }
}

unsafe fn apply_unlock_assets_ue(g: &EngineGlobals, fn_name: &str, paths: &[&str]) {
    let Some(su) = find_current_user_save(g) else { return };
    let Some(f) = ue_ui::find_fn_on_obj(g, su, fn_name) else { return };
    let fmem = FMemory::from_globals(g);
    with_mod_call_guard(|| {
        for path in paths {
            if let Ok(ue_str) = UeFString::from_str(fmem, path) {
                let mut p = ue_ui::DynParams::new();
                if p.write_prop(g, f, "AssetPath", *ue_str.as_raw()) {
                    let _ = p.call(g, su, f);
                }
                drop(ue_str);
            }
        }
    });
}

unsafe fn apply_unlock_towns_ue(g: &EngineGlobals) {
    let Some(su) = find_current_user_save(g) else { return };
    let Some(f) = ue_ui::find_fn_on_obj(g, su, "UnlockLocation") else { return };
    let fmem = FMemory::from_globals(g);
    with_mod_call_guard(|| {
        for &(loc_id, _, _) in CAMPAIGN_LOCATIONS {
            if let Ok(ue_str) = UeFString::from_str(fmem, loc_id) {
                let mut p = ue_ui::DynParams::new();
                if p.write_prop(g, f, "LocationID", *ue_str.as_raw()) {
                    let _ = p.call(g, su, f);
                }
                drop(ue_str);
            }
        }
    });
}

unsafe fn apply_movement_multipliers_ue(g: &EngineGlobals, walk_pct: u16, jump_pct: u16) {
    let Some(pool) = global_name_pool(g) else { return };
    let Some(pawn) = ue_ui::find_live_objects_by_class(g, "BP_HolidayCharacter_C")
        .into_iter()
        .next()
    else {
        return;
    };
    let Some(move_comp) = ue_ui::read_obj_prop(g, pawn, "CharMoveComp")
        .or_else(|| ue_ui::read_obj_prop(g, pawn, "CharacterMovement"))
    else {
        return;
    };
    if move_comp.is_null() || (*move_comp).class_private.is_null() {
        return;
    }
    let cls = &(*(*move_comp).class_private).base;
    let Ok(mut base) = movement_lock().lock() else { return };
    if base.pawn_addr != pawn as usize {
        base.pawn_addr = pawn as usize;
        base.walk_speed = None;
        base.jump_z = None;
    }
    if let Some(info) = resolve_property_offset(cls, pool, "MaxWalkSpeed") {
        let addr = (move_comp as usize).saturating_add(info.offset);
        if is_readable_range(addr, 4) {
            let cur = core::ptr::read_unaligned(addr as *const f32);
            let orig = *base.walk_speed.get_or_insert(cur);
            core::ptr::write_unaligned(addr as *mut f32, orig * (walk_pct as f32 / 100.0));
            base.last_applied_walk_pct = walk_pct;
        }
    }
    if let Some(info) = resolve_property_offset(cls, pool, "JumpZVelocity") {
        let addr = (move_comp as usize).saturating_add(info.offset);
        if is_readable_range(addr, 4) {
            let cur = core::ptr::read_unaligned(addr as *const f32);
            let orig = *base.jump_z.get_or_insert(cur);
            core::ptr::write_unaligned(addr as *mut f32, orig * (jump_pct as f32 / 100.0));
            base.last_applied_jump_pct = jump_pct;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creative_requires_opt_in_and_taints_active_profile() {
        let _guard = crate::ui_core::UI_TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("lutt_creative_test_{}", crate::runtime::win32::current_process_id()));
        let _ = std::fs::remove_dir_all(&dir);
        config_store::init(&dir);
        assert!(!config_store::creative_snapshot().solo_creative_opt_in);
        assert!(grant_coins(100).is_err());
        assert!(fill_cheer().is_err());
        assert!(unlock_all_decorations().is_err());
        assert!(unlock_all_outfits().is_err());
        assert!(unlock_all_towns().is_err());

        assert!(set_creative_opt_in(true).unwrap());
        assert!(config_store::is_active_profile_creative_tainted());
        assert!(grant_coins(250).is_ok());
        assert!(fill_cheer().is_ok());
        assert!(set_creative_opt_in(false).unwrap() == false);
        assert!(config_store::is_active_profile_creative_tainted());
        assert!(grant_coins(10).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
