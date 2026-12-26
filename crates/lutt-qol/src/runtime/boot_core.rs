//! Shared asynchronous boot sequence, AOB scanning, core hook install,
//! tick/ProcessEvent dispatch, and clean shutdown signaling.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use lutt_ue5::{
    fname_from_str, global_name_pool, is_readable_range, AobReport, EFindName, EngineGlobals,
    UObject,
};
use serde::Serialize;

use crate::bridge::host_bridge;
use crate::runtime::bg_playtest;
use crate::runtime::logger;
use crate::runtime::tick_perf::{record_tick_delta, sanitize_dt, snapshot_tick_perf, TickPerfSnapshot};

static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static BOOT_START_TIME: OnceLock<Instant> = OnceLock::new();
static RUNTIME_STATE: OnceLock<Mutex<RuntimeStatus>> = OnceLock::new();
static ENGINE_GLOBALS: OnceLock<EngineGlobals> = OnceLock::new();

static TICK_CALLBACK_HITS: AtomicU64 = AtomicU64::new(0);
static PE_CALLBACK_HITS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct BootConfig {
    pub wait_for_steam: bool,
    pub steam_wait_timeout: Duration,
    pub engine_ready_timeout: Duration,
}

impl Default for BootConfig {
    fn default() -> Self {
        Self {
            wait_for_steam: false,
            steam_wait_timeout: Duration::from_secs(15),
            engine_ready_timeout: Duration::from_secs(90),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AobEntryView {
    pub name: String,
    pub matched_aob: bool,
    pub expected_rva: usize,
    pub resolved_rva: usize,
    pub va: usize,
    pub exact_rva_match: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeStatus {
    pub boot_stage: String,
    pub boot_error: Option<String>,
    pub hooks_installed: bool,
    pub engine_ready: bool,
    pub fps_est: f32,
    pub aob_total: usize,
    pub aob_hits: usize,
    pub aob_exact_rva_matches: usize,
    pub aob_misses: Vec<String>,
    pub process_event_vtable_match: Option<bool>,
    pub aob_entries: Vec<AobEntryView>,
    pub tick_calls: u64,
    pub pe_calls: u64,
    pub cb_ticks: u64,
    pub cb_pe: u64,
    pub uptime_ms: u64,
    pub perf: Option<TickPerfSnapshot>,
}

impl Default for RuntimeStatus {
    fn default() -> Self {
        Self {
            boot_stage: "idle".to_string(),
            boot_error: None,
            hooks_installed: false,
            engine_ready: false,
            fps_est: 0.0,
            aob_total: 0,
            aob_hits: 0,
            aob_exact_rva_matches: 0,
            aob_misses: Vec::new(),
            process_event_vtable_match: None,
            aob_entries: Vec::new(),
            tick_calls: 0,
            pe_calls: 0,
            cb_ticks: 0,
            cb_pe: 0,
            uptime_ms: 0,
            perf: None,
        }
    }
}

fn state_lock() -> &'static Mutex<RuntimeStatus> {
    RUNTIME_STATE.get_or_init(|| Mutex::new(RuntimeStatus::default()))
}

pub fn mod_version() -> &'static str {
    host_bridge().mod_version()
}

pub fn current_globals() -> Option<&'static EngineGlobals> {
    ENGINE_GLOBALS.get()
}

pub fn is_shutting_down() -> bool {
    SHUTDOWN.load(Ordering::Acquire)
}

pub fn runtime_status_snapshot() -> RuntimeStatus {
    let mut snap = state_lock().lock().map(|s| s.clone()).unwrap_or_default();
    let cb_ticks = TICK_CALLBACK_HITS.load(Ordering::Relaxed);
    let cb_pe = PE_CALLBACK_HITS.load(Ordering::Relaxed);
    snap.cb_ticks = cb_ticks;
    snap.cb_pe = cb_pe;
    snap.uptime_ms = BOOT_START_TIME
        .get()
        .map(|t| t.elapsed().as_millis() as u64)
        .unwrap_or(0);
    if let Some(g) = ENGINE_GLOBALS.get() {
        let eng = lutt_ue5::engine_readiness_snapshot(g);
        snap.tick_calls = eng.tick_calls;
        snap.pe_calls = eng.process_event_calls;
        snap.perf = Some(snapshot_tick_perf(eng.tick_calls, cb_ticks));
    }
    snap
}

fn set_stage(stage: &str, err: Option<String>) {
    if let Ok(mut st) = state_lock().lock() {
        st.boot_stage = stage.to_string();
        if err.is_some() {
            st.boot_error = err;
        }
    }
}

fn is_critical_aob_name(name: &str) -> bool {
    matches!(
        name,
        "UObject::ProcessEvent"
            | "ProcessEvent"
            | "UGameEngine::Tick"
            | "GUObjectArray"
            | "FNamePool"
            | "GNames"
            | "GWorld"
            | "GMalloc"
    ) || name.starts_with("StaticFindObject")
}

/// Returns missing or zero-VA core symbols; non-empty keeps the proxy in passthrough mode.
pub fn critical_aob_misses(report: &AobReport, globals: &EngineGlobals) -> Vec<&'static str> {
    let mut missing: Vec<&'static str> = Vec::new();
    let mut push = |name: &'static str| {
        if !missing.contains(&name) {
            missing.push(name);
        }
    };
    for &miss in &report.misses {
        if is_critical_aob_name(miss) {
            push(miss);
        }
    }
    for entry in &report.entries {
        if is_critical_aob_name(entry.name) && (!entry.matched_aob || entry.va == 0) {
            push(entry.name);
        }
    }
    if globals.process_event == 0 { push("UObject::ProcessEvent"); }
    if globals.ugameengine_tick == 0 { push("UGameEngine::Tick"); }
    if globals.guobject_array == 0 { push("GUObjectArray"); }
    if globals.fname_pool == 0 { push("FNamePool"); }
    if globals.gworld == 0 { push("GWorld"); }
    if globals.gmalloc == 0 { push("GMalloc"); }
    if globals.static_find_object == 0 { push("StaticFindObject"); }
    if globals.static_find_object_fast == 0 { push("StaticFindObjectFast"); }
    if globals.static_find_object_fast_safe == 0 { push("StaticFindObjectFastSafe"); }
    if globals.static_find_object_fast_internal == 0 { push("StaticFindObjectFastInternal"); }
    missing
}

pub fn can_install_core_hooks(report: &AobReport, globals: &EngineGlobals) -> bool {
    critical_aob_misses(report, globals).is_empty()
}

fn record_aob_report(report: &AobReport) {
    let exact = report.entries.iter().filter(|e| e.exact_rva_match).count();
    if let Ok(mut st) = state_lock().lock() {
        st.aob_total = report.total;
        st.aob_hits = report.hits;
        st.aob_exact_rva_matches = exact;
        st.aob_misses = report.misses.iter().map(|s| (*s).to_string()).collect();
        st.process_event_vtable_match = report.process_event_vtable_match;
        st.aob_entries = report
            .entries
            .iter()
            .map(|e| AobEntryView {
                name: e.name.to_string(),
                matched_aob: e.matched_aob,
                expected_rva: e.expected_rva,
                resolved_rva: e.resolved_rva,
                va: e.va,
                exact_rva_match: e.exact_rva_match,
            })
            .collect();
    }
    let misses = if report.misses.is_empty() { "none".to_string() } else { report.misses.join(",") };
    logger::info(
        "AOB_SUMMARY",
        &format!(
            "total={} hits={} misses={} exact_rva={} pe_vtable_match={:?} miss_list=[{}]",
            report.total, report.hits, report.misses.len(), exact, report.process_event_vtable_match, misses
        ),
    );
}

/// Initialize logger, scan AOBs, wait for UE readiness, wire subsystems, and install hooks.
pub fn init_runtime(boot_cfg: BootConfig) {
    let _ = BOOT_START_TIME.set(Instant::now());
    let bg_cfg = bg_playtest::init_config();
    let log_path = logger::init(&bg_cfg.data_dir);
    crate::config_store::init(&bg_cfg.data_dir);
    logger::info(
        "BOOT",
        &format!(
            "edition={:?} version={} data_dir=\"{}\" log=\"{}\" bg_mode={}",
            host_bridge().edition(),
            mod_version(),
            bg_cfg.data_dir.display(),
            log_path.display(),
            bg_cfg.enabled
        ),
    );
    if bg_cfg.enabled {
        let (pt_ok, exec_ok) = bg_playtest::apply_unfocused_keepalive();
        logger::info("BG_KEEPALIVE", &format!("power_throttle_off={pt_ok} exec_state={exec_ok}"));
    }

    set_stage("scanning", None);
    let (globals, report) = match lutt_ue5::scan_all_symbols() {
        Ok(pair) => pair,
        Err(err) => {
            logger::error("AOB_SCAN", &format!("failed err=\"{err}\""));
            set_stage("failed", Some(err));
            return;
        }
    };
    record_aob_report(&report);
    let _ = ENGINE_GLOBALS.set(globals);
    let Some(g) = ENGINE_GLOBALS.get() else {
        set_stage("failed", Some("engine globals slot unavailable".to_string()));
        return;
    };

    if !can_install_core_hooks(&report, g) {
        let joined = critical_aob_misses(&report, g).join(",");
        logger::error("HOOKS_SKIPPED", &format!("missing=[{joined}]"));
        set_stage("failed", Some(format!("missing core symbols: {joined}")));
        return;
    }

    set_stage("waiting_engine", None);
    let wait_start = Instant::now();
    while !SHUTDOWN.load(Ordering::Acquire) {
        if lutt_ue5::is_engine_ready(g) {
            break;
        }
        if wait_start.elapsed() >= boot_cfg.engine_ready_timeout {
            let msg = "timed out waiting for engine readiness".to_string();
            logger::error("ENGINE_READY", &msg);
            set_stage("failed", Some(msg));
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if SHUTDOWN.load(Ordering::Acquire) {
        return;
    }

    crate::world_state::init(g);
    crate::save_router::init(g);
    let _ = crate::input::init(g, &bg_cfg.data_dir);
    let _ = crate::ui_core::init(g, &bg_cfg.data_dir);
    crate::graphics::init(g, &bg_cfg.data_dir);
    crate::camera_photo::init(g);
    crate::hud_reticle::init(g);
    crate::audio_mixer::init(g);
    crate::bugfixes::init(g);
    crate::deco_qol::init(g, &bg_cfg.data_dir);
    crate::saves::init(g, &bg_cfg.data_dir);
    crate::time_of_day::init(g);
    crate::flight::init(g);
    crate::cutscene_skip::init(g);
    crate::creative_tools::init(g, &bg_cfg.data_dir);
    crate::ui_qol::init(g, &bg_cfg.data_dir);

    set_stage("hooking", None);
    lutt_ue5::register_tick_callback(on_engine_tick);
    lutt_ue5::register_process_event_callback(on_process_event);

    match unsafe { lutt_ue5::install_core_hooks(g) } {
        Ok(()) => {
            if let Ok(mut st) = state_lock().lock() {
                st.hooks_installed = true;
                st.engine_ready = true;
            }
            logger::info(
                "HOOKS_INSTALLED",
                &format!("pe=0x{:x} tick=0x{:x}", g.process_event, g.ugameengine_tick),
            );
            set_stage("ready", None);
        }
        Err(err) => {
            logger::error("HOOKS_INSTALLED", &format!("err=\"{err}\""));
            set_stage("failed", Some(err));
            return;
        }
    }

    run_heartbeat_loop(g);
}

/// Initialize shared QoL subsystems when a host DLL owns AOB scanning, hooks, and RPC.
pub fn init_hosted_subsystems(globals: &'static EngineGlobals, data_dir: &Path) {
    SHUTDOWN.store(false, Ordering::Release);
    let _ = bg_playtest::init_config();
    let _ = BOOT_START_TIME.set(Instant::now());
    let _ = ENGINE_GLOBALS.set(*globals);
    let g = ENGINE_GLOBALS.get().unwrap_or(globals);
    crate::config_store::init(data_dir);
    crate::world_state::init(g);
    crate::save_router::init(g);
    let _ = crate::input::init(g, data_dir);
    let _ = crate::ui_core::init(g, data_dir);
    crate::graphics::init(g, data_dir);
    crate::camera_photo::init(g);
    crate::hud_reticle::init(g);
    crate::audio_mixer::init(g);
    crate::bugfixes::init(g);
    crate::deco_qol::init(g, data_dir);
    crate::saves::init(g, data_dir);
    crate::time_of_day::init(g);
    crate::flight::init(g);
    crate::cutscene_skip::init(g);
    crate::creative_tools::init(g, data_dir);
    crate::ui_qol::init(g, data_dir);
    if let Ok(mut st) = state_lock().lock() {
        st.hooks_installed = true;
        st.engine_ready = true;
        st.boot_stage = "ready".to_string();
    }
}

/// Run one tick across all hosted QoL subsystems without invoking host extra-tick callbacks.
pub fn tick_hosted_subsystems(engine: *mut c_void, safe_dt: f32, b_idle_mode: bool) {
    if SHUTDOWN.load(Ordering::Acquire) {
        return;
    }
    let tick_start = Instant::now();
    let clamped_dt = sanitize_dt(safe_dt);
    TICK_CALLBACK_HITS.fetch_add(1, Ordering::Relaxed);

    if bg_playtest::vcursor_env_active() {
        bg_playtest::tick_virtual_cursor();
    }

    crate::world_state::on_engine_tick(clamped_dt);
    crate::save_router::on_engine_tick();
    crate::input::on_engine_tick(engine, clamped_dt, b_idle_mode);
    crate::ui_core::on_engine_tick(engine, clamped_dt, b_idle_mode);
    crate::graphics::on_engine_tick(clamped_dt);
    crate::camera_photo::on_engine_tick(clamped_dt);
    crate::hud_reticle::on_engine_tick(clamped_dt);
    crate::audio_mixer::on_engine_tick(clamped_dt);
    crate::bugfixes::on_engine_tick(clamped_dt);
    crate::deco_qol::on_engine_tick(clamped_dt);
    crate::saves::on_engine_tick(clamped_dt);
    crate::time_of_day::on_engine_tick(clamped_dt);
    crate::flight::on_engine_tick(clamped_dt);
    crate::cutscene_skip::on_engine_tick(clamped_dt);
    crate::creative_tools::on_engine_tick(clamped_dt);
    crate::ui_qol::on_engine_tick(clamped_dt);

    record_tick_delta((tick_start.elapsed().as_secs_f64() * 1000.0) as f32);
}

/// Dispatch a ProcessEvent call across hosted QoL subsystems without host callbacks or detour teardown.
pub fn process_event_hosted_subsystems(
    obj: *mut c_void,
    func: *mut c_void,
    parms: *mut c_void,
) -> bool {
    if SHUTDOWN.load(Ordering::Acquire) {
        return false;
    }
    PE_CALLBACK_HITS.fetch_add(1, Ordering::Relaxed);

    if crate::bugfixes::on_process_event(obj, func, parms) { return true; }
    if crate::input::on_process_event(obj, func, parms) { return true; }
    if crate::ui_core::on_process_event(obj, func, parms) { return true; }
    if crate::ui_qol::on_process_event(obj, func, parms) { return true; }
    if crate::graphics::on_process_event(obj, func, parms) { return true; }
    if crate::camera_photo::on_process_event(obj, func, parms) { return true; }
    if crate::hud_reticle::on_process_event(obj, func, parms) { return true; }
    if crate::audio_mixer::on_process_event(obj, func, parms) { return true; }
    if crate::deco_qol::on_process_event(obj, func, parms) { return true; }
    if crate::time_of_day::on_process_event(obj, func, parms) { return true; }
    if crate::flight::on_process_event(obj, func, parms) { return true; }
    if crate::cutscene_skip::on_process_event(obj, func, parms) { return true; }
    if crate::creative_tools::on_process_event(obj, func, parms) { return true; }
    if crate::save_router::on_process_event(obj, func, parms) { return true; }
    false
}

/// Shut down hosted QoL subsystems cleanly without unhooking host-owned core detours.
pub fn shutdown_hosted_subsystems() {
    if SHUTDOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    bg_playtest::deactivate_virtual_cursor();
    shutdown_subsystems();
    bg_playtest::uninstall_virtual_cursor();
}

fn run_heartbeat_loop(globals: &EngineGlobals) {
    let mut prev_ticks = lutt_ue5::engine_readiness_snapshot(globals).tick_calls;
    let mut prev_time = Instant::now();
    while !SHUTDOWN.load(Ordering::Acquire) {
        for _ in 0..50 {
            if SHUTDOWN.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let snap = lutt_ue5::engine_readiness_snapshot(globals);
        let dt = prev_time.elapsed().as_secs_f32().max(0.001);
        let fps = (snap.tick_calls.saturating_sub(prev_ticks) as f32) / dt;
        prev_ticks = snap.tick_calls;
        prev_time = Instant::now();
        if let Ok(mut st) = state_lock().lock() {
            st.fps_est = fps;
            st.engine_ready = lutt_ue5::is_engine_ready(globals);
        }
    }
}

const UE_EXIT_FUNC_NAMES: &[&str] = &["PreExit", "RequestExit", "ReceiveShutdown", "Shutdown", "QuitGame"];
static UE_EXIT_FNAME_IDS: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];

fn refresh_exit_fname_cache(g: &EngineGlobals) {
    for (idx, name) in UE_EXIT_FUNC_NAMES.iter().enumerate() {
        if UE_EXIT_FNAME_IDS[idx].load(Ordering::Relaxed) == 0 {
            if let Ok(fnm) = unsafe { fname_from_str(g, name, EFindName::Find) } {
                if fnm.comparison_index != 0 {
                    UE_EXIT_FNAME_IDS[idx].store(fnm.comparison_index, Ordering::Release);
                }
            }
        }
    }
}

unsafe fn uobject_class_name(g: &EngineGlobals, obj: *mut UObject) -> Option<String> {
    if obj.is_null() || !is_readable_range(obj as usize, core::mem::size_of::<UObject>()) {
        return None;
    }
    let cls = (*obj).class_private;
    if cls.is_null() || !is_readable_range(cls as usize, core::mem::size_of::<UObject>()) {
        return None;
    }
    global_name_pool(g)?.resolve_name((*cls).base.base.base.name_private)
}

fn check_ue_exit_process_event(obj: *mut c_void, func: *mut c_void) -> Option<&'static str> {
    if obj.is_null() || func.is_null() || !is_readable_range(func as usize, core::mem::size_of::<UObject>()) {
        return None;
    }
    let fn_id = unsafe { (*(func as *mut UObject)).name_private.comparison_index };
    if fn_id == 0 {
        return None;
    }
    for (idx, slot) in UE_EXIT_FNAME_IDS.iter().enumerate() {
        if slot.load(Ordering::Relaxed) == fn_id {
            let name = UE_EXIT_FUNC_NAMES[idx];
            if matches!(name, "PreExit" | "RequestExit") {
                return Some(name);
            }
            if let Some(g) = ENGINE_GLOBALS.get() {
                if let Some(cls) = unsafe { uobject_class_name(g, obj as *mut UObject) } {
                    if cls.contains("GameInstance") || cls.contains("GameEngine")
                        || (name == "QuitGame" && cls.contains("KismetSystemLibrary"))
                    {
                        return Some(name);
                    }
                }
            }
        }
    }
    None
}

fn on_engine_tick(engine: *mut c_void, delta_seconds: f32, b_idle_mode: bool) {
    if SHUTDOWN.load(Ordering::Acquire) {
        return;
    }
    let tick_start = Instant::now();
    let safe_dt = sanitize_dt(delta_seconds);
    let hits = TICK_CALLBACK_HITS.fetch_add(1, Ordering::Relaxed);
    if hits % 120 == 0 {
        if let Some(g) = ENGINE_GLOBALS.get() {
            refresh_exit_fname_cache(g);
        }
    }

    if bg_playtest::vcursor_env_active() {
        bg_playtest::tick_virtual_cursor();
    }

    crate::world_state::on_engine_tick(safe_dt);
    crate::save_router::on_engine_tick();
    crate::input::on_engine_tick(engine, safe_dt, b_idle_mode);
    crate::ui_core::on_engine_tick(engine, safe_dt, b_idle_mode);
    crate::graphics::on_engine_tick(safe_dt);
    crate::camera_photo::on_engine_tick(safe_dt);
    crate::hud_reticle::on_engine_tick(safe_dt);
    crate::audio_mixer::on_engine_tick(safe_dt);
    crate::bugfixes::on_engine_tick(safe_dt);
    crate::deco_qol::on_engine_tick(safe_dt);
    crate::saves::on_engine_tick(safe_dt);
    crate::time_of_day::on_engine_tick(safe_dt);
    crate::flight::on_engine_tick(safe_dt);
    crate::cutscene_skip::on_engine_tick(safe_dt);
    crate::creative_tools::on_engine_tick(safe_dt);
    crate::ui_qol::on_engine_tick(safe_dt);

    if let Some(g) = ENGINE_GLOBALS.get() {
        host_bridge().on_extra_tick(g, safe_dt);
    }
    record_tick_delta((tick_start.elapsed().as_secs_f64() * 1000.0) as f32);
}

fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    if SHUTDOWN.load(Ordering::Acquire) {
        return false;
    }
    if let Some(reason) = check_ue_exit_process_event(obj, func) {
        shutdown_on_ue_exit(reason);
        return false;
    }
    PE_CALLBACK_HITS.fetch_add(1, Ordering::Relaxed);

    if crate::bugfixes::on_process_event(obj, func, parms) { return true; }
    if crate::input::on_process_event(obj, func, parms) { return true; }
    if crate::ui_core::on_process_event(obj, func, parms) { return true; }
    if crate::ui_qol::on_process_event(obj, func, parms) { return true; }
    if crate::graphics::on_process_event(obj, func, parms) { return true; }
    if crate::camera_photo::on_process_event(obj, func, parms) { return true; }
    if crate::hud_reticle::on_process_event(obj, func, parms) { return true; }
    if crate::audio_mixer::on_process_event(obj, func, parms) { return true; }
    if crate::deco_qol::on_process_event(obj, func, parms) { return true; }
    if crate::time_of_day::on_process_event(obj, func, parms) { return true; }
    if crate::flight::on_process_event(obj, func, parms) { return true; }
    if crate::cutscene_skip::on_process_event(obj, func, parms) { return true; }
    if crate::creative_tools::on_process_event(obj, func, parms) { return true; }
    if crate::save_router::on_process_event(obj, func, parms) { return true; }

    if let Some(g) = ENGINE_GLOBALS.get() {
        if host_bridge().on_extra_process_event(g, obj, func, parms) {
            return true;
        }
    }
    false
}

fn shutdown_subsystems() {
    bg_playtest::deactivate_virtual_cursor();
    host_bridge().on_shutdown();
    crate::ui_qol::shutdown();
    crate::creative_tools::shutdown();
    crate::cutscene_skip::shutdown();
    crate::flight::shutdown();
    crate::time_of_day::shutdown();
    crate::saves::shutdown();
    crate::deco_qol::shutdown();
    crate::bugfixes::shutdown();
    crate::audio_mixer::shutdown();
    crate::hud_reticle::shutdown();
    crate::camera_photo::shutdown();
    crate::graphics::shutdown();
    crate::ui_core::shutdown();
    crate::input::shutdown();
    crate::save_router::shutdown();
}

/// Tear down subsystems inside UE exit callbacks without unhooking active trampolines.
pub fn shutdown_on_ue_exit(reason: &str) {
    if SHUTDOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    logger::info("SHUTDOWN", &format!("ue_exit=true reason={reason}"));
    shutdown_subsystems();
}

/// Stop background loops, tear down subsystems, and remove core detours on detach.
pub fn request_shutdown() {
    let already_shut = SHUTDOWN.swap(true, Ordering::SeqCst);
    if !already_shut {
        shutdown_subsystems();
    }
    let _ = unsafe { lutt_ue5::remove_core_hooks() };
    bg_playtest::uninstall_virtual_cursor();
    logger::info("SHUTDOWN", "clean_detach=true");
}

#[cfg(test)]
mod tests {
    use super::*;
    use lutt_ue5::AobEntry;

    fn valid_globals() -> EngineGlobals {
        EngineGlobals {
            image_base: 0x14000_0000,
            image_size: 0x1000_0000,
            guobject_array: 0x14001_0000,
            fname_pool: 0x14002_0000,
            b_name_pool_init: 0x14002_1000,
            gworld: 0x14003_0000,
            gengine: 0x14004_0000,
            gmalloc: 0x14005_0000,
            process_event: 0x14006_0000,
            ugameengine_tick: 0x14007_0000,
            static_find_object: 0x14008_0000,
            static_find_object_fast: 0x14008_1000,
            static_find_object_fast_safe: 0x14008_2000,
            static_find_object_fast_internal: 0x14008_3000,
            ..EngineGlobals::default()
        }
    }

    #[test]
    fn fail_closed_on_missing_core_symbols() {
        let g = valid_globals();
        let rep = AobReport {
            total: 10,
            hits: 10,
            misses: Vec::new(),
            entries: vec![AobEntry {
                name: "UObject::ProcessEvent",
                matched_aob: true,
                expected_rva: 0x6_0000,
                resolved_rva: 0x6_0000,
                va: 0x14006_0000,
                exact_rva_match: true,
            }],
            process_event_vtable_match: Some(true),
        };
        assert!(can_install_core_hooks(&rep, &g));

        let mut missing_opt = rep.clone();
        missing_opt.misses.push("IConsoleManager::SetupSingleton");
        assert!(can_install_core_hooks(&missing_opt, &g));

        let mut missing_core = rep;
        missing_core.misses.push("UObject::ProcessEvent");
        assert!(!can_install_core_hooks(&missing_core, &g));
        assert!(check_ue_exit_process_event(core::ptr::null_mut(), core::ptr::null_mut()).is_none());
    }
}
