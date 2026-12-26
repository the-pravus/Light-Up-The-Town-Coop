//! Time-of-day lighting sublevel controller (`Unload -> WaitPending -> Load` + cross-zone hide).

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::TimeOfDayPreset;
use lutt_ue5::{
    fname_from_str, global_name_pool, is_readable_range, resolve_property_offset,
    with_mod_call_guard, EFindName, EngineGlobals, FName, TArray, UObject,
};

use crate::bridge::{host_bridge, BridgeDecision};
use crate::config_store;
use crate::runtime::logger;
use crate::ui_core::registry::ue_ui;
use crate::world_state;

const SWAP_TIMEOUT_SECS: f32 = 6.0;
const IDLE_RESCAN_SECS: f32 = 1.0;

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static LAST_CREATIVE_REV: AtomicU64 = AtomicU64::new(0);
static MANAGER: OnceLock<Mutex<TimeOfDayManager>> = OnceLock::new();

fn manager_lock() -> &'static Mutex<TimeOfDayManager> {
    MANAGER.get_or_init(|| Mutex::new(TimeOfDayManager::default()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveLightingEntry {
    pub name: String,
    pub is_loaded: bool,
    pub is_visible: bool,
    pub should_be_loaded: bool,
    pub is_pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightingSwapCommand {
    Noop,
    WaitPending,
    Unload(Vec<String>),
    Load(String),
    FinishSyncLoadedLevels(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwapPhase {
    Idle,
    Unloading,
    Loading,
}

/// Extract the short sublevel name from a UE package or object path.
pub fn short_sublevel_name(raw: &str) -> &str {
    let trimmed = raw.trim();
    let tail = trimmed.rsplit('/').next().unwrap_or(trimmed);
    tail.split('.').next().unwrap_or(tail)
}

/// Matches only UE5 lighting scenario sublevels (`Lighting_*`, `LightingScenario_*`, `LightingTrain*`).
pub fn is_lighting_sublevel_name(raw: &str) -> bool {
    let short = short_sublevel_name(raw);
    if short.is_empty() {
        return false;
    }
    let lower = short.to_ascii_lowercase();
    lower.starts_with("lighting_")
        || lower.starts_with("lightingscenario_")
        || lower.starts_with("lightingtrain")
}

/// Ordered lighting sublevel prefixes for each campaign neighborhood.
pub fn lighting_prefixes_for_zone(zone_id: &str) -> &'static [&'static str] {
    match zone_id {
        "Apartment" => &["Lighting_Apartment"],
        "Downtown" => &["Lighting_Downtown"],
        "HospitalRadio" => &["Lighting_Hospital"],
        "LibraryPostOffice" => &["Lighting_Library"],
        "Market" | "Market02" | "MarketPOSTGAME" => &["Lighting_Market"],
        "Tower" => &["Lighting_MarketAndTower", "Lighting_Market"],
        "Midtown" => &["Lighting_Midtown"],
        "Park01" => &["Lighting_Park01", "Lighting_Park"],
        "Park02" => &["Lighting_Park"],
        "Park03" => &["Lighting_Park03", "Lighting_Park"],
        "Public" => &["Lighting_Public"],
        "School" => &["Lighting_School"],
        "Suburb01" => &["Lighting_Suburb01"],
        "Suburb02" => &["Lighting_Suburb02"],
        "Suburb03" => &["Lighting_Suburb03"],
        "Suburb04" => &["Lighting_Suburb04"],
        "Suburb05" => &["Lighting_Suburb05"],
        "Suburb06" => &["Lighting_Suburb06"],
        "TrainStation" => &["Lighting_TrainStation", "LightingTrain"],
        "TutHome" => &["LightingScenario_TutHome_"],
        "Windmill01" => &["LightingScenario_Windmill01_"],
        _ => &[],
    }
}

fn find_available_ci(available: &[String], candidate: &str) -> Option<String> {
    let cand = short_sublevel_name(candidate);
    available
        .iter()
        .find(|a| short_sublevel_name(a).eq_ignore_ascii_case(cand))
        .map(|a| short_sublevel_name(a).to_string())
}

fn matches_zone_prefix(zone_id: &str, level_name: &str) -> bool {
    let lower = short_sublevel_name(level_name).to_ascii_lowercase();
    lighting_prefixes_for_zone(zone_id)
        .iter()
        .any(|p| lower.starts_with(&p.to_ascii_lowercase()))
}

/// Resolve the live UE lighting sublevel name for `(zone_id, preset)`.
/// Returns `(exact_case_name, used_cross_zone_fallback)`.
pub fn resolve_target_lighting_level(
    zone_id: &str,
    preset: TimeOfDayPreset,
    native_default: Option<&str>,
    available: &[String],
) -> Option<(String, bool)> {
    if preset == TimeOfDayPreset::Auto {
        let def = native_default?;
        if let Some(exact) = find_available_ci(available, def) {
            return Some((exact, false));
        }
        let s = short_sublevel_name(def);
        return (!s.is_empty()).then(|| (s.to_string(), false));
    }

    let suffixes: &[&str] = match preset {
        TimeOfDayPreset::Auto => unreachable!(),
        TimeOfDayPreset::Day => &["Day", "Morning"],
        TimeOfDayPreset::Evening => &["Evening", "Dusk"],
        TimeOfDayPreset::Night => &["Night"],
        TimeOfDayPreset::Snowy => &["Snowy", "Foggy"],
    };

    for prefix in lighting_prefixes_for_zone(zone_id) {
        for suffix in suffixes {
            let cand = format!("{prefix}{suffix}");
            if let Some(exact) = find_available_ci(available, &cand) {
                return Some((exact, false));
            }
        }
    }

    let universal: &[&str] = match preset {
        TimeOfDayPreset::Auto => &[],
        TimeOfDayPreset::Day => &[
            "Lighting_Suburb01Day",
            "Lighting_DowntownDay",
            "Lighting_ParkDay",
            "Lighting_PublicDay",
        ],
        TimeOfDayPreset::Evening => &[
            "Lighting_Suburb01Evening",
            "Lighting_SchoolEvening",
            "Lighting_DowntownEvening",
        ],
        TimeOfDayPreset::Night => &[
            "Lighting_Suburb03Night",
            "Lighting_ApartmentNight",
            "Lighting_Suburb01Night",
            "Lighting_DowntownNight",
        ],
        TimeOfDayPreset::Snowy => &[
            "Lighting_SchoolSnowy",
            "Lighting_DowntownSnowy",
            "Lighting_ParkSnowy",
            "Lighting_Park03Snowy",
        ],
    };
    for cand in universal {
        if let Some(exact) = find_available_ci(available, cand) {
            return Some((exact, true));
        }
    }

    native_default.and_then(|def| {
        find_available_ci(available, def)
            .map(|exact| (exact, false))
            .or_else(|| {
                let s = short_sublevel_name(def);
                (!s.is_empty()).then(|| (s.to_string(), false))
            })
    })
}

struct TimeOfDayManager {
    desired_preset: TimeOfDayPreset,
    active_zone: String,
    zone_defaults: HashMap<String, String>,
    discovered_levels: Vec<String>,
    target_lighting_level: Option<String>,
    active_lighting_level: Option<String>,
    loaded_lighting_levels: Vec<String>,
    last_applied_zone: String,
    last_applied_level: Option<String>,
    phase: SwapPhase,
    phase_elapsed_secs: f32,
    pending_sync_loaded_levels: bool,
    needs_reconcile: bool,
    rescan_cooldown_secs: f32,
    used_cross_zone_fallback: bool,
    swaps_started: u64,
    swaps_completed: u64,
    swaps_timed_out: u64,
}

impl Default for TimeOfDayManager {
    fn default() -> Self {
        Self {
            desired_preset: TimeOfDayPreset::Auto,
            active_zone: String::new(),
            zone_defaults: HashMap::new(),
            discovered_levels: Vec::new(),
            target_lighting_level: None,
            active_lighting_level: None,
            loaded_lighting_levels: Vec::new(),
            last_applied_zone: String::new(),
            last_applied_level: None,
            phase: SwapPhase::Idle,
            phase_elapsed_secs: 0.0,
            pending_sync_loaded_levels: false,
            needs_reconcile: false,
            rescan_cooldown_secs: 0.0,
            used_cross_zone_fallback: false,
            swaps_started: 0,
            swaps_completed: 0,
            swaps_timed_out: 0,
        }
    }
}

impl TimeOfDayManager {
    fn set_desired_preset(&mut self, preset: TimeOfDayPreset) {
        if self.desired_preset != preset {
            self.desired_preset = preset;
            self.needs_reconcile = true;
            self.rescan_cooldown_secs = 0.0;
        }
    }

    fn reset(&mut self) {
        *self = Self::default();
    }

    /// Deterministic step guaranteeing `Unload -> WaitPending -> Load` so two lighting sublevels never stack.
    fn step_state_machine(
        &mut self,
        zone_id: &str,
        entries: &[LiveLightingEntry],
        dt: f32,
    ) -> LightingSwapCommand {
        if !world_state::is_playable_zone(zone_id) {
            self.phase = SwapPhase::Idle;
            self.phase_elapsed_secs = 0.0;
            self.pending_sync_loaded_levels = false;
            return LightingSwapCommand::Noop;
        }
        if self.active_zone != zone_id {
            self.active_zone = zone_id.to_string();
            self.phase = SwapPhase::Idle;
            self.phase_elapsed_secs = 0.0;
            self.pending_sync_loaded_levels = false;
            self.needs_reconcile = true;
        }

        let mut avail = Vec::with_capacity(entries.len());
        let mut loaded = Vec::new();
        let mut any_pending = false;
        for e in entries {
            if !is_lighting_sublevel_name(&e.name) {
                continue;
            }
            avail.push(e.name.clone());
            if e.is_loaded || e.is_visible || e.should_be_loaded {
                loaded.push(e.name.clone());
            }
            if e.is_pending {
                any_pending = true;
            }
        }
        self.discovered_levels = avail;
        self.loaded_lighting_levels = loaded.clone();

        if !self.zone_defaults.contains_key(zone_id) && !loaded.is_empty() {
            let prev_override = if !self.last_applied_zone.is_empty() && self.last_applied_zone != zone_id {
                self.last_applied_level.as_deref()
            } else {
                None
            };
            let native = loaded
                .iter()
                .find(|n| matches_zone_prefix(zone_id, n) && prev_override.is_none_or(|p| !p.eq_ignore_ascii_case(n)))
                .or_else(|| loaded.iter().find(|n| prev_override.is_none_or(|p| !p.eq_ignore_ascii_case(n))))
                .or_else(|| loaded.first())
                .cloned();
            if let Some(def) = native {
                self.zone_defaults.insert(zone_id.to_string(), def);
            }
        }

        let native_def = self.zone_defaults.get(zone_id).map(String::as_str);
        let Some((target, used_fallback)) = resolve_target_lighting_level(
            zone_id,
            self.desired_preset,
            native_def,
            &self.discovered_levels,
        ) else {
            self.target_lighting_level = None;
            self.used_cross_zone_fallback = false;
            self.active_lighting_level = loaded.first().cloned();
            self.phase = SwapPhase::Idle;
            self.needs_reconcile = false;
            return LightingSwapCommand::Noop;
        };

        self.target_lighting_level = Some(target.clone());
        self.used_cross_zone_fallback = used_fallback;

        let target_entry = entries.iter().find(|e| e.name.eq_ignore_ascii_case(&target));
        let target_ready = target_entry
            .is_some_and(|e| e.is_loaded && e.is_visible && e.should_be_loaded && !e.is_pending);
        let extras: Vec<String> = entries
            .iter()
            .filter(|e| {
                is_lighting_sublevel_name(&e.name)
                    && !e.name.eq_ignore_ascii_case(&target)
                    && (e.is_loaded || e.is_visible || e.should_be_loaded)
            })
            .map(|e| e.name.clone())
            .collect();

        if any_pending {
            self.phase_elapsed_secs += dt.max(0.0);
            if self.phase_elapsed_secs < SWAP_TIMEOUT_SECS {
                return LightingSwapCommand::WaitPending;
            }
            self.swaps_timed_out = self.swaps_timed_out.saturating_add(1);
            self.phase = SwapPhase::Idle;
            self.phase_elapsed_secs = 0.0;
        }

        if extras.is_empty() && target_ready {
            let finishing = self.pending_sync_loaded_levels || self.phase != SwapPhase::Idle;
            self.phase = SwapPhase::Idle;
            self.phase_elapsed_secs = 0.0;
            self.active_lighting_level = Some(target.clone());
            self.last_applied_zone = zone_id.to_string();
            self.last_applied_level = Some(target.clone());
            self.needs_reconcile = false;
            if finishing {
                self.pending_sync_loaded_levels = false;
                self.swaps_completed = self.swaps_completed.saturating_add(1);
                return LightingSwapCommand::FinishSyncLoadedLevels(target);
            }
            return LightingSwapCommand::Noop;
        }

        if !extras.is_empty() {
            if self.phase == SwapPhase::Unloading {
                self.phase_elapsed_secs += dt.max(0.0);
                let any_still_wanted = entries.iter().any(|e| {
                    extras.iter().any(|x| x.eq_ignore_ascii_case(&e.name)) && e.should_be_loaded
                });
                if !any_still_wanted && self.phase_elapsed_secs < SWAP_TIMEOUT_SECS {
                    return LightingSwapCommand::WaitPending;
                }
                if self.phase_elapsed_secs >= SWAP_TIMEOUT_SECS {
                    self.swaps_timed_out = self.swaps_timed_out.saturating_add(1);
                    self.phase_elapsed_secs = 0.0;
                }
            }
            if !self.pending_sync_loaded_levels {
                self.swaps_started = self.swaps_started.saturating_add(1);
                self.pending_sync_loaded_levels = true;
            }
            self.phase = SwapPhase::Unloading;
            self.phase_elapsed_secs = 0.0;
            return LightingSwapCommand::Unload(extras);
        }

        if self.phase == SwapPhase::Loading {
            self.phase_elapsed_secs += dt.max(0.0);
            if target_entry.is_some_and(|e| e.should_be_loaded)
                && self.phase_elapsed_secs < SWAP_TIMEOUT_SECS
            {
                return LightingSwapCommand::WaitPending;
            }
            if self.phase_elapsed_secs >= SWAP_TIMEOUT_SECS {
                self.swaps_timed_out = self.swaps_timed_out.saturating_add(1);
                self.phase_elapsed_secs = 0.0;
            }
        }
        if !self.pending_sync_loaded_levels {
            self.swaps_started = self.swaps_started.saturating_add(1);
            self.pending_sync_loaded_levels = true;
        }
        self.phase = SwapPhase::Loading;
        self.phase_elapsed_secs = 0.0;
        LightingSwapCommand::Load(target)
    }

    fn tick(&mut self, g: &EngineGlobals, dt: f32, zone_id: &str, paused: bool) {
        if crate::bridge::host_bridge().is_network_session_active() {
            return;
        }
        if paused || !world_state::is_playable_zone(zone_id) {
            if self.phase != SwapPhase::Idle {
                self.phase = SwapPhase::Idle;
                self.phase_elapsed_secs = 0.0;
                self.pending_sync_loaded_levels = false;
                self.needs_reconcile = true;
            }
            return;
        }
        if self.active_zone != zone_id {
            self.needs_reconcile = true;
            self.rescan_cooldown_secs = 0.0;
        }
        self.rescan_cooldown_secs = (self.rescan_cooldown_secs - dt).max(0.0);
        let should_poll = self.needs_reconcile
            || self.phase != SwapPhase::Idle
            || self.rescan_cooldown_secs <= 0.0;
        if !should_poll {
            return;
        }
        if self.phase == SwapPhase::Idle && !self.needs_reconcile {
            self.rescan_cooldown_secs = IDLE_RESCAN_SECS;
        }
        if unsafe { !is_streaming_manager_queue_idle(g) } {
            return;
        }
        let live = unsafe { collect_live_lighting_entries_ue(g) };
        if live.is_empty() {
            return;
        }
        let entries: Vec<LiveLightingEntry> = live.iter().map(|(e, _)| e.clone()).collect();
        match self.step_state_machine(zone_id, &entries, dt) {
            LightingSwapCommand::Noop | LightingSwapCommand::WaitPending => {}
            LightingSwapCommand::Unload(names) => {
                for nm in &names {
                    if let Some((_, objs)) = live.iter().find(|(e, _)| e.name.eq_ignore_ascii_case(nm)) {
                        for &obj in objs {
                            unsafe { set_level_streaming_active_ue(g, obj, false) };
                        }
                    }
                }
                logger::info("TIME_OF_DAY", &format!("unload zone={zone_id} levels={names:?}"));
            }
            LightingSwapCommand::Load(target) => {
                if let Some((_, objs)) = live.iter().find(|(e, _)| e.name.eq_ignore_ascii_case(&target)) {
                    if let Some(&primary) = objs.first() {
                        for &dup in objs.iter().skip(1) {
                            unsafe { set_level_streaming_active_ue(g, dup, false) };
                        }
                        unsafe { set_level_streaming_active_ue(g, primary, true) };
                        if self.swaps_timed_out > 0 {
                            unsafe { load_stream_level_via_manager_ue(g, &target) };
                        }
                        logger::info("TIME_OF_DAY", &format!("load zone={zone_id} target={target} fallback={}", self.used_cross_zone_fallback));
                    }
                }
            }
            LightingSwapCommand::FinishSyncLoadedLevels(target) => {
                if self.used_cross_zone_fallback {
                    if let Some((_, objs)) = live.iter().find(|(e, _)| e.name.eq_ignore_ascii_case(&target)) {
                        for &obj in objs {
                            unsafe { hide_cross_zone_lighting_meshes_ue(g, obj) };
                        }
                    }
                }
                unsafe { sync_streaming_manager_loaded_levels_ue(g) };
                logger::info("TIME_OF_DAY", &format!("ready zone={zone_id} active={target}"));
            }
        }
    }
}

pub fn init(globals: &'static EngineGlobals) {
    let _ = GLOBALS.set(globals);
    let preset = config_store::creative_snapshot().solo_time_of_day;
    LAST_CREATIVE_REV.store(config_store::creative_revision(), Ordering::Release);
    if let Ok(mut mgr) = manager_lock().lock() {
        mgr.reset();
        mgr.set_desired_preset(preset);
    }
    INITIALIZED.store(true, Ordering::Release);
}

pub fn on_engine_tick(dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !INITIALIZED.load(Ordering::Acquire) || host_bridge().is_network_session_active() {
            return;
        }
        let Some(g) = GLOBALS.get().copied() else {
            return;
        };
        let safe_dt = world_state::sanitize_dt(dt, 0.25);
        let rev = config_store::creative_revision();
        let preset_update = if rev != LAST_CREATIVE_REV.swap(rev, Ordering::AcqRel) {
            Some(config_store::creative_snapshot().solo_time_of_day)
        } else {
            None
        };
        let zone_id = world_state::current_location_id();
        let paused = world_state::is_cinematic_playing() || world_state::is_local_loading_screen();
        if let Ok(mut mgr) = manager_lock().lock() {
            if let Some(p) = preset_update {
                mgr.set_desired_preset(p);
            }
            mgr.tick(g, safe_dt, &zone_id, paused);
        }
    }));
}

pub fn on_process_event(_obj: *mut c_void, _func: *mut c_void, _parms: *mut c_void) -> bool {
    false
}

pub fn shutdown() {
    INITIALIZED.store(false, Ordering::Release);
    if let Ok(mut mgr) = manager_lock().lock() {
        mgr.reset();
    }
}

pub fn set_preset(preset: TimeOfDayPreset) -> Result<(), String> {
    match host_bridge().on_time_of_day_request(preset) {
        BridgeDecision::ApplyLocally => {}
        BridgeDecision::HandledExternally => return Ok(()),
        BridgeDecision::Denied(reason) => return Err(reason.to_string()),
    }
    config_store::update_creative(|c| {
        c.solo_time_of_day = preset;
    })?;
    if let Ok(mut mgr) = manager_lock().lock() {
        mgr.set_desired_preset(preset);
    }
    Ok(())
}

pub fn current_preset() -> TimeOfDayPreset {
    manager_lock()
        .lock()
        .map(|m| m.desired_preset)
        .unwrap_or_else(|_| config_store::creative_snapshot().solo_time_of_day)
}

unsafe fn read_gworld_ptr(g: &EngineGlobals) -> *mut UObject {
    let slot = if g.gworld != 0 { g.gworld } else { g.gworld_alt };
    if slot != 0 && is_readable_range(slot, size_of::<usize>()) {
        let ptr = *(slot as *const usize) as *mut UObject;
        if !ptr.is_null() && is_readable_range(ptr as usize, size_of::<UObject>()) {
            return ptr;
        }
    }
    core::ptr::null_mut()
}

unsafe fn enumerate_gworld_streaming_objects_ue(g: &EngineGlobals) -> Vec<*mut UObject> {
    let gworld = read_gworld_ptr(g);
    if !gworld.is_null() && !(*gworld).class_private.is_null() {
        if let Some(pool) = global_name_pool(g) {
            if let Some(info) =
                resolve_property_offset(&(*(*gworld).class_private).base, pool, "StreamingLevels")
            {
                let addr = (gworld as usize).saturating_add(info.offset);
                if is_readable_range(addr, size_of::<TArray<*mut UObject>>()) {
                    let arr = &*(addr as *const TArray<*mut UObject>);
                    let len = arr.len().min(512);
                    if len > 0
                        && !arr.data.is_null()
                        && is_readable_range(arr.data as usize, len * size_of::<*mut UObject>())
                    {
                        let mut out = Vec::with_capacity(len);
                        for i in 0..len {
                            let ptr = *arr.data.add(i);
                            if !ptr.is_null() && is_readable_range(ptr as usize, size_of::<UObject>()) {
                                out.push(ptr);
                            }
                        }
                        if !out.is_empty() {
                            return out;
                        }
                    }
                }
            }
        }
    }
    ue_ui::find_live_objects_by_class(g, "LevelStreamingDynamic")
        .into_iter()
        .filter(|&o| gworld.is_null() || (*o).outer_private == gworld)
        .collect()
}

fn aggregate_lighting_entries<T>(raw_items: Vec<(LiveLightingEntry, T)>) -> Vec<(LiveLightingEntry, Vec<T>)> {
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<(LiveLightingEntry, Vec<T>)> = Vec::new();
    for (entry, handle) in raw_items {
        let key = entry.name.to_ascii_lowercase();
        if let Some(&idx) = index_by_key.get(&key) {
            let (agg, handles) = &mut out[idx];
            agg.is_loaded |= entry.is_loaded;
            agg.is_visible |= entry.is_visible;
            agg.should_be_loaded |= entry.should_be_loaded;
            agg.is_pending |= entry.is_pending;
            handles.push(handle);
        } else {
            let idx = out.len();
            index_by_key.insert(key, idx);
            out.push((entry, vec![handle]));
        }
    }
    out
}

unsafe fn collect_live_lighting_entries_ue(g: &EngineGlobals) -> Vec<(LiveLightingEntry, Vec<*mut UObject>)> {
    let mut raw_items = Vec::new();
    for obj in enumerate_gworld_streaming_objects_ue(g) {
        let Some(raw) = read_streaming_package_name_ue(g, obj) else { continue };
        let short = short_sublevel_name(&raw);
        if !is_lighting_sublevel_name(short) {
            continue;
        }
        if let Some(entry) = query_streaming_entry_ue(g, obj, short) {
            raw_items.push((entry, obj));
        }
    }
    aggregate_lighting_entries(raw_items)
}

unsafe fn load_stream_level_via_manager_ue(g: &EngineGlobals, level_name: &str) {
    let Ok(fnm) = fname_from_str(g, level_name, EFindName::Add) else { return };
    with_mod_call_guard(|| {
        for mgr in ue_ui::find_live_objects_by_class(g, "BP_LevelStreamingManager_C") {
            if let Some(f) = ue_ui::find_fn_on_obj(g, mgr, "LoadStreamLevelCustom") {
                let mut p = ue_ui::DynParams::new();
                let _ = p.write_prop::<FName>(g, f, "LevelName", fnm);
                let _ = p.write_bool(g, f, "bMakeVisibleAfterLoad", true);
                let _ = p.write_bool(g, f, "bShouldBlockOnLoad", false);
                let _ = p.call(g, mgr, f);
            }
        }
    });
}

unsafe fn is_streaming_manager_queue_idle(g: &EngineGlobals) -> bool {
    let Some(pool) = global_name_pool(g) else { return false };
    let Some(mgr) = ue_ui::find_live_objects_by_class(g, "BP_LevelStreamingManager_C").into_iter().next() else {
        return true;
    };
    if mgr.is_null() || (*mgr).class_private.is_null() {
        return false;
    }
    let cls = &(*(*mgr).class_private).base;
    for prop in ["LevelsToLoad", "LevelsToUnload"] {
        if let Some(info) = resolve_property_offset(cls, pool, prop) {
            let addr = (mgr as usize).saturating_add(info.offset);
            if is_readable_range(addr, size_of::<TArray<u8>>()) && (*(addr as *const TArray<u8>)).len() > 0 {
                return false;
            }
        }
    }
    true
}

unsafe fn read_streaming_package_name_ue(g: &EngineGlobals, obj: *mut UObject) -> Option<String> {
    let pool = global_name_pool(g)?;
    if let Some(f) = ue_ui::find_fn_on_obj(g, obj, "GetWorldAssetPackageFName") {
        let mut p = ue_ui::DynParams::new();
        if p.call(g, obj, f).is_ok() {
            if let Some(fnm) = p.read_prop::<FName>(g, f, "ReturnValue") {
                if !fnm.is_none() {
                    if let Some(s) = pool.resolve_name(fnm) {
                        if !s.is_empty() && !s.eq_ignore_ascii_case("None") {
                            return Some(s);
                        }
                    }
                }
            }
        }
    }
    if !obj.is_null() && !(*obj).class_private.is_null() {
        if let Some(info) = resolve_property_offset(&(*(*obj).class_private).base, pool, "PackageNameToLoad") {
            let ptr = (obj as *const u8).add(info.offset) as *const FName;
            if is_readable_range(ptr as usize, size_of::<FName>()) {
                let fnm = *ptr;
                if !fnm.is_none() {
                    if let Some(s) = pool.resolve_name(fnm) {
                        if !s.is_empty() && !s.eq_ignore_ascii_case("None") {
                            return Some(s);
                        }
                    }
                }
            }
        }
    }
    None
}

unsafe fn call_bool_getter_ue(g: &EngineGlobals, obj: *mut UObject, fn_name: &str) -> Option<bool> {
    let f = ue_ui::find_fn_on_obj(g, obj, fn_name)?;
    let mut p = ue_ui::DynParams::new();
    p.call(g, obj, f).ok()?;
    p.read_prop::<u8>(g, f, "ReturnValue").map(|v| v != 0)
}

unsafe fn query_streaming_entry_ue(g: &EngineGlobals, obj: *mut UObject, name: &str) -> Option<LiveLightingEntry> {
    if obj.is_null() || !is_readable_range(obj as usize, size_of::<UObject>()) {
        return None;
    }
    Some(LiveLightingEntry {
        name: name.to_string(),
        is_loaded: call_bool_getter_ue(g, obj, "IsLevelLoaded").unwrap_or(false),
        is_visible: call_bool_getter_ue(g, obj, "IsLevelVisible").unwrap_or(false),
        should_be_loaded: call_bool_getter_ue(g, obj, "ShouldBeLoaded").unwrap_or(false),
        is_pending: call_bool_getter_ue(g, obj, "IsStreamingStatePending").unwrap_or(false),
    })
}

unsafe fn set_level_streaming_active_ue(g: &EngineGlobals, obj: *mut UObject, active: bool) {
    with_mod_call_guard(|| {
        let pair = if active {
            [("SetShouldBeLoaded", "bInShouldBeLoaded"), ("SetShouldBeVisible", "bInShouldBeVisible")]
        } else {
            [("SetShouldBeVisible", "bInShouldBeVisible"), ("SetShouldBeLoaded", "bInShouldBeLoaded")]
        };
        for (fn_name, param_name) in pair {
            if let Some(f) = ue_ui::find_fn_on_obj(g, obj, fn_name) {
                let mut p = ue_ui::DynParams::new();
                let _ = p.write_bool(g, f, param_name, active);
                let _ = p.call(g, obj, f);
            }
        }
    });
}

unsafe fn sync_streaming_manager_loaded_levels_ue(g: &EngineGlobals) {
    with_mod_call_guard(|| {
        for mgr in ue_ui::find_live_objects_by_class(g, "BP_LevelStreamingManager_C") {
            if let Some(f) = ue_ui::find_fn_on_obj(g, mgr, "UpdateLoadedLevels") {
                let mut p = ue_ui::DynParams::new();
                let _ = p.call(g, mgr, f);
            }
        }
    });
}

unsafe fn hide_cross_zone_lighting_meshes_ue(g: &EngineGlobals, ls_obj: *mut UObject) {
    let Some(lvl_fn) = ue_ui::find_fn_on_obj(g, ls_obj, "GetLoadedLevel") else { return };
    let mut p = ue_ui::DynParams::new();
    if p.call(g, ls_obj, lvl_fn).is_err() {
        return;
    }
    let Some(lvl) = p.read_prop::<*mut UObject>(g, lvl_fn, "ReturnValue") else { return };
    if lvl.is_null() {
        return;
    }
    let mut hidden = 0usize;
    with_mod_call_guard(|| {
        for cls in ["StaticMeshActor", "InstancedFoliageActor"] {
            for actor in ue_ui::find_live_objects_by_class(g, cls) {
                if (*actor).outer_private != lvl {
                    continue;
                }
                if let Some(col_fn) = ue_ui::find_fn_on_obj(g, actor, "SetActorEnableCollision") {
                    let mut cp = ue_ui::DynParams::new();
                    let _ = cp.write_bool(g, col_fn, "bNewActorEnableCollision", false);
                    let _ = cp.call(g, actor, col_fn);
                }
                if let Some(hide_fn) = ue_ui::find_fn_on_obj(g, actor, "SetActorHiddenInGame") {
                    let mut hp = ue_ui::DynParams::new();
                    let _ = hp.write_bool(g, hide_fn, "bNewHidden", true);
                    let _ = hp.call(g, actor, hide_fn);
                }
                hidden += 1;
            }
        }
    });
    if hidden > 0 {
        logger::info("TIME_OF_DAY", &format!("cross_zone_hidden_meshes count={hidden}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(name: &str, loaded: bool, vis: bool, should: bool, pending: bool) -> LiveLightingEntry {
        LiveLightingEntry {
            name: name.to_string(),
            is_loaded: loaded,
            is_visible: vis,
            should_be_loaded: should,
            is_pending: pending,
        }
    }

    #[test]
    fn lighting_state_machine_unloads_before_loading_and_supports_fallback() {
        assert!(is_lighting_sublevel_name("/Game/Maps/Lighting_Suburb01Day.Lighting_Suburb01Day"));
        assert!(is_lighting_sublevel_name("LightingScenario_TutHome_Night"));
        assert!(is_lighting_sublevel_name("LightingTrainFoggy"));
        assert!(!is_lighting_sublevel_name("Suburb01Edit"));

        let mut mgr = TimeOfDayManager::default();
        mgr.set_desired_preset(TimeOfDayPreset::Night);
        let step1 = [
            mk("Lighting_Suburb01Day", true, true, true, false),
            mk("Lighting_Suburb01Night", false, false, false, false),
        ];
        assert_eq!(
            mgr.step_state_machine("Suburb01", &step1, 0.016),
            LightingSwapCommand::Unload(vec!["Lighting_Suburb01Day".to_string()])
        );
        let step2 = [
            mk("Lighting_Suburb01Day", true, false, false, true),
            mk("Lighting_Suburb01Night", false, false, false, false),
        ];
        assert_eq!(mgr.step_state_machine("Suburb01", &step2, 0.016), LightingSwapCommand::WaitPending);
        let step3 = [
            mk("Lighting_Suburb01Day", false, false, false, false),
            mk("Lighting_Suburb01Night", false, false, false, false),
        ];
        assert_eq!(
            mgr.step_state_machine("Suburb01", &step3, 0.016),
            LightingSwapCommand::Load("Lighting_Suburb01Night".to_string())
        );
        let step4 = [
            mk("Lighting_Suburb01Day", false, false, false, false),
            mk("Lighting_Suburb01Night", true, true, true, false),
        ];
        assert_eq!(
            mgr.step_state_machine("Suburb01", &step4, 0.016),
            LightingSwapCommand::FinishSyncLoadedLevels("Lighting_Suburb01Night".to_string())
        );

        let fb = resolve_target_lighting_level(
            "School",
            TimeOfDayPreset::Day,
            Some("Lighting_SchoolNight"),
            &["Lighting_SchoolNight".to_string(), "Lighting_Suburb01Day".to_string()],
        );
        assert_eq!(fb, Some(("Lighting_Suburb01Day".to_string(), true)));

        let tut_night = resolve_target_lighting_level(
            "TutHome",
            TimeOfDayPreset::Night,
            Some("LightingScenario_TutHome_Dusk"),
            &[
                "LightingScenario_TutHome_Dusk".to_string(),
                "Lighting_SchoolNight".to_string(),
                "Lighting_DowntownNight".to_string(),
                "Lighting_Suburb01Night".to_string(),
                "Lighting_ApartmentNight".to_string(),
                "Lighting_Suburb03Night".to_string(),
            ],
        );
        assert_eq!(tut_night, Some(("Lighting_Suburb03Night".to_string(), true)));
    }
}
