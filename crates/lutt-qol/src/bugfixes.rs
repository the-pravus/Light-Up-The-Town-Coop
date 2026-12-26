//! Gameplay bugfixes: hotkey guard, pause stick leak, cursor restore, stuck tips,
//! unstuck respawn, unlit bulb restoration, and organic achievement repair.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::{BugfixConfig, FlightMode};
use lutt_ue5::achievements_ue::{
    activate_callback_proxy, cache_achievements, write_achievement_progress,
};
use lutt_ue5::{
    fname_from_str, global_name_pool, is_engine_ready, is_readable_range, resolve_property_offset,
    EFindName, EngineGlobals, FVector, FWeakObjectPtr, UFunction, UObject,
};

use crate::bridge::host_bridge;
use crate::config_store;
use crate::flight;
use crate::runtime::{logger, win32};
use crate::ui_core::{modal_stack, registry::ue_ui};
use crate::world_state;

const MPC_DECORATIONS_PATH: &str = "/Game/Materials/MPC_DecorationsGlobal.MPC_DecorationsGlobal";
const MPC_SCALAR_PARAMS: &[&str] = &[
    "GlobalLightEmissionScalar",
    "Intensity",
    "Windows",
    "InstancedBuildings",
];
const STRING_LIGHT_FLICKER_PATH: &str =
    "/Game/Blueprints/DecorationData/Cables/StringLights/DS_StringLight_WhiteFlicker.DS_StringLight_WhiteFlicker";

const HELP_WIDGET_CLASSES: &[&str] = &[
    "UI_HelpMenuBase_C",
    "HMP_Movement_C",
    "UI_DecorationAdjustTutorial_C",
];

const NAV_DEDUP_WINDOW_MS: u64 = 120;
const STUCK_TIP_AUTO_DISMISS_SECS: f32 = 0.75;
const SAFE_POS_SAMPLE_SECS: f32 = 0.50;
const ACH_POLL_SECS: f32 = 0.75;
const MAX_CACHE_BACKOFF_SECS: f32 = 30.0;
const MAX_WORLD_COORD: f64 = 1.0e7;

const ACH_COINS_ID: &str = "10-coins";
const ACH_FINISH_ID: &str = "07-finish";
const ACH_MAZE_ID: &str = "03-maze";
const ACH_GARDEN_ID: &str = "04-garden";

const ACH_SPECS: &[(&str, &str)] = &[
    (ACH_COINS_ID, "Scrooged"),
    (ACH_FINISH_ID, "Light Up The Town"),
    (ACH_MAZE_ID, "Overlooked"),
    (ACH_GARDEN_ID, "Secret Garden"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AchievementRepairStatus {
    pub id: &'static str,
    pub title: &'static str,
    pub state: &'static str,
}

/// Pure helper deciding if `ClipCursor` should currently confine the pointer to the viewport.
#[allow(clippy::too_many_arguments)]
pub fn should_clip_cursor(
    enabled: bool,
    foreground: bool,
    in_playable_world: bool,
    loading: bool,
    cinematic: bool,
    pause_open: bool,
    modal_open: bool,
    photo_mode: bool,
    shutting_down: bool,
) -> bool {
    enabled
        && foreground
        && in_playable_world
        && !loading
        && !cinematic
        && !pause_open
        && !modal_open
        && !photo_mode
        && !shutting_down
}

/// Pure helper enforcing the hard blackout exclusion for `MPC_DecorationsGlobal` recovery.
pub fn is_blackout_active(
    powers_out_seq_playing: bool,
    flicker_active: bool,
    powers_out_sublevel_loaded: bool,
) -> bool {
    powers_out_seq_playing || flicker_active || powers_out_sublevel_loaded
}

/// Pure helper validating non-zero finite coordinates for teleport/unstuck safety.
pub fn is_valid_safe_pos(pos: FVector) -> bool {
    pos.x.is_finite()
        && pos.y.is_finite()
        && pos.z.is_finite()
        && pos.x.abs() < MAX_WORLD_COORD
        && pos.y.abs() < MAX_WORLD_COORD
        && pos.z.abs() < MAX_WORLD_COORD
        && (pos.x.abs() > 1.0 || pos.y.abs() > 1.0 || pos.z.abs() > 1.0)
}

/// Pure helper picking a safe unstuck destination inside the current zone (never origin).
pub fn select_unstuck_target(
    current_zone: &str,
    player_start: Option<FVector>,
    last_safe: Option<(&str, FVector)>,
) -> Option<FVector> {
    if let Some(ps) = player_start {
        if is_valid_safe_pos(ps) {
            return Some(ps);
        }
    }
    if let Some((zone, pos)) = last_safe {
        if !current_zone.is_empty()
            && zone.eq_ignore_ascii_case(current_zone)
            && is_valid_safe_pos(pos)
        {
            return Some(pos);
        }
    }
    None
}

/// Pure gate pausing organic achievement repair when disabled, creative-tainted, or using flight.
pub fn achievement_pause_reason(
    enabled: bool,
    creative_tainted: bool,
    flight_used_in_zone: bool,
) -> Option<&'static str> {
    if !enabled {
        return Some("Paused (Disabled)");
    }
    if creative_tainted {
        return Some("Paused (Creative)");
    }
    if flight_used_in_zone {
        return Some("Paused (Flight)");
    }
    None
}

/// Exponential backoff schedule for `CacheAchievements` retries (capped at 30s).
pub fn cache_retry_backoff_secs(attempt: u32) -> f32 {
    let shift = attempt.min(4);
    (3.0_f32 * (1u32 << shift) as f32).min(MAX_CACHE_BACKOFF_SECS)
}

/// Organic condition for `10-coins` (Scrooged): `SpentCoins + Coins >= 300`.
pub fn check_coins_achievement(spent_len: i32, coins_len: i32) -> bool {
    if spent_len < 0 || coins_len < 0 {
        return false;
    }
    spent_len.saturating_add(coins_len) >= 300
}

/// Organic condition for `07-finish` (Light Up The Town).
pub fn check_finish_achievement(
    ls_tower_finished: bool,
    visited_market_postgame: bool,
    visited_suburb03: bool,
) -> bool {
    ls_tower_finished || (visited_market_postgame && visited_suburb03)
}

/// Organic physical-entry bounds for `03-maze` (Overlooked) in `Hospital_RadioStation`.
pub fn check_maze_zone(zone: &str, x: f64, y: f64, z: f64) -> bool {
    zone.eq_ignore_ascii_case("Hospital_RadioStation")
        && x.is_finite()
        && y.is_finite()
        && z.is_finite()
        && (x - 7587.2).abs() <= 390.8 + 1e-6
        && (y - 1170.5).abs() <= 266.2 + 1e-6
        && (300.0..=1150.0).contains(&z)
}

/// Organic physical-entry bounds for `04-garden` (Secret Garden) in `Suburb02`.
pub fn check_garden_zone(zone: &str, x: f64, y: f64, z: f64) -> bool {
    zone.eq_ignore_ascii_case("Suburb02")
        && x.is_finite()
        && y.is_finite()
        && z.is_finite()
        && (x - 9298.2).abs() <= 1494.8 + 1e-6
        && (y - 2177.6).abs() <= 778.9 + 1e-6
        && (2600.0..=4220.0).contains(&z)
}

/// Deduplicates duplicate left-stick navigation events while Pause or stackable menus are open.
#[derive(Debug, Default)]
pub struct PauseStickDedup {
    last_event_ms: HashMap<String, u64>,
}

impl PauseStickDedup {
    pub fn should_suppress(&mut self, action_name: &str, now_ms: u64) -> bool {
        if let Some(&prev_ms) = self.last_event_ms.get(action_name) {
            if now_ms.saturating_sub(prev_ms) < NAV_DEDUP_WINDOW_MS {
                return true;
            }
        }
        self.last_event_ms.insert(action_name.to_string(), now_ms);
        if self.last_event_ms.len() > 32 {
            self.last_event_ms.retain(|_, ts| now_ms.saturating_sub(*ts) < 2000);
        }
        false
    }

    pub fn clear(&mut self) {
        self.last_event_ms.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AchTrackState {
    Watching,
    RepairPending,
    Repaired,
}

impl AchTrackState {
    fn as_label(self) -> &'static str {
        match self {
            Self::Watching => "Watching",
            Self::RepairPending => "Repair pending",
            Self::Repaired => "Repaired",
        }
    }
}

struct BugfixState {
    globals: Option<&'static EngineGlobals>,
    last_zone: String,
    window_focused: bool,
    last_polled_fg: bool,
    cursor_clipped: bool,
    we_paused_world: bool,
    pause_widgets: Vec<FWeakObjectPtr>,
    stackable_widgets: Vec<FWeakObjectPtr>,
    nav_dedup: PauseStickDedup,
    stuck_tip_pending_since: Option<f32>,
    elapsed_secs: f32,
    safe_pos_accum: f32,
    last_safe_pos: Option<(String, FVector)>,
    powers_out_seq_playing: bool,
    ls_tower_finished: bool,
    visited_market_postgame: bool,
    visited_suburb03: bool,
    flicker_diag_zone: String,
    trigger_diag_zone: String,
    ach_poll_accum: f32,
    cache_ready: bool,
    cache_in_flight: bool,
    cache_proxy_weak: FWeakObjectPtr,
    cache_attempts: u32,
    cache_retry_timer: f32,
    write_proxies: Vec<(String, FWeakObjectPtr)>,
    ach_states: HashMap<&'static str, AchTrackState>,
    ach_pending_retry: Vec<&'static str>,
    v_key_suppressed: u64,
    last_v_key_log: u64,
}

impl Default for BugfixState {
    fn default() -> Self {
        let mut ach_states = HashMap::new();
        for &(id, _) in ACH_SPECS {
            ach_states.insert(id, AchTrackState::Watching);
        }
        Self {
            globals: None,
            last_zone: String::new(),
            window_focused: true,
            last_polled_fg: true,
            cursor_clipped: false,
            we_paused_world: false,
            pause_widgets: Vec::new(),
            stackable_widgets: Vec::new(),
            nav_dedup: PauseStickDedup::default(),
            stuck_tip_pending_since: None,
            elapsed_secs: 0.0,
            safe_pos_accum: 0.0,
            last_safe_pos: None,
            powers_out_seq_playing: false,
            ls_tower_finished: false,
            visited_market_postgame: false,
            visited_suburb03: false,
            flicker_diag_zone: String::new(),
            trigger_diag_zone: String::new(),
            ach_poll_accum: 0.0,
            cache_ready: false,
            cache_in_flight: false,
            cache_proxy_weak: FWeakObjectPtr::INVALID,
            cache_attempts: 0,
            cache_retry_timer: 0.0,
            write_proxies: Vec::new(),
            ach_states,
            ach_pending_retry: Vec::new(),
            v_key_suppressed: 0,
            last_v_key_log: 0,
        }
    }
}

static STATE: OnceLock<Mutex<BugfixState>> = OnceLock::new();
static GAME_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static PENDING_INPUT_LAYER_REAPPLY: AtomicBool = AtomicBool::new(false);
static PENDING_BULB_REPAIR: AtomicBool = AtomicBool::new(false);
static PENDING_QA_SUBLEVEL: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static PENDING_QA_TRIGGER_DIAG: OnceLock<Mutex<Option<String>>> = OnceLock::new();

pub fn request_qa_load_sublevel(level_name: &str) {
    let trimmed = level_name.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Ok(mut slot) = PENDING_QA_SUBLEVEL.get_or_init(|| Mutex::new(None)).lock() {
        *slot = Some(trimmed.to_string());
    }
}

pub fn request_qa_trigger_diag(zone_label: &str) {
    let trimmed = zone_label.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Ok(mut slot) = PENDING_QA_TRIGGER_DIAG.get_or_init(|| Mutex::new(None)).lock() {
        *slot = Some(trimmed.to_string());
    }
}
static PENDING_UNSTUCK: AtomicBool = AtomicBool::new(false);
static PENDING_DISMISS_TIPS: AtomicBool = AtomicBool::new(false);
static PENDING_FLUSH_KEYS: AtomicBool = AtomicBool::new(false);

fn state_lock() -> &'static Mutex<BugfixState> {
    STATE.get_or_init(|| Mutex::new(BugfixState::default()))
}

pub fn init(globals: &'static EngineGlobals) {
    SHUTTING_DOWN.store(false, Ordering::Release);
    PENDING_INPUT_LAYER_REAPPLY.store(false, Ordering::Release);
    PENDING_BULB_REPAIR.store(false, Ordering::Release);
    PENDING_UNSTUCK.store(false, Ordering::Release);
    PENDING_DISMISS_TIPS.store(false, Ordering::Release);
    PENDING_FLUSH_KEYS.store(false, Ordering::Release);
    let fg = win32::is_current_process_foreground();
    if let Ok(mut st) = state_lock().lock() {
        *st = BugfixState {
            globals: Some(globals),
            window_focused: fg,
            last_polled_fg: fg,
            last_zone: world_state::current_location_id(),
            ..BugfixState::default()
        };
    }
}

pub fn shutdown() {
    SHUTTING_DOWN.store(true, Ordering::Release);
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = win32::release_cursor_clip();
        let (globals, unpause) = match state_lock().lock() {
            Ok(mut st) => {
                let g = st.globals.take();
                let u = st.we_paused_world;
                st.we_paused_world = false;
                st.cursor_clipped = false;
                st.pause_widgets.clear();
                st.stackable_widgets.clear();
                st.nav_dedup.clear();
                st.write_proxies.clear();
                (g, u)
            }
            Err(_) => (None, false),
        };
        if unpause {
            if let Some(g) = globals {
                if is_engine_ready(g) {
                    unsafe { set_game_paused(g, false) };
                }
            }
        }
        world_state::set_pause_menu_open(false);
    }));
}

pub fn trigger_unstuck() -> Result<(), String> {
    if !world_state::is_in_playable_world() {
        return Err("Unstuck is only available inside a town.".to_string());
    }
    let tid = unsafe { win32::GetCurrentThreadId() };
    let gt = GAME_THREAD_ID.load(Ordering::Acquire);
    let globals = state_lock().lock().ok().and_then(|st| st.globals);
    if let Some(g) = globals {
        if gt != 0 && tid == gt && is_engine_ready(g) {
            return catch_unwind(AssertUnwindSafe(|| unsafe { execute_unstuck(g) }))
                .unwrap_or_else(|_| Err("Unstuck failed unexpectedly.".to_string()));
        }
    }
    PENDING_UNSTUCK.store(true, Ordering::Release);
    Ok(())
}

pub fn dismiss_stuck_tips() -> bool {
    let tid = unsafe { win32::GetCurrentThreadId() };
    let gt = GAME_THREAD_ID.load(Ordering::Acquire);
    let globals = state_lock().lock().ok().and_then(|st| st.globals);
    if let Some(g) = globals {
        if gt != 0 && tid == gt && is_engine_ready(g) {
            return catch_unwind(AssertUnwindSafe(|| unsafe { execute_dismiss_stuck_tips(g) }))
                .unwrap_or(false);
        }
    }
    PENDING_DISMISS_TIPS.store(true, Ordering::Release);
    false
}

pub fn achievement_status_snapshot() -> Vec<AchievementRepairStatus> {
    let cfg = config_store::qol_snapshot().bugfixes;
    let tainted = config_store::is_active_profile_creative_tainted();
    let flight_used = flight::was_flight_used_in_current_zone();
    let pause_reason = achievement_pause_reason(cfg.repair_achievements, tainted, flight_used);
    let Ok(st) = state_lock().lock() else {
        return ACH_SPECS
            .iter()
            .map(|&(id, title)| AchievementRepairStatus {
                id,
                title,
                state: pause_reason.unwrap_or("Watching"),
            })
            .collect();
    };
    ACH_SPECS
        .iter()
        .map(|&(id, title)| {
            let track = st.ach_states.get(id).copied().unwrap_or(AchTrackState::Watching);
            let state = if track == AchTrackState::Repaired {
                track.as_label()
            } else if let Some(reason) = pause_reason {
                reason
            } else if !st.cache_ready {
                "Waiting for cache"
            } else {
                track.as_label()
            };
            AchievementRepairStatus { id, title, state }
        })
        .collect()
}

pub fn on_engine_tick(dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| on_engine_tick_inner(dt)));
}

fn on_engine_tick_inner(dt: f32) {
    let safe_dt = world_state::sanitize_dt(dt, 0.25);
    GAME_THREAD_ID.store(unsafe { win32::GetCurrentThreadId() }, Ordering::Release);
    if SHUTTING_DOWN.load(Ordering::Acquire) {
        return;
    }
    let globals = match state_lock().lock() {
        Ok(st) => st.globals,
        Err(_) => return,
    };
    let Some(g) = globals else { return };
    if !is_engine_ready(g) {
        return;
    }

    let cfg = config_store::qol_snapshot().bugfixes;
    let cur_zone = world_state::current_location_id();
    let cur_fg = win32::is_current_process_foreground();

    let (
        pause_open,
        modal_open,
        should_unpause_world,
        should_pause_world,
        run_auto_dismiss,
        sample_safe_pos,
        poll_ach,
        try_cache,
        focused,
        prev_clipped,
        zone_changed,
    ) = {
        let Ok(mut st) = state_lock().lock() else { return };
        st.elapsed_secs += safe_dt;
        let mut zone_changed = false;
        if !st.last_zone.eq_ignore_ascii_case(&cur_zone) {
            st.last_zone = cur_zone.clone();
            st.last_safe_pos = None;
            st.powers_out_seq_playing = false;
            st.stuck_tip_pending_since = None;
            zone_changed = true;
            if cur_zone.eq_ignore_ascii_case("MarketPOSTGAME") {
                st.visited_market_postgame = true;
            }
            if cur_zone.eq_ignore_ascii_case("Suburb03") {
                st.visited_suburb03 = true;
            }
        }
        if cur_fg != st.last_polled_fg {
            st.last_polled_fg = cur_fg;
            st.window_focused = cur_fg;
            if cur_fg {
                PENDING_INPUT_LAYER_REAPPLY.store(true, Ordering::Release);
            }
        }

        // Prune destroyed weak widget entries.
        unsafe {
            st.pause_widgets.retain(|w| ue_ui::resolve_weak(g, *w).is_some());
            st.stackable_widgets.retain(|w| ue_ui::resolve_weak(g, *w).is_some());
        }
        let pause_open = !st.pause_widgets.is_empty() || world_state::is_pause_menu_open();
        let modal_open = !st.stackable_widgets.is_empty() || modal_stack::has_any_modal();
        let network_active = host_bridge().is_network_session_active();
        let want_world_pause = cfg.solo_pause_world
            && pause_open
            && !network_active
            && world_state::is_in_playable_world();
        let should_pause = want_world_pause && !st.we_paused_world;
        let should_unpause = !want_world_pause && st.we_paused_world;

        let auto_dismiss = if cfg.auto_dismiss_stuck_tips {
            if let Some(since) = st.stuck_tip_pending_since {
                if st.elapsed_secs - since >= STUCK_TIP_AUTO_DISMISS_SECS {
                    st.stuck_tip_pending_since = None;
                    true
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            st.stuck_tip_pending_since = None;
            false
        };

        st.safe_pos_accum += safe_dt;
        let sample_safe = st.safe_pos_accum >= SAFE_POS_SAMPLE_SECS;
        if sample_safe {
            st.safe_pos_accum = 0.0;
        }

        st.ach_poll_accum += safe_dt;
        let poll_ach = st.ach_poll_accum >= ACH_POLL_SECS;
        if poll_ach {
            st.ach_poll_accum = 0.0;
        }

        let mut try_cache = false;
        if cfg.repair_achievements && !st.cache_ready && !st.cache_in_flight {
            st.cache_retry_timer -= safe_dt;
            if st.cache_retry_timer <= 0.0 {
                try_cache = true;
            }
        }

        (
            pause_open,
            modal_open,
            should_unpause,
            should_pause,
            auto_dismiss,
            sample_safe,
            poll_ach,
            try_cache,
            st.window_focused,
            st.cursor_clipped,
            zone_changed,
        )
    };

    if zone_changed && cfg.repair_unlit_bulbs {
        PENDING_BULB_REPAIR.store(true, Ordering::Release);
    }
    if PENDING_FLUSH_KEYS.swap(false, Ordering::AcqRel) {
        let _ = unsafe { ue_ui::flush_player_pressed_keys(g) };
    }
    if should_unpause_world {
        unsafe { set_game_paused(g, false) };
        if let Ok(mut st) = state_lock().lock() {
            st.we_paused_world = false;
        }
    } else if should_pause_world {
        unsafe { set_game_paused(g, true) };
        if let Ok(mut st) = state_lock().lock() {
            st.we_paused_world = true;
        }
    }

    if PENDING_INPUT_LAYER_REAPPLY.swap(false, Ordering::AcqRel) && cfg.fix_cursor_and_pause_stick {
        unsafe { reapply_input_layer(g) };
    }

    let want_clip = should_clip_cursor(
        cfg.clip_cursor_in_gameplay,
        focused,
        world_state::is_in_playable_world(),
        world_state::is_local_loading_screen(),
        world_state::is_cinematic_playing(),
        pause_open,
        modal_open,
        world_state::is_in_photo_mode(),
        SHUTTING_DOWN.load(Ordering::Acquire),
    );
    if want_clip {
        let hwnd = unsafe { win32::GetForegroundWindow() };
        let ok = win32::clip_cursor_to_hwnd_client(hwnd);
        if let Ok(mut st) = state_lock().lock() {
            st.cursor_clipped = ok;
        }
    } else if prev_clipped {
        let _ = win32::release_cursor_clip();
        if let Ok(mut st) = state_lock().lock() {
            st.cursor_clipped = false;
        }
    }

    if PENDING_DISMISS_TIPS.swap(false, Ordering::AcqRel) || run_auto_dismiss {
        let _ = unsafe { execute_dismiss_stuck_tips(g) };
    }
    if PENDING_UNSTUCK.swap(false, Ordering::AcqRel) {
        let _ = unsafe { execute_unstuck(g) };
    }
    if sample_safe_pos {
        unsafe { update_last_grounded_safe_pos(g, &cur_zone) };
    }
    if PENDING_BULB_REPAIR.swap(false, Ordering::AcqRel) && cfg.repair_unlit_bulbs {
        unsafe { run_bulb_repair(g, &cur_zone) };
    }
    if try_cache {
        unsafe { begin_cache_achievements(g) };
    }
    if poll_ach {
        unsafe { poll_organic_achievements(g, &cfg, &cur_zone) };
    }
    if let Some(level) = PENDING_QA_SUBLEVEL
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|mut s| s.take())
    {
        unsafe { qa_load_stream_level(g, &level) };
    }
    if let Some(zone_label) = PENDING_QA_TRIGGER_DIAG
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|mut s| s.take())
    {
        unsafe { dump_trigger_box_diag(g, &zone_label) };
    }
}

unsafe fn qa_load_stream_level(g: &EngineGlobals, level_name: &str) {
    let Ok(fnm) = fname_from_str(g, level_name, EFindName::Add) else { return };
    let mut called = 0usize;
    for mgr in ue_ui::find_live_objects_by_class(g, "BP_LevelStreamingManager_C") {
        if let Some(f) = ue_ui::find_fn_on_obj(g, mgr, "LoadStreamLevelCustom") {
            let mut p = ue_ui::DynParams::new();
            let ok = p.write_prop::<lutt_ue5::FName>(g, f, "LevelName", fnm)
                && p.write_bool(g, f, "bMakeVisibleAfterLoad", true)
                && p.write_bool(g, f, "bShouldBlockOnLoad", false);
            if ok && p.call(g, mgr, f).is_ok() {
                called += 1;
            }
        }
    }
    logger::info(
        "ACHIEVEMENT_DIAG",
        &format!("[RUNTIME CHECK] qa_load_sublevel level={level_name} manager_calls={called}"),
    );
}

unsafe fn dump_trigger_box_diag(g: &EngineGlobals, cur_zone: &str) {
    let Some(pool) = global_name_pool(g) else { return };
    let boxes = ue_ui::find_live_objects_by_classes(g, &["TriggerBox"]);
    let mut matched = 0usize;
    for tb in boxes {
        let name = pool.resolve_name((*tb).name_private).unwrap_or_default();
        if name != "TriggerBox_0" {
            continue;
        }
        matched += 1;
        let col = ue_ui::read_obj_prop(g, tb, "CollisionComponent");
        let mut enabled = None;
        let mut gen_overlap = None;
        if let Some(c) = col {
            if let Some(f_en) = ue_ui::find_fn_on_obj(g, c, "GetCollisionEnabled") {
                let mut p = ue_ui::DynParams::new();
                if p.call(g, c, f_en).is_ok() {
                    enabled = p.read_prop::<u8>(g, f_en, "ReturnValue");
                }
            }
            gen_overlap = ue_ui::read_bool_prop(g, c, "bGenerateOverlapEvents");
        }
        let loc = read_actor_location(g, tb);
        logger::info(
            "ACHIEVEMENT_DIAG",
            &format!(
                "[RUNTIME CHECK] zone={cur_zone} TriggerBox_0 loc={loc:?} col_enabled={enabled:?} gen_overlap={gen_overlap:?}"
            ),
        );
    }
    if matched == 0 {
        logger::info(
            "ACHIEVEMENT_DIAG",
            &format!("[RUNTIME CHECK] zone={cur_zone} TriggerBox_0 matched=0"),
        );
    }
}

unsafe fn set_game_paused(g: &EngineGlobals, paused: bool) {
    let Some(world) = ue_ui::get_live_gworld(g) else { return };
    let cdo = ue_ui::find_object_cached_safe(g, "/Script/Engine.Default__GameplayStatics", false);
    if cdo.is_null() {
        return;
    }
    let Some(func) = ue_ui::find_fn_on_obj(g, cdo, "SetGamePaused") else { return };
    let mut p = ue_ui::DynParams::new();
    p.write_prop(g, func, "WorldContextObject", world);
    p.write_bool(g, func, "bPaused", paused);
    let _ = p.call(g, cdo, func);
}

unsafe fn reapply_input_layer(g: &EngineGlobals) {
    let mut comps = ue_ui::find_live_objects_by_classes(
        g,
        &["InputLayerManagerComponent_C", "InputLayerManagerComponent"],
    );
    if comps.is_empty() {
        if let Some(world) = ue_ui::get_live_gworld(g) {
            if let Some(pc) = ue_ui::get_primary_player_controller(g, world) {
                for prop in ["InputLayerManagerComponent", "InputLayerManager"] {
                    if let Some(c) = ue_ui::read_obj_prop(g, pc, prop) {
                        comps.push(c);
                    }
                }
            }
        }
    }
    for comp in comps {
        if let Some(func) = ue_ui::find_fn_on_obj(g, comp, "ApplyInputLayer")
            .or_else(|| ue_ui::find_fn_on_obj(g, comp, "ApplyInputConfig"))
        {
            if (*func).parms_size == 0 {
                let mut p = ue_ui::DynParams::new();
                let _ = p.call(g, comp, func);
            }
        }
    }
}

unsafe fn get_player_character(g: &EngineGlobals) -> Option<*mut UObject> {
    let world = ue_ui::get_live_gworld(g)?;
    if let Some(pc) = ue_ui::get_primary_player_controller(g, world) {
        if let Some(pawn) = ue_ui::read_obj_prop(g, pc, "AcknowledgedPawn")
            .or_else(|| ue_ui::read_obj_prop(g, pc, "Pawn"))
        {
            return Some(pawn);
        }
    }
    ue_ui::find_live_objects_by_class(g, "BP_HolidayCharacter_C")
        .into_iter()
        .next()
}

unsafe fn read_actor_location(g: &EngineGlobals, actor: *mut UObject) -> Option<FVector> {
    let func = ue_ui::find_fn_on_obj(g, actor, "K2_GetActorLocation")?;
    let mut p = ue_ui::DynParams::new();
    p.call(g, actor, func).ok()?;
    p.read_prop::<FVector>(g, func, "ReturnValue")
}

unsafe fn update_last_grounded_safe_pos(g: &EngineGlobals, cur_zone: &str) {
    if !world_state::is_in_playable_world()
        || world_state::is_local_loading_screen()
        || world_state::is_cinematic_playing()
        || world_state::is_pause_menu_open()
        || world_state::is_in_bike()
        || flight::current_flight_mode() != FlightMode::Off
    {
        return;
    }
    let Some(ch) = get_player_character(g) else { return };
    if let Some(move_comp) = ue_ui::read_obj_prop(g, ch, "CharacterMovement") {
        if let Some(fn_fall) = ue_ui::find_fn_on_obj(g, move_comp, "IsFalling") {
            let mut pf = ue_ui::DynParams::new();
            if pf.call(g, move_comp, fn_fall).is_ok()
                && pf.read_bool(g, fn_fall, "ReturnValue").unwrap_or(true)
            {
                return;
            }
        }
    }
    if let Some(pos) = read_actor_location(g, ch) {
        if is_valid_safe_pos(pos) {
            if let Ok(mut st) = state_lock().lock() {
                st.last_safe_pos = Some((cur_zone.to_string(), pos));
            }
        }
    }
}

unsafe fn find_live_player_start_location(g: &EngineGlobals) -> Option<FVector> {
    let starts = ue_ui::find_live_objects_by_classes(g, &["PlayerStart", "APlayerStart"]);
    for start in starts {
        if let Some(pos) = read_actor_location(g, start) {
            if is_valid_safe_pos(pos) {
                return Some(pos);
            }
        }
    }
    None
}

unsafe fn zero_character_velocity(g: &EngineGlobals, ch: *mut UObject) {
    let Some(move_comp) = ue_ui::read_obj_prop(g, ch, "CharacterMovement") else {
        return;
    };
    if let Some(fn_stop) = ue_ui::find_fn_on_obj(g, move_comp, "StopMovementImmediately") {
        let mut p = ue_ui::DynParams::new();
        let _ = p.call(g, move_comp, fn_stop);
    }
    if !(*move_comp).class_private.is_null() {
        if let Some(pool) = global_name_pool(g) {
            if let Some(info) = resolve_property_offset(&(*(*move_comp).class_private).base, pool, "Velocity") {
                if info.element_size >= size_of::<FVector>() as i32
                    && is_readable_range(move_comp as usize + info.offset, size_of::<FVector>())
                {
                    core::ptr::write_unaligned(
                        (move_comp as *mut u8).add(info.offset) as *mut FVector,
                        FVector::default(),
                    );
                }
            }
        }
    }
}

unsafe fn execute_unstuck(g: &EngineGlobals) -> Result<(), String> {
    if !world_state::is_in_playable_world() {
        return Err("Unstuck is only available inside a town.".to_string());
    }
    let cur_zone = world_state::current_location_id();
    let ch = get_player_character(g)
        .ok_or_else(|| "Player character is not ready.".to_string())?;

    if world_state::is_in_bike() {
        for fn_name in ["ExitBike", "LeaveBike", "DismountBike"] {
            if let Some(f) = ue_ui::find_fn_on_obj(g, ch, fn_name) {
                if (*f).parms_size == 0 {
                    let mut p = ue_ui::DynParams::new();
                    let _ = p.call(g, ch, f);
                    break;
                }
            }
        }
        world_state::set_in_bike(false);
    }
    if flight::current_flight_mode() != FlightMode::Off {
        let _ = flight::set_flight_mode(FlightMode::Off);
    }

    let player_start = find_live_player_start_location(g);
    let last_safe = state_lock().lock().ok().and_then(|st| st.last_safe_pos.clone());
    let dest = select_unstuck_target(
        &cur_zone,
        player_start,
        last_safe.as_ref().map(|(z, p)| (z.as_str(), *p)),
    )
    .ok_or_else(|| "No safe respawn point found in current zone.".to_string())?;

    zero_character_velocity(g, ch);
    let fn_loc = ue_ui::find_fn_on_obj(g, ch, "K2_SetActorLocation")
        .ok_or_else(|| "K2_SetActorLocation unavailable.".to_string())?;
    let mut p = ue_ui::DynParams::new();
    p.write_prop(g, fn_loc, "NewLocation", dest);
    p.write_bool(g, fn_loc, "bSweep", false);
    p.write_bool(g, fn_loc, "bTeleport", true);
    p.call(g, ch, fn_loc)?;
    zero_character_velocity(g, ch);

    logger::info(
        "BUGFIX_UNSTUCK",
        &format!("zone={cur_zone} dest=({:.1},{:.1},{:.1})", dest.x, dest.y, dest.z),
    );
    Ok(())
}

unsafe fn widget_has_parent(g: &EngineGlobals, widget: *mut UObject) -> bool {
    if let Some(f) = ue_ui::find_fn_on_obj(g, widget, "GetParent") {
        let mut p = ue_ui::DynParams::new();
        if p.call(g, widget, f).is_ok() {
            return p
                .read_prop::<*mut UObject>(g, f, "ReturnValue")
                .is_some_and(|ptr| !ptr.is_null());
        }
    }
    false
}

unsafe fn execute_dismiss_stuck_tips(g: &EngineGlobals) -> bool {
    let widgets = ue_ui::find_live_objects_by_classes(g, HELP_WIDGET_CLASSES);
    let mut dismissed = false;
    for w in widgets {
        if ue_ui::is_widget_in_viewport(g, w) || widget_has_parent(g, w) {
            if let Some(f_rem_stack) = ue_ui::find_fn_on_obj(g, w, "RemoveSelfWidgetFromStack") {
                let mut p = ue_ui::DynParams::new();
                let _ = p.call(g, w, f_rem_stack);
            }
            if let Some(f_rem_parent) = ue_ui::find_fn_on_obj(g, w, "RemoveFromParent") {
                let mut p = ue_ui::DynParams::new();
                let _ = p.call(g, w, f_rem_parent);
            }
            dismissed = true;
        }
    }
    for ch in ue_ui::find_live_objects_by_class(g, "BP_HolidayCharacter_C") {
        if ue_ui::read_obj_prop(g, ch, "HelpMenu").is_some() {
            if ue_ui::write_obj_prop(g, ch, "HelpMenu", core::ptr::null_mut()) {
                dismissed = true;
            }
        }
    }
    if dismissed {
        let _ = ue_ui::flush_player_pressed_keys(g);
        if let Ok(mut st) = state_lock().lock() {
            st.stuck_tip_pending_since = None;
        }
        logger::info("BUGFIX_TIPS", "dismissed stuck help overlay and cleared HelpMenu");
    }
    dismissed
}

unsafe fn is_flicker_active_live(g: &EngineGlobals) -> bool {
    for obj in ue_ui::find_live_objects_by_class(g, "BP_LightFlickerer_C") {
        if ue_ui::read_bool_prop(g, obj, "FlickerActive").unwrap_or(false) {
            return true;
        }
    }
    false
}

unsafe fn is_powers_out_sublevel_active(g: &EngineGlobals) -> bool {
    let Some(pool) = global_name_pool(g) else { return false };
    let streams = ue_ui::find_live_objects_by_classes(
        g,
        &["LevelStreamingDynamic", "LevelStreamingKismet", "LevelStreaming"],
    );
    for ls in streams {
        let mut is_powers_out = pool
            .resolve_name((*ls).name_private)
            .is_some_and(|n| n.contains("Lighting_MarketAndTower_PowersOut"));
        if !is_powers_out {
            if let Some(f_pkg) = ue_ui::find_fn_on_obj(g, ls, "GetWorldAssetPackageFName") {
                let mut p = ue_ui::DynParams::new();
                if p.call(g, ls, f_pkg).is_ok() {
                    if let Some(fnm) = p.read_prop::<lutt_ue5::FName>(g, f_pkg, "ReturnValue") {
                        is_powers_out = pool
                            .resolve_name(fnm)
                            .is_some_and(|n| n.contains("Lighting_MarketAndTower_PowersOut"));
                    }
                }
            }
        }
        if !is_powers_out {
            continue;
        }
        let loaded = ue_ui::find_fn_on_obj(g, ls, "IsLevelLoaded")
            .and_then(|f| {
                let mut p = ue_ui::DynParams::new();
                p.call(g, ls, f).ok()?;
                p.read_bool(g, f, "ReturnValue")
            })
            .unwrap_or(false);
        let visible = ue_ui::find_fn_on_obj(g, ls, "IsLevelVisible")
            .and_then(|f| {
                let mut p = ue_ui::DynParams::new();
                p.call(g, ls, f).ok()?;
                p.read_bool(g, f, "ReturnValue")
            })
            .unwrap_or(false);
        if loaded && visible {
            return true;
        }
    }
    false
}

unsafe fn run_bulb_repair(g: &EngineGlobals, cur_zone: &str) {
    log_white_flicker_diag_once(g, cur_zone);
    let seq_playing = state_lock().lock().map(|st| st.powers_out_seq_playing).unwrap_or(false);
    let flicker = is_flicker_active_live(g);
    let sublevel_po = is_powers_out_sublevel_active(g);
    if is_blackout_active(seq_playing, flicker, sublevel_po) {
        logger::info(
            "BUGFIX_BULBS",
            &format!("skipped blackout zone={cur_zone} seq={seq_playing} flicker={flicker} sublevel={sublevel_po}"),
        );
        return;
    }
    let Some(world) = ue_ui::get_live_gworld(g) else { return };
    let mpc = ue_ui::find_object_cached_safe(g, MPC_DECORATIONS_PATH, false);
    if !mpc.is_null() {
        let lib = ue_ui::find_object_cached_safe(
            g,
            "/Script/Engine.Default__KismetMaterialLibrary",
            false,
        );
        if !lib.is_null() {
            if let Some(f_set) = ue_ui::find_fn_on_obj(g, lib, "SetScalarParameterValue") {
                for &param in MPC_SCALAR_PARAMS {
                    if let Ok(fname) = fname_from_str(g, param, EFindName::Add) {
                        let mut p = ue_ui::DynParams::new();
                        p.write_prop(g, f_set, "WorldContextObject", world);
                        p.write_prop(g, f_set, "Collection", mpc);
                        p.write_prop(g, f_set, "ParameterName", fname);
                        p.write_prop(g, f_set, "ParameterValue", 1.0f32);
                        let _ = p.call(g, lib, f_set);
                    }
                }
            }
        }
    }
    let lights = ue_ui::find_live_objects_by_classes(
        g,
        &["BP_LightCatcherBase_C", "BP_LandscapeLight_C", "BP_LandscapeLight"],
    );
    let mut unhidden = 0usize;
    for actor in lights {
        if let Some(f_hid) = ue_ui::find_fn_on_obj(g, actor, "SetActorHiddenInGame") {
            let mut p = ue_ui::DynParams::new();
            p.write_bool(g, f_hid, "bNewHidden", false);
            if p.call(g, actor, f_hid).is_ok() {
                unhidden += 1;
            }
        }
        for comp_name in ["Light", "PointLight"] {
            if let Some(comp) = ue_ui::read_obj_prop(g, actor, comp_name) {
                if let Some(f_ch) = ue_ui::find_fn_on_obj(g, comp, "SetHiddenInGame") {
                    let mut p = ue_ui::DynParams::new();
                    p.write_bool(g, f_ch, "NewHidden", false);
                    p.write_bool(g, f_ch, "bPropagateToChildren", false);
                    let _ = p.call(g, comp, f_ch);
                }
            }
        }
    }
    logger::info(
        "BUGFIX_BULBS",
        &format!("restored MPC_DecorationsGlobal=1.0 zone={cur_zone} mpc_found={} unhidden={unhidden}", !mpc.is_null()),
    );
}

unsafe fn log_white_flicker_diag_once(g: &EngineGlobals, cur_zone: &str) {
    if cur_zone.is_empty() {
        return;
    }
    let need = state_lock()
        .lock()
        .map(|mut st| {
            if st.flicker_diag_zone.eq_ignore_ascii_case(cur_zone) {
                false
            } else {
                st.flicker_diag_zone = cur_zone.to_string();
                true
            }
        })
        .unwrap_or(false);
    if !need {
        return;
    }
    let obj = ue_ui::find_object_cached_safe(g, STRING_LIGHT_FLICKER_PATH, false);
    if obj.is_null() {
        logger::info(
            "BUGFIX_BULBS",
            &format!("[RUNTIME CHECK] DS_StringLight_WhiteFlicker not loaded in zone={cur_zone}"),
        );
        return;
    }
    let pool = global_name_pool(g);
    let mut light_intensity = None;
    let mut colors_num = None;
    if let (Some(pool), false) = (pool, (*obj).class_private.is_null()) {
        let cls = &(*(*obj).class_private).base;
        if let Some(info) = resolve_property_offset(cls, pool, "LightIntensity") {
            if is_readable_range(obj as usize + info.offset, size_of::<f32>()) {
                light_intensity = Some(core::ptr::read_unaligned(
                    (obj as *const u8).add(info.offset) as *const f32,
                ));
            }
        }
        if let Some(info) = resolve_property_offset(cls, pool, "Colors") {
            if is_readable_range(obj as usize + info.offset + 8, size_of::<i32>()) {
                colors_num = Some(core::ptr::read_unaligned(
                    (obj as *const u8).add(info.offset + 8) as *const i32,
                ));
            }
        }
    }
    logger::info(
        "BUGFIX_BULBS",
        &format!(
            "[RUNTIME CHECK] DS_StringLight_WhiteFlicker zone={cur_zone} LightIntensity={light_intensity:?} Colors={colors_num:?}"
        ),
    );
}

unsafe fn log_trigger_box_diag_once(g: &EngineGlobals, cur_zone: &str) {
    if !cur_zone.eq_ignore_ascii_case("Hospital_RadioStation")
        && !cur_zone.eq_ignore_ascii_case("Suburb02")
    {
        return;
    }
    let need = state_lock()
        .lock()
        .map(|mut st| {
            if st.trigger_diag_zone.eq_ignore_ascii_case(cur_zone) {
                false
            } else {
                st.trigger_diag_zone = cur_zone.to_string();
                true
            }
        })
        .unwrap_or(false);
    if !need {
        return;
    }
    let Some(pool) = global_name_pool(g) else { return };
    for tb in ue_ui::find_live_objects_by_classes(g, &["TriggerBox"]) {
        let name = pool.resolve_name((*tb).name_private).unwrap_or_default();
        if name != "TriggerBox_0" {
            continue;
        }
        let col = ue_ui::read_obj_prop(g, tb, "CollisionComponent");
        let mut enabled = None;
        let mut gen_overlap = None;
        if let Some(c) = col {
            if let Some(f_en) = ue_ui::find_fn_on_obj(g, c, "GetCollisionEnabled") {
                let mut p = ue_ui::DynParams::new();
                if p.call(g, c, f_en).is_ok() {
                    enabled = p.read_prop::<u8>(g, f_en, "ReturnValue");
                }
            }
            gen_overlap = ue_ui::read_bool_prop(g, c, "bGenerateOverlapEvents");
        }
        let loc = read_actor_location(g, tb);
        logger::info(
            "ACHIEVEMENT_DIAG",
            &format!(
                "[RUNTIME CHECK] zone={cur_zone} TriggerBox_0 loc={loc:?} col_enabled={enabled:?} gen_overlap={gen_overlap:?}"
            ),
        );
    }
}

unsafe fn begin_cache_achievements(g: &EngineGlobals) {
    let Some(world) = ue_ui::get_live_gworld(g) else { return };
    let Some(pc) = ue_ui::get_primary_player_controller(g, world) else { return };
    match cache_achievements(g, world, pc) {
        Ok(proxy) => {
            let act = activate_callback_proxy(g, proxy);
            let weak = ue_ui::make_weak(g, proxy);
            if let Ok(mut st) = state_lock().lock() {
                if act.is_ok() {
                    st.cache_in_flight = true;
                    st.cache_proxy_weak = weak;
                } else {
                    st.cache_attempts = st.cache_attempts.saturating_add(1);
                    st.cache_retry_timer = cache_retry_backoff_secs(st.cache_attempts);
                }
            }
        }
        Err(_) => {
            if let Ok(mut st) = state_lock().lock() {
                st.cache_attempts = st.cache_attempts.saturating_add(1);
                st.cache_retry_timer = cache_retry_backoff_secs(st.cache_attempts);
            }
        }
    }
}

unsafe fn read_tarray_num(g: &EngineGlobals, obj: *mut UObject, prop_name: &str) -> Option<i32> {
    if obj.is_null() || (*obj).class_private.is_null() {
        return None;
    }
    let pool = global_name_pool(g)?;
    let info = resolve_property_offset(&(*(*obj).class_private).base, pool, prop_name)?;
    if !is_readable_range(obj as usize + info.offset + 8, size_of::<i32>()) {
        return None;
    }
    let num = core::ptr::read_unaligned((obj as *const u8).add(info.offset + 8) as *const i32);
    if (0..100_000).contains(&num) {
        Some(num)
    } else {
        None
    }
}

unsafe fn read_total_coins_collected(g: &EngineGlobals) -> Option<(i32, i32)> {
    for cls in ["UI_CoinCounter_C", "GameInstance_LUTT_C", "BP_HolidayCharacter_C"] {
        for obj in ue_ui::find_live_objects_by_class(g, cls) {
            if let (Some(spent), Some(coins)) = (
                read_tarray_num(g, obj, "SpentCoins"),
                read_tarray_num(g, obj, "Coins"),
            ) {
                return Some((spent, coins));
            }
            if let Some(save) = ue_ui::read_obj_prop(g, obj, "CurrentUserSave") {
                if let (Some(spent), Some(coins)) = (
                    read_tarray_num(g, save, "SpentCoins"),
                    read_tarray_num(g, save, "Coins"),
                ) {
                    return Some((spent, coins));
                }
            }
        }
    }
    None
}

unsafe fn try_dispatch_achievement_write(g: &EngineGlobals, ach_id: &'static str) {
    let Some(world) = ue_ui::get_live_gworld(g) else { return };
    let Some(pc) = ue_ui::get_primary_player_controller(g, world) else { return };
    match write_achievement_progress(g, world, pc, ach_id, 100.0, 0) {
        Ok(proxy) => {
            if activate_callback_proxy(g, proxy).is_ok() {
                let weak = ue_ui::make_weak(g, proxy);
                if let Ok(mut st) = state_lock().lock() {
                    st.write_proxies.push((ach_id.to_string(), weak));
                    st.ach_states.insert(ach_id, AchTrackState::RepairPending);
                    st.ach_pending_retry.retain(|&id| id != ach_id);
                }
                logger::info("ACHIEVEMENT_REPAIR", &format!("submitted organic repair for {ach_id}"));
            }
        }
        Err(e) => {
            logger::warn("ACHIEVEMENT_REPAIR", &format!("write failed for {ach_id}: {e}"));
            if let Ok(mut st) = state_lock().lock() {
                st.cache_ready = false;
                st.cache_retry_timer = cache_retry_backoff_secs(st.cache_attempts);
                if !st.ach_pending_retry.contains(&ach_id) {
                    st.ach_pending_retry.push(ach_id);
                }
            }
        }
    }
}

unsafe fn poll_organic_achievements(g: &EngineGlobals, cfg: &BugfixConfig, cur_zone: &str) {
    if !world_state::is_in_playable_world() {
        return;
    }
    log_trigger_box_diag_once(g, cur_zone);

    let tainted = config_store::is_active_profile_creative_tainted();
    let flight_used = flight::was_flight_used_in_current_zone();
    if achievement_pause_reason(cfg.repair_achievements, tainted, flight_used).is_some() {
        return;
    }

    let (cache_ready, retries, tower_done, visited_postgame, visited_sub03, repaired_map) = {
        let Ok(st) = state_lock().lock() else { return };
        let rmap: HashMap<&'static str, AchTrackState> = st.ach_states.clone();
        (
            st.cache_ready,
            st.ach_pending_retry.clone(),
            st.ls_tower_finished,
            st.visited_market_postgame,
            st.visited_suburb03,
            rmap,
        )
    };
    if !cache_ready {
        return;
    }

    for id in retries {
        if repaired_map.get(id).copied() == Some(AchTrackState::Watching) {
            try_dispatch_achievement_write(g, id);
        }
    }

    if repaired_map.get(ACH_COINS_ID).copied() == Some(AchTrackState::Watching) {
        if let Some((spent, coins)) = read_total_coins_collected(g) {
            if check_coins_achievement(spent, coins) {
                try_dispatch_achievement_write(g, ACH_COINS_ID);
            }
        }
    }

    if repaired_map.get(ACH_FINISH_ID).copied() == Some(AchTrackState::Watching)
        && check_finish_achievement(tower_done, visited_postgame, visited_sub03)
    {
        try_dispatch_achievement_write(g, ACH_FINISH_ID);
    }

    let need_maze = repaired_map.get(ACH_MAZE_ID).copied() == Some(AchTrackState::Watching)
        && cur_zone.eq_ignore_ascii_case("Hospital_RadioStation");
    let need_garden = repaired_map.get(ACH_GARDEN_ID).copied() == Some(AchTrackState::Watching)
        && cur_zone.eq_ignore_ascii_case("Suburb02");
    if need_maze || need_garden {
        if let Some(ch) = get_player_character(g) {
            if let Some(pos) = read_actor_location(g, ch) {
                if need_maze && check_maze_zone(cur_zone, pos.x, pos.y, pos.z) {
                    try_dispatch_achievement_write(g, ACH_MAZE_ID);
                }
                if need_garden && check_garden_zone(cur_zone, pos.x, pos.y, pos.z) {
                    try_dispatch_achievement_write(g, ACH_GARDEN_ID);
                }
            }
        }
    }
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    catch_unwind(AssertUnwindSafe(|| unsafe { on_process_event_inner(obj, func, parms) }))
        .unwrap_or(false)
}

unsafe fn object_class_name(g: &EngineGlobals, obj: *mut UObject) -> Option<String> {
    if obj.is_null() || !is_readable_range(obj as usize, size_of::<UObject>()) {
        return None;
    }
    let cls = (*obj).class_private;
    if cls.is_null() || !is_readable_range(cls as usize, size_of::<UObject>()) {
        return None;
    }
    global_name_pool(g)?.resolve_name((*cls).base.base.base.name_private)
}

unsafe fn read_focus_bool(g: &EngineGlobals, ufunc: *mut UFunction, parms: *mut c_void) -> Option<bool> {
    if parms.is_null() {
        return None;
    }
    let pool = global_name_pool(g)?;
    for prop in ["bHasFocus", "HasFocus", "bIsFocused", "IsFocused", "bFocused", "Focused"] {
        if let Some(info) = resolve_property_offset(&(*ufunc).base, pool, prop) {
            if info.bool_meta.is_some() {
                if let Some(v) = lutt_ue5::read_bool_property(parms as *const u8, &info) {
                    return Some(v);
                }
            } else if info.offset < (*ufunc).parms_size as usize && info.offset < 64 {
                return Some(*((parms as *const u8).add(info.offset)) != 0);
            }
        }
    }
    if (*ufunc).parms_size == 1 && is_readable_range(parms as usize, 1) {
        return Some(*(parms as *const u8) != 0);
    }
    None
}

unsafe fn is_any_pause_or_stackable_open(g: &EngineGlobals) -> bool {
    if world_state::is_pause_menu_open() || modal_stack::has_any_modal() {
        return true;
    }
    let Ok(mut st) = state_lock().lock() else { return false };
    st.pause_widgets.retain(|w| ue_ui::resolve_weak(g, *w).is_some());
    st.stackable_widgets.retain(|w| ue_ui::resolve_weak(g, *w).is_some());
    !st.pause_widgets.is_empty() || !st.stackable_widgets.is_empty()
}

unsafe fn on_process_event_inner(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    if obj.is_null() || func.is_null() {
        return false;
    }
    let globals = match state_lock().lock() {
        Ok(st) => st.globals,
        Err(_) => return false,
    };
    let Some(g) = globals else { return false };
    let ufunc = func as *mut UFunction;
    if !is_readable_range(ufunc as usize, size_of::<UFunction>()) {
        return false;
    }
    let Some(pool) = global_name_pool(g) else { return false };
    let Some(func_name) = pool.resolve_name((*ufunc).base.base.base.name_private) else {
        return false;
    };

    // FX1: Block stray debug V-key exclusive fullscreen switch on BP_HolidayCharacter.
    if func_name == "InpActEvt_V_K2Node_InputKeyEvent_1" {
        let cls = object_class_name(g, obj as *mut UObject).unwrap_or_default();
        if cls.contains("HolidayCharacter") && config_store::qol_snapshot().bugfixes.guard_v_key_fullscreen {
            if let Ok(mut st) = state_lock().lock() {
                st.v_key_suppressed = st.v_key_suppressed.saturating_add(1);
                if st.v_key_suppressed == 1 || st.v_key_suppressed >= st.last_v_key_log + 25 {
                    st.last_v_key_log = st.v_key_suppressed;
                    logger::info("BUGFIX_VKEY", &format!("suppressed fullscreen V-key count={}", st.v_key_suppressed));
                }
            }
            return true;
        }
        return false;
    }

    // FX2: Suppress character movement leak and dedup left-stick nav while Pause/menus open.
    if func_name == "AddMovementInput"
        || func_name.starts_with("InpActEvt_IA_Move_H")
        || func_name.starts_with("InpActEvt_IA_Move_V")
        || func_name.starts_with("InpActEvt_IA_Move_Imposter")
    {
        if config_store::qol_snapshot().bugfixes.fix_cursor_and_pause_stick
            && is_any_pause_or_stackable_open(g)
        {
            return true;
        }
        return false;
    }
    if func_name.starts_with("InpActEvt_IA_UI_Nav") || func_name == "UI_Nav_Attempted" {
        if config_store::qol_snapshot().bugfixes.fix_cursor_and_pause_stick
            && is_any_pause_or_stackable_open(g)
        {
            let now_ms = world_state::now_unix_ms();
            if let Ok(mut st) = state_lock().lock() {
                if st.nav_dedup.should_suppress(&func_name, now_ms) {
                    return true;
                }
            }
        }
        return false;
    }

    match func_name.as_str() {
        "WindowFocusChanged" => {
            if let Some(focused) = read_focus_bool(g, ufunc, parms) {
                if let Ok(mut st) = state_lock().lock() {
                    st.window_focused = focused;
                    st.last_polled_fg = focused;
                }
                if focused {
                    PENDING_INPUT_LAYER_REAPPLY.store(true, Ordering::Release);
                } else {
                    let _ = win32::release_cursor_clip();
                    if let Ok(mut st) = state_lock().lock() {
                        st.cursor_clipped = false;
                    }
                }
            }
        }
        "PauseGame" => {
            world_state::set_pause_menu_open(true);
            PENDING_FLUSH_KEYS.store(true, Ordering::Release);
        }
        "ResumeGame" | "ClosePauseMenu" | "OnResumeClicked" | "UnpauseGame" => {
            world_state::set_pause_menu_open(false);
            if let Ok(mut st) = state_lock().lock() {
                st.pause_widgets.clear();
                st.nav_dedup.clear();
            }
            PENDING_FLUSH_KEYS.store(true, Ordering::Release);
        }
        "Construct" => {
            let cls = object_class_name(g, obj as *mut UObject).unwrap_or_default();
            if cls.contains("Widget_Pause") {
                let w = ue_ui::make_weak(g, obj as *mut UObject);
                if let Ok(mut st) = state_lock().lock() {
                    if !st.pause_widgets.contains(&w) {
                        st.pause_widgets.push(w);
                    }
                }
                world_state::set_pause_menu_open(true);
                PENDING_FLUSH_KEYS.store(true, Ordering::Release);
            } else if cls.contains("UI_StackableWidget") || HELP_WIDGET_CLASSES.iter().any(|c| cls.contains(c)) {
                let w = ue_ui::make_weak(g, obj as *mut UObject);
                if let Ok(mut st) = state_lock().lock() {
                    if !st.stackable_widgets.contains(&w) {
                        st.stackable_widgets.push(w);
                    }
                }
            }
        }
        "Destruct" | "RemoveSelfWidgetFromStack" => {
            if !is_readable_range(obj as usize, size_of::<UObject>()) {
                return false;
            }
            let obj_idx = (*(obj as *const UObject)).internal_index;
            let mut pause_now_empty = false;
            if let Ok(mut st) = state_lock().lock() {
                let had_pause = !st.pause_widgets.is_empty();
                st.pause_widgets
                    .retain(|e| e.object_index != obj_idx && ue_ui::resolve_weak(g, *e).is_some());
                st.stackable_widgets
                    .retain(|e| e.object_index != obj_idx && ue_ui::resolve_weak(g, *e).is_some());
                if had_pause && st.pause_widgets.is_empty() {
                    pause_now_empty = true;
                    st.nav_dedup.clear();
                }
            }
            if pause_now_empty {
                world_state::set_pause_menu_open(false);
                PENDING_FLUSH_KEYS.store(true, Ordering::Release);
            }
        }
        "BackEvent" => {
            let cls = object_class_name(g, obj as *mut UObject).unwrap_or_default();
            if HELP_WIDGET_CLASSES.iter().any(|c| cls.contains(c)) {
                if let Ok(mut st) = state_lock().lock() {
                    if st.stuck_tip_pending_since.is_none() {
                        st.stuck_tip_pending_since = Some(st.elapsed_secs);
                    }
                }
            }
        }
        other
            if other.starts_with("InpActEvt_IA_UI_Cancel")
                || other.starts_with("InpActEvt_Escape") =>
        {
            if config_store::qol_snapshot().bugfixes.auto_dismiss_stuck_tips {
                if let Ok(mut st) = state_lock().lock() {
                    if st.stuck_tip_pending_since.is_none() {
                        st.stuck_tip_pending_since = Some(st.elapsed_secs);
                    }
                }
            }
        }
        "LoadingFinishedDispatcher" | "AllDecorationsLoaded" => {
            if config_store::qol_snapshot().bugfixes.repair_unlit_bulbs {
                PENDING_BULB_REPAIR.store(true, Ordering::Release);
            }
        }
        "Play" | "OnPlay" => {
            if !is_readable_range(obj as usize, size_of::<UObject>()) {
                return false;
            }
            let name = pool.resolve_name((*(obj as *mut UObject)).name_private).unwrap_or_default();
            if name.contains("LS_PowersOut") {
                if let Ok(mut st) = state_lock().lock() {
                    st.powers_out_seq_playing = true;
                }
            }
        }
        "Stop" | "Finished" | "OnFinished" => {
            if !is_readable_range(obj as usize, size_of::<UObject>()) {
                return false;
            }
            let name = pool.resolve_name((*(obj as *mut UObject)).name_private).unwrap_or_default();
            if name.contains("LS_PowersOut") {
                if let Ok(mut st) = state_lock().lock() {
                    st.powers_out_seq_playing = false;
                }
                if config_store::qol_snapshot().bugfixes.repair_unlit_bulbs {
                    PENDING_BULB_REPAIR.store(true, Ordering::Release);
                }
            } else if name.contains("LS_Tower") {
                if let Ok(mut st) = state_lock().lock() {
                    st.ls_tower_finished = true;
                }
            }
        }
        "ReceiveBeginPlay" => {
            let cls = object_class_name(g, obj as *mut UObject).unwrap_or_default();
            if cls.contains("Suburb03") {
                if let Ok(mut st) = state_lock().lock() {
                    st.visited_suburb03 = true;
                }
            }
        }
        "OnSuccess" => {
            let obj_weak = ue_ui::make_weak(g, obj as *mut UObject);
            if let Ok(mut st) = state_lock().lock() {
                if !st.cache_proxy_weak.is_explicitly_null() && st.cache_proxy_weak == obj_weak {
                    st.cache_ready = true;
                    st.cache_in_flight = false;
                    st.cache_attempts = 0;
                    st.cache_proxy_weak = FWeakObjectPtr::INVALID;
                    logger::info("ACHIEVEMENT_REPAIR", "CacheAchievements ready");
                } else if let Some(pos) = st.write_proxies.iter().position(|(_, w)| *w == obj_weak) {
                    let (ach_id, _) = st.write_proxies.remove(pos);
                    if let Some(&(stat_id, _)) = ACH_SPECS.iter().find(|&&(k, _)| k == ach_id) {
                        st.ach_states.insert(stat_id, AchTrackState::Repaired);
                    }
                }
            }
        }
        "OnFailure" => {
            let obj_weak = ue_ui::make_weak(g, obj as *mut UObject);
            if let Ok(mut st) = state_lock().lock() {
                if !st.cache_proxy_weak.is_explicitly_null() && st.cache_proxy_weak == obj_weak {
                    st.cache_ready = false;
                    st.cache_in_flight = false;
                    st.cache_attempts = st.cache_attempts.saturating_add(1);
                    st.cache_retry_timer = cache_retry_backoff_secs(st.cache_attempts);
                    st.cache_proxy_weak = FWeakObjectPtr::INVALID;
                } else if let Some(pos) = st.write_proxies.iter().position(|(_, w)| *w == obj_weak) {
                    let (ach_id, _) = st.write_proxies.remove(pos);
                    if let Some(&(stat_id, _)) = ACH_SPECS.iter().find(|&&(k, _)| k == ach_id) {
                        st.ach_states.insert(stat_id, AchTrackState::Watching);
                        if !st.ach_pending_retry.contains(&stat_id) {
                            st.ach_pending_retry.push(stat_id);
                        }
                    }
                    st.cache_ready = false;
                    st.cache_retry_timer = cache_retry_backoff_secs(st.cache_attempts);
                }
            }
        }
        _ => {}
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_cursor_and_blackout_guards() {
        assert!(should_clip_cursor(true, true, true, false, false, false, false, false, false));
        assert!(!should_clip_cursor(false, true, true, false, false, false, false, false, false));
        assert!(!should_clip_cursor(true, false, true, false, false, false, false, false, false));
        assert!(!should_clip_cursor(true, true, false, false, false, false, false, false, false));
        assert!(!should_clip_cursor(true, true, true, true, false, false, false, false, false));
        assert!(!should_clip_cursor(true, true, true, false, true, false, false, false, false));
        assert!(!should_clip_cursor(true, true, true, false, false, true, false, false, false));
        assert!(!should_clip_cursor(true, true, true, false, false, false, true, false, false));
        assert!(!should_clip_cursor(true, true, true, false, false, false, false, true, false));
        assert!(!should_clip_cursor(true, true, true, false, false, false, false, false, true));

        assert!(!is_blackout_active(false, false, false));
        assert!(is_blackout_active(true, false, false));
        assert!(is_blackout_active(false, true, false));
        assert!(is_blackout_active(false, false, true));
    }

    #[test]
    fn unstuck_target_never_returns_origin_or_other_zone() {
        let origin = FVector { x: 0.0, y: 0.0, z: 0.0 };
        let nan_pos = FVector { x: f64::NAN, y: 100.0, z: 100.0 };
        let safe = FVector { x: 1200.0, y: -300.0, z: 450.0 };
        let ps = FVector { x: 250.0, y: 500.0, z: 100.0 };

        assert!(!is_valid_safe_pos(origin));
        assert!(!is_valid_safe_pos(nan_pos));
        assert!(is_valid_safe_pos(safe));
        assert_eq!(select_unstuck_target("Suburb01", Some(origin), None), None);
        assert_eq!(
            select_unstuck_target("Suburb01", Some(origin), Some(("Suburb02", safe))),
            None
        );
        assert_eq!(
            select_unstuck_target("Suburb01", Some(origin), Some(("Suburb01", safe))),
            Some(safe)
        );
        assert_eq!(
            select_unstuck_target("Suburb01", Some(ps), Some(("Suburb01", safe))),
            Some(ps)
        );
    }

    #[test]
    fn pause_stick_dedup_window() {
        let mut dedup = PauseStickDedup::default();
        assert!(!dedup.should_suppress("IA_UI_NavUp", 1000));
        assert!(dedup.should_suppress("IA_UI_NavUp", 1050));
        assert!(!dedup.should_suppress("IA_UI_NavDown", 1050));
        assert!(!dedup.should_suppress("IA_UI_NavUp", 1120));
        dedup.clear();
        assert!(!dedup.should_suppress("IA_UI_NavUp", 1130));
    }

    #[test]
    fn organic_achievement_conditions_and_pauses() {
        assert_eq!(achievement_pause_reason(false, false, false), Some("Paused (Disabled)"));
        assert_eq!(achievement_pause_reason(true, true, false), Some("Paused (Creative)"));
        assert_eq!(achievement_pause_reason(true, false, true), Some("Paused (Flight)"));
        assert_eq!(achievement_pause_reason(true, false, false), None);

        assert_eq!(cache_retry_backoff_secs(0), 3.0);
        assert_eq!(cache_retry_backoff_secs(1), 6.0);
        assert_eq!(cache_retry_backoff_secs(2), 12.0);
        assert_eq!(cache_retry_backoff_secs(3), 24.0);
        assert_eq!(cache_retry_backoff_secs(4), 30.0);
        assert_eq!(cache_retry_backoff_secs(99), 30.0);

        assert!(!check_coins_achievement(100, 199));
        assert!(check_coins_achievement(100, 200));
        assert!(check_coins_achievement(350, 10));
        assert!(!check_coins_achievement(-1, 400));

        assert!(!check_finish_achievement(false, true, false));
        assert!(!check_finish_achievement(false, false, true));
        assert!(check_finish_achievement(false, true, true));
        assert!(check_finish_achievement(true, false, false));

        assert!(check_maze_zone("Hospital_RadioStation", 7587.2, 1170.5, 450.0));
        assert!(check_maze_zone("Hospital_RadioStation", 7978.0, 1436.7, 1150.0));
        assert!(!check_maze_zone("Hospital_RadioStation", 7587.2, 1170.5, 299.9));
        assert!(!check_maze_zone("Hospital_RadioStation", 7978.1, 1170.5, 450.0));
        assert!(!check_maze_zone("Suburb02", 7587.2, 1170.5, 450.0));

        assert!(check_garden_zone("Suburb02", 9298.2, 2177.6, 3400.0));
        assert!(check_garden_zone("Suburb02", 9298.2 + 1494.8, 2177.6 - 778.9, 2600.0));
        assert!(!check_garden_zone("Suburb02", 9298.2, 2177.6, 2599.9));
        assert!(!check_garden_zone("Suburb02", 9298.2, 2177.6, 4220.1));
        assert!(!check_garden_zone("Hospital_RadioStation", 9298.2, 2177.6, 3400.0));

        let snap = achievement_status_snapshot();
        assert_eq!(snap.len(), 4);
        assert_eq!(snap[0].id, "10-coins");
        assert_eq!(snap[1].id, "07-finish");
        assert_eq!(snap[2].id, "03-maze");
        assert_eq!(snap[3].id, "04-garden");
    }
}
