//! Graphics preset, resolution lock, upscaling, main-menu FPS cap, and CVar tuning subsystem.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::{
    DisplayConfig, FullscreenPref, GraphicsConfig, GraphicsPreset, LumenGiMode, LumenReflMode,
    QolConfig, TriToggle, VsyncMode,
};
use lutt_ue5::cvar::{
    dump_cvar_flags_matrix, get_console_manager, set_cvar_safe, CvarFlagsSnapshot, CvarWriteResult,
};
use lutt_ue5::user_settings::{
    apply_resolution_settings, apply_settings, get_game_user_settings, save_settings,
    set_frame_rate_limit, set_fullscreen_mode, set_screen_resolution, set_vsync_enabled, FIntPoint,
};
use lutt_ue5::{
    fname_from_str, global_name_pool, is_engine_ready, EFindName, EngineGlobals, UObject,
};

use crate::config_store;
use crate::runtime::logger;
use crate::ui_core::registry::ue_ui;
use crate::world_state;

pub const DISPLAY_REVERT_TIMEOUT_SECS: f32 = 15.0;

/// All 34 scalability, Lumen probe-gather, and frame-pacing CVars verified in UE 5.4.4 Shipping.
/// `sg.*` entries appear before `r.DynamicGlobalIlluminationMethod` / `r.Lumen.*` so baseline
/// restores cannot let scalability callbacks overwrite explicit Lumen overrides.
pub const VERIFIED_RDATA_CVARS: &[&str] = &[
    "t.MaxFPS",
    "r.VSync",
    "r.FinishCurrentFrame",
    "r.GTSyncType",
    "r.ScreenPercentage",
    "r.AntiAliasingMethod",
    "r.TemporalAA.Upsampling",
    "r.TSR.History.ScreenPercentage",
    "sg.ViewDistanceQuality",
    "sg.ShadowQuality",
    "sg.GlobalIlluminationQuality",
    "sg.ReflectionQuality",
    "sg.AntiAliasingQuality",
    "sg.PostProcessQuality",
    "sg.TextureQuality",
    "sg.EffectsQuality",
    "sg.FoliageQuality",
    "sg.ShadingQuality",
    "r.DynamicGlobalIlluminationMethod",
    "r.ReflectionMethod",
    "r.Lumen.DiffuseIndirect.Allow",
    "r.Lumen.Reflections.Allow",
    "r.Lumen.ScreenProbeGather.DownsampleFactor",
    "r.Lumen.ScreenProbeGather.TracingOctahedronResolution",
    "r.Shadow.Virtual.Enable",
    "r.ShadowQuality",
    "r.Shadow.MaxResolution",
    "r.Nanite",
    "r.ViewDistanceScale",
    "foliage.DensityScale",
    "r.VolumetricFog",
    "r.VolumetricFog.GridPixelSize",
    "r.Fog",
    "r.SSFS",
];

#[derive(Default)]
struct GraphicsFnameIds {
    ready: AtomicBool,
    receive_init: AtomicU32,
    apply_all_user_options: AtomicU32,
    construct: AtomicU32,
}

struct PendingDisplayChange {
    target: DisplayConfig,
    previous: DisplayConfig,
    revert_remaining: f32,
    apply_on_tick: bool,
    reverting: bool,
}

struct GraphicsState {
    last_qol_rev: u64,
    last_in_main_menu: bool,
    last_fps_cap_pushed: Option<u32>,
    lumen_gi_overridden: bool,
    cvar_matrix_dumped: bool,
    cvar_matrix: Vec<CvarFlagsSnapshot>,
    vanilla_baseline: Vec<(&'static str, String)>,
    reapply_delay_secs: Option<f32>,
    pending_display: Option<PendingDisplayChange>,
    pending_vanilla_restore: bool,
    dt_samples: Vec<f32>,
    qa_travel_req: Option<String>,
}

impl Default for GraphicsState {
    fn default() -> Self {
        Self {
            last_qol_rev: 0,
            last_in_main_menu: false,
            last_fps_cap_pushed: None,
            lumen_gi_overridden: false,
            cvar_matrix_dumped: false,
            cvar_matrix: Vec::new(),
            vanilla_baseline: Vec::new(),
            reapply_delay_secs: None,
            pending_display: None,
            pending_vanilla_restore: false,
            dt_samples: Vec::with_capacity(240),
            qa_travel_req: None,
        }
    }
}

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static STATE: OnceLock<Mutex<GraphicsState>> = OnceLock::new();
static REFRESH_CVAR_MATRIX: AtomicBool = AtomicBool::new(false);
static CVAR_MATRIX_GEN: AtomicU64 = AtomicU64::new(0);
static FNAMES: GraphicsFnameIds = GraphicsFnameIds {
    ready: AtomicBool::new(false),
    receive_init: AtomicU32::new(0),
    apply_all_user_options: AtomicU32::new(0),
    construct: AtomicU32::new(0),
};

fn state_lock() -> &'static Mutex<GraphicsState> {
    STATE.get_or_init(|| Mutex::new(GraphicsState::default()))
}

#[inline]
pub(crate) fn fullscreen_pref_to_ue_mode(mode: FullscreenPref) -> Option<u8> {
    match mode {
        FullscreenPref::Vanilla => None,
        FullscreenPref::Fullscreen => Some(0),
        FullscreenPref::Borderless => Some(1),
        FullscreenPref::Windowed => Some(2),
    }
}

/// Build the ordered list of `(cvar_name, value)` updates for a config snapshot.
pub(crate) fn build_cvar_plan(
    cfg: &QolConfig,
    in_main_menu: bool,
    last_fps_cap_pushed: Option<u32>,
    lumen_gi_overridden: bool,
) -> Vec<(&'static str, String)> {
    let mut out = Vec::with_capacity(28);
    let g = &cfg.graphics;

    // Main-menu FPS cap overrides gameplay cap while in Home_Int_MENU.
    let target_fps = if in_main_menu && cfg.display.main_menu_fps_cap > 0 {
        Some(cfg.display.main_menu_fps_cap)
    } else if cfg.display.fps_cap > 0 {
        Some(cfg.display.fps_cap)
    } else if last_fps_cap_pushed.unwrap_or(0) > 0 {
        Some(0)
    } else {
        None
    };
    if let Some(fps) = target_fps {
        out.push(("t.MaxFPS", fps.to_string()));
    }

    match cfg.display.vsync {
        VsyncMode::Vanilla => {}
        VsyncMode::Off => out.push(("r.VSync", "0".to_string())),
        VsyncMode::On => out.push(("r.VSync", "1".to_string())),
    }

    if g.screen_percentage >= 50.0 {
        out.push(("r.ScreenPercentage", format!("{:.0}", g.screen_percentage.clamp(50.0, 100.0))));
        if g.screen_percentage < 99.5 {
            out.push(("r.TemporalAA.Upsampling", "1".to_string()));
        }
    }
    if let Some(aa) = g.aa_method.cvar_value() {
        out.push(("r.AntiAliasingMethod", aa.to_string()));
    }
    if g.tsr_history_pct == 100 || g.tsr_history_pct == 200 {
        out.push(("r.TSR.History.ScreenPercentage", g.tsr_history_pct.to_string()));
    }
    if g.sharpen >= 0.0 {
        out.push(("r.Tonemapper.Sharpen", format!("{:.2}", g.sharpen.clamp(0.0, 1.0))));
    }
    if let Some(v) = g.volumetric_fog.cvar_value() {
        out.push(("r.VolumetricFog", v.to_string()));
        let grid = match g.preset {
            GraphicsPreset::LowEndIgpu => Some("32"),
            GraphicsPreset::LaptopSaver | GraphicsPreset::D3DMetalMac => Some("16"),
            GraphicsPreset::Balanced => Some("8"),
            _ => None,
        };
        if let Some(px) = grid {
            out.push(("r.VolumetricFog.GridPixelSize", px.to_string()));
        }
    }
    if let Some(v) = g.fog_scattering_ssfs.cvar_value() {
        out.push(("r.SSFS", v.to_string()));
    }
    // UE 5.4 scalability trap: `sg.GlobalIlluminationQuality` overwrites
    // `r.DynamicGlobalIlluminationMethod` and `r.Lumen.DiffuseIndirect.Allow`.
    // Always set `sg.GlobalIlluminationQuality` first, then explicit Lumen CVars.
    match g.lumen_gi {
        LumenGiMode::Vanilla => {
            // Reset to stock DGIM=0 whenever a non-Vanilla preset is active or Lumen was toggled on earlier.
            if g.preset != GraphicsPreset::Vanilla || lumen_gi_overridden {
                out.push(("sg.GlobalIlluminationQuality", "3".to_string()));
                out.push(("r.DynamicGlobalIlluminationMethod", "0".to_string()));
                out.push(("r.Lumen.DiffuseIndirect.Allow", "1".to_string()));
                out.push(("r.Lumen.ScreenProbeGather.DownsampleFactor", "16".to_string()));
                out.push(("r.Lumen.ScreenProbeGather.TracingOctahedronResolution", "8".to_string()));
            }
        }
        LumenGiMode::Off => {
            out.push(("sg.GlobalIlluminationQuality", "0".to_string()));
            out.push(("r.DynamicGlobalIlluminationMethod", "0".to_string()));
            out.push(("r.Lumen.DiffuseIndirect.Allow", "0".to_string()));
        }
        LumenGiMode::Lumen => {
            out.push(("sg.GlobalIlluminationQuality", "3".to_string()));
            out.push(("r.DynamicGlobalIlluminationMethod", "1".to_string()));
            out.push(("r.Lumen.DiffuseIndirect.Allow", "1".to_string()));
            out.push(("r.Lumen.ScreenProbeGather.DownsampleFactor", "16".to_string()));
            out.push(("r.Lumen.ScreenProbeGather.TracingOctahedronResolution", "8".to_string()));
        }
        LumenGiMode::FastLumen => {
            out.push(("sg.GlobalIlluminationQuality", "1".to_string()));
            out.push(("r.DynamicGlobalIlluminationMethod", "1".to_string()));
            out.push(("r.Lumen.DiffuseIndirect.Allow", "1".to_string()));
            out.push(("r.Lumen.ScreenProbeGather.DownsampleFactor", "32".to_string()));
            out.push(("r.Lumen.ScreenProbeGather.TracingOctahedronResolution", "8".to_string()));
        }
        LumenGiMode::UltraLowLumen => {
            out.push(("sg.GlobalIlluminationQuality", "0".to_string()));
            out.push(("r.DynamicGlobalIlluminationMethod", "1".to_string()));
            out.push(("r.Lumen.DiffuseIndirect.Allow", "1".to_string()));
            out.push(("r.Lumen.ScreenProbeGather.DownsampleFactor", "32".to_string()));
            out.push(("r.Lumen.ScreenProbeGather.TracingOctahedronResolution", "4".to_string()));
        }
    }
    match g.lumen_reflections {
        LumenReflMode::Vanilla => {}
        LumenReflMode::Off => {
            out.push(("r.ReflectionMethod", "0".to_string()));
            out.push(("r.Lumen.Reflections.Allow", "0".to_string()));
            out.push(("sg.ReflectionQuality", "0".to_string()));
        }
        LumenReflMode::Ssr => {
            out.push(("r.ReflectionMethod", "2".to_string()));
            out.push(("r.Lumen.Reflections.Allow", "0".to_string()));
        }
        LumenReflMode::Lumen => {
            out.push(("r.ReflectionMethod", "1".to_string()));
            out.push(("r.Lumen.Reflections.Allow", "1".to_string()));
        }
    }
    if (0..=3).contains(&g.shadow_quality) {
        out.push(("r.ShadowQuality", g.shadow_quality.to_string()));
        out.push(("sg.ShadowQuality", g.shadow_quality.to_string()));
        let res = match g.shadow_quality { 0 => "512", 1 => "1024", 2 => "2048", _ => "4096" };
        out.push(("r.Shadow.MaxResolution", res.to_string()));
    }
    if let Some(v) = g.virtual_shadow_maps.cvar_value() {
        out.push(("r.Shadow.Virtual.Enable", v.to_string()));
    }
    if (0..=3).contains(&g.view_distance_quality) {
        out.push(("sg.ViewDistanceQuality", g.view_distance_quality.to_string()));
        let scale = match g.view_distance_quality { 0 => "0.5", 1 => "0.75", _ => "1.0" };
        out.push(("r.ViewDistanceScale", scale.to_string()));
    }
    if (0..=3).contains(&g.effects_quality) {
        out.push(("sg.EffectsQuality", g.effects_quality.to_string()));
    }
    if (0..=3).contains(&g.foliage_quality) {
        out.push(("sg.FoliageQuality", g.foliage_quality.to_string()));
        let d = match g.foliage_quality { 0 => "0.4", 1 => "0.7", _ => "1.0" };
        out.push(("foliage.DensityScale", d.to_string()));
    }
    if (0..=3).contains(&g.post_process_quality) {
        out.push(("sg.PostProcessQuality", g.post_process_quality.to_string()));
    }
    match g.motion_blur {
        TriToggle::Vanilla => {}
        TriToggle::Off => out.push(("r.MotionBlurQuality", "0".to_string())),
        TriToggle::On => out.push(("r.MotionBlurQuality", "4".to_string())),
    }
    out
}

pub(crate) fn vanilla_restore_cvars() -> &'static [(&'static str, &'static str)] {
    &[
        ("t.MaxFPS", "0"),
        ("r.ScreenPercentage", "100"),
        ("r.AntiAliasingMethod", "1"),
        ("r.TSR.History.ScreenPercentage", "200"),
        ("r.Tonemapper.Sharpen", "0.0"),
        ("r.VolumetricFog", "1"),
        ("r.VolumetricFog.GridPixelSize", "8"),
        ("r.SSFS", "1"),
        ("sg.ViewDistanceQuality", "3"),
        ("sg.ShadowQuality", "3"),
        ("sg.GlobalIlluminationQuality", "3"),
        ("sg.ReflectionQuality", "3"),
        ("sg.EffectsQuality", "3"),
        ("sg.FoliageQuality", "3"),
        ("sg.PostProcessQuality", "3"),
        ("r.DynamicGlobalIlluminationMethod", "0"),
        ("r.Lumen.DiffuseIndirect.Allow", "1"),
        ("r.Lumen.ScreenProbeGather.DownsampleFactor", "16"),
        ("r.Lumen.ScreenProbeGather.TracingOctahedronResolution", "8"),
        ("r.ReflectionMethod", "2"),
        ("r.Lumen.Reflections.Allow", "1"),
        ("r.Shadow.Virtual.Enable", "1"),
        ("r.ShadowQuality", "1"),
        ("r.Shadow.MaxResolution", "2048"),
        ("r.ViewDistanceScale", "1.0"),
        ("foliage.DensityScale", "1.0"),
        ("r.MotionBlurQuality", "4"),
    ]
}

fn cache_fname_ids(g: &EngineGlobals) {
    let set = |slot: &AtomicU32, name: &str| {
        if slot.load(Ordering::Relaxed) == 0 {
            if let Ok(fnm) = unsafe { fname_from_str(g, name, EFindName::Find) } {
                if fnm.comparison_index != 0 {
                    slot.store(fnm.comparison_index, Ordering::Release);
                }
            }
        }
    };
    set(&FNAMES.receive_init, "ReceiveInit");
    set(&FNAMES.apply_all_user_options, "ApplyAllUserOptions");
    set(&FNAMES.construct, "Construct");
    FNAMES.ready.store(true, Ordering::Release);
}

fn is_in_main_menu_zone() -> bool {
    world_state::current_location_id().eq_ignore_ascii_case("Home_Int_MENU")
}

unsafe fn apply_snow_particles_toggle(g: &EngineGlobals, setting: TriToggle) {
    if setting == TriToggle::Vanilla {
        return;
    }
    let enabled = setting == TriToggle::On;
    let actors = ue_ui::find_live_objects_by_class(g, "BP_EasySnow_Games_C");
    for actor in actors {
        if let Some(snow_ns) = ue_ui::read_obj_prop(g, actor, "SnowNS") {
            if let Some(fn_vis) = ue_ui::find_fn_on_obj(g, snow_ns, "SetVisibility") {
                let mut p = ue_ui::DynParams::new();
                p.write_bool(g, fn_vis, "bNewVisibility", enabled);
                p.write_bool(g, fn_vis, "bPropagateToChildren", false);
                let _ = p.call(g, snow_ns, fn_vis);
            }
        }
        if let Some(fn_tick) = ue_ui::find_fn_on_obj(g, actor, "SetActorTickEnabled") {
            let mut p = ue_ui::DynParams::new();
            p.write_bool(g, fn_tick, "bEnabled", enabled);
            let _ = p.call(g, actor, fn_tick);
        }
    }
}

unsafe fn apply_display_to_gus(g: &EngineGlobals, disp: &DisplayConfig, save: bool) {
    let Some(gus) = get_game_user_settings(g) else { return };
    if let Some(mode) = fullscreen_pref_to_ue_mode(disp.fullscreen_mode) {
        let _ = set_fullscreen_mode(g, gus, mode);
    }
    if disp.width >= 640 && disp.height >= 360 {
        let _ = set_screen_resolution(g, gus, FIntPoint { x: disp.width as i32, y: disp.height as i32 });
    }
    match disp.vsync {
        VsyncMode::Vanilla => {}
        VsyncMode::Off => { let _ = set_vsync_enabled(g, gus, false); }
        VsyncMode::On => { let _ = set_vsync_enabled(g, gus, true); }
    }
    if disp.fps_cap > 0 {
        let _ = set_frame_rate_limit(g, gus, disp.fps_cap as f32);
    }
    let _ = apply_resolution_settings(g, gus, false);
    let _ = apply_settings(g, gus, false);
    if save {
        let _ = save_settings(g, gus);
    }
}

unsafe fn apply_cvar_plan(g: &EngineGlobals, plan: &[(&'static str, String)]) {
    for (name, val) in plan {
        match set_cvar_safe(g, name, val) {
            CvarWriteResult::Applied => {}
            CvarWriteResult::ReadOnly => {
                logger::warn("GRAPHICS", &format!("[RUNTIME CHECK] {name} is ReadOnly; skipping"));
            }
            CvarWriteResult::CheatBlocked => {
                logger::warn("GRAPHICS", &format!("[RUNTIME CHECK] {name} blocked by cheat flag"));
            }
            CvarWriteResult::NotFound | CvarWriteResult::NotReady => {}
        }
    }
}

unsafe fn dump_cvar_matrix_once(g: &EngineGlobals) {
    let want_refresh = REFRESH_CVAR_MATRIX.swap(false, Ordering::AcqRel);
    let already_dumped = state_lock().lock().map(|s| s.cvar_matrix_dumped).unwrap_or(false);
    if (already_dumped && !want_refresh) || get_console_manager(g).is_none() {
        return;
    }
    let matrix = dump_cvar_flags_matrix(g, VERIFIED_RDATA_CVARS);
    if !already_dumped {
        let found = matrix.iter().filter(|c| c.found).count();
        let ro: Vec<&str> = matrix.iter().filter(|c| c.is_read_only).map(|c| c.name.as_str()).collect();
        let cheats: Vec<&str> = matrix.iter().filter(|c| c.is_cheat).map(|c| c.name.as_str()).collect();
        logger::info(
            "GRAPHICS",
            &format!(
                "[RUNTIME CHECK] CVar matrix: {found}/{} found, {} read-only {:?}, {} cheat {:?}",
                matrix.len(), ro.len(), ro, cheats.len(), cheats
            ),
        );
    }
    if let Ok(mut st) = state_lock().lock() {
        if !st.cvar_matrix_dumped {
            st.vanilla_baseline = capture_vanilla_baseline(&matrix);
            st.cvar_matrix_dumped = true;
        }
        st.cvar_matrix = matrix;
    }
    CVAR_MATRIX_GEN.fetch_add(1, Ordering::Release);
}

fn capture_vanilla_baseline(matrix: &[CvarFlagsSnapshot]) -> Vec<(&'static str, String)> {
    let mut out = Vec::with_capacity(VERIFIED_RDATA_CVARS.len());
    for &name in VERIFIED_RDATA_CVARS {
        if let Some(snap) = matrix.iter().find(|c| c.found && c.name == name) {
            let val = if name == "r.ViewDistanceScale" || name == "foliage.DensityScale" {
                snap.float_value.map(|v| format!("{v:.2}"))
            } else {
                snap.int_value.map(|v| v.to_string())
            };
            if let Some(v) = val {
                out.push((name, v));
            }
        }
    }
    out
}

pub fn init(globals: &'static EngineGlobals, _data_dir: &Path) {
    let _ = GLOBALS.set(globals);
    if let Ok(mut st) = state_lock().lock() {
        st.last_qol_rev = 0;
        st.reapply_delay_secs = Some(0.25);
    }
}

pub fn on_engine_tick(dt: f32) {
    let Some(g) = GLOBALS.get().copied() else { return };
    if !is_engine_ready(g) {
        return;
    }
    let safe_dt = world_state::sanitize_dt(dt, 0.25);
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if let Ok(mut st) = state_lock().lock() {
            if st.dt_samples.len() >= 240 {
                st.dt_samples.remove(0);
            }
            st.dt_samples.push(dt.max(0.0001));
        }
        dump_cvar_matrix_once(g);
        let p_travel = state_lock().lock().ok().and_then(|mut st| st.qa_travel_req.take());
        if let Some(target_lvl) = p_travel {
            let mgrs = ue_ui::find_live_objects_by_class(g, "BP_LevelStreamingManager_C");
            if let Ok(fnm) = fname_from_str(g, &target_lvl, EFindName::Add) {
                let mut calls = 0usize;
                for mgr in mgrs {
                    if let Some(f) = ue_ui::find_fn_on_obj(g, mgr, "ChangeLevelEvent") {
                        let mut p = ue_ui::DynParams::new();
                        if p.write_prop::<lutt_ue5::FName>(g, f, "LevelLoadConfigRow", fnm)
                            && p.call(g, mgr, f).is_ok()
                        {
                            calls += 1;
                        }
                    }
                }
                logger::info("QA_TRAVEL", &format!("ChangeLevelEvent({target_lvl}) calls={calls}"));
            }
        }

        // Handle pending display mode apply / 15-second auto-revert timer post-frame.
        let mut display_to_apply: Option<DisplayConfig> = None;
        let mut auto_reverted = false;
        let mut run_vanilla_restore = false;
        let mut run_reapply = false;

        if let Ok(mut st) = state_lock().lock() {
            if st.pending_vanilla_restore {
                st.pending_vanilla_restore = false;
                run_vanilla_restore = true;
            }
            if let Some(delay) = st.reapply_delay_secs.as_mut() {
                *delay -= safe_dt;
                if *delay <= 0.0 {
                    st.reapply_delay_secs = None;
                    run_reapply = true;
                }
            }
            if let Some(pending) = st.pending_display.as_mut() {
                if pending.apply_on_tick {
                    pending.apply_on_tick = false;
                    display_to_apply = Some(if pending.reverting {
                        pending.previous.clone()
                    } else {
                        pending.target.clone()
                    });
                    if pending.reverting {
                        auto_reverted = true;
                    }
                } else if !pending.reverting {
                    pending.revert_remaining -= safe_dt;
                    if pending.revert_remaining <= 0.0 {
                        pending.reverting = true;
                        display_to_apply = Some(pending.previous.clone());
                        auto_reverted = true;
                    }
                }
            }
            if auto_reverted {
                st.pending_display = None;
            }
        }

        if let Some(disp) = display_to_apply {
            apply_display_to_gus(g, &disp, false);
            if auto_reverted {
                logger::info("GRAPHICS", "Reverted unconfirmed display settings");
            }
        }

        if run_vanilla_restore {
            let baseline = state_lock()
                .lock()
                .map(|s| s.vanilla_baseline.clone())
                .unwrap_or_default();
            if baseline.is_empty() {
                for (name, val) in vanilla_restore_cvars() {
                    let _ = set_cvar_safe(g, name, val);
                }
            } else {
                for (name, val) in &baseline {
                    let _ = set_cvar_safe(g, name, val);
                }
                let _ = set_cvar_safe(g, "r.Tonemapper.Sharpen", "0.0");
                if !baseline.iter().any(|(n, _)| *n == "r.SSFS") {
                    let _ = set_cvar_safe(g, "r.SSFS", "1");
                }
                let _ = set_cvar_safe(g, "r.MotionBlurQuality", "4");
            }
            apply_snow_particles_toggle(g, TriToggle::On);
            if let Ok(mut st) = state_lock().lock() {
                st.lumen_gi_overridden = false;
            }
        }

        let rev = config_store::qol_revision();
        let in_menu = is_in_main_menu_zone();
        let (should_sync, prev_fps, lumen_overridden, has_pending_display) = state_lock()
            .lock()
            .map(|st| {
                (
                    run_reapply || st.last_qol_rev != rev || st.last_in_main_menu != in_menu,
                    st.last_fps_cap_pushed,
                    st.lumen_gi_overridden,
                    st.pending_display.is_some(),
                )
            })
            .unwrap_or((false, None, false, false));
        if should_sync {
            let cfg = config_store::qol_snapshot();
            let plan = build_cvar_plan(&cfg, in_menu, prev_fps, lumen_overridden);
            apply_cvar_plan(g, &plan);
            apply_snow_particles_toggle(g, cfg.graphics.snow_particles);
            if cfg.display.persist_resolution && !has_pending_display {
                apply_display_to_gus(g, &cfg.display, false);
            }
            let pushed_fps = plan.iter().find(|(k, _)| *k == "t.MaxFPS").and_then(|(_, v)| v.parse::<u32>().ok());
            let reset_lumen = plan.iter().any(|(k, _)| *k == "r.DynamicGlobalIlluminationMethod");
            if let Ok(mut st) = state_lock().lock() {
                st.last_qol_rev = rev;
                st.last_in_main_menu = in_menu;
                if cfg.graphics.lumen_gi != LumenGiMode::Vanilla {
                    st.lumen_gi_overridden = true;
                } else if reset_lumen {
                    st.lumen_gi_overridden = false;
                }
                if let Some(fps) = pushed_fps {
                    st.last_fps_cap_pushed = Some(fps);
                } else if run_vanilla_restore {
                    st.last_fps_cap_pushed = Some(0);
                }
            }
        }
    }));
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, _parms: *mut c_void) -> bool {
    if obj.is_null() || func.is_null() {
        return false;
    }
    let Some(g) = GLOBALS.get().copied() else { return false };
    if !FNAMES.ready.load(Ordering::Acquire) {
        cache_fname_ids(g);
    }
    let fn_id = unsafe { (*(func as *const UObject)).name_private.comparison_index };
    if fn_id == 0 {
        return false;
    }
    let trigger = if fn_id == FNAMES.apply_all_user_options.load(Ordering::Relaxed)
        || fn_id == FNAMES.receive_init.load(Ordering::Relaxed)
    {
        true
    } else if fn_id == FNAMES.construct.load(Ordering::Relaxed) {
        unsafe {
            let uobj = obj as *const UObject;
            if (*uobj).class_private.is_null() {
                false
            } else if let Some(pool) = global_name_pool(g) {
                pool.resolve_name((*(*uobj).class_private).base.base.base.name_private)
                    .as_deref()
                    == Some("W_MainMenu_C")
            } else {
                false
            }
        }
    } else {
        false
    };
    if trigger {
        if let Ok(mut st) = state_lock().lock() {
            st.reapply_delay_secs = Some(0.05);
        }
    }
    false
}

pub fn shutdown() {
    if let Ok(mut st) = state_lock().lock() {
        st.pending_display = None;
        st.reapply_delay_secs = None;
        st.pending_vanilla_restore = false;
    }
}

pub fn apply_preset(preset: GraphicsPreset) -> Result<(), String> {
    config_store::update_qol(|c| c.apply_graphics_preset(preset))?;
    if let Ok(mut st) = state_lock().lock() {
        st.reapply_delay_secs = Some(0.0);
    }
    Ok(())
}

pub fn restore_vanilla_defaults() -> Result<(), String> {
    config_store::update_qol(|c| {
        c.graphics = GraphicsConfig::default();
        c.display.fps_cap = 0;
        c.display.main_menu_fps_cap = 0;
        c.display.vsync = VsyncMode::Vanilla;
    })?;
    if let Ok(mut st) = state_lock().lock() {
        st.pending_vanilla_restore = true;
        st.reapply_delay_secs = Some(0.0);
    }
    Ok(())
}

pub fn request_display_mode_change(mode: FullscreenPref, w: u32, h: u32) -> Result<(), String> {
    if (w != 0 || h != 0) && (!(640..=7680).contains(&w) || !(360..=4320).contains(&h)) {
        return Err(format!("Unsupported resolution {w}x{h}"));
    }
    let cur_disp = config_store::qol_snapshot().display;
    let mut next_disp = cur_disp.clone();
    next_disp.fullscreen_mode = mode;
    next_disp.width = w;
    next_disp.height = h;
    next_disp.persist_resolution = mode != FullscreenPref::Vanilla || (w > 0 && h > 0);
    if let Ok(mut st) = state_lock().lock() {
        let previous = st
            .pending_display
            .as_ref()
            .map(|p| p.previous.clone())
            .unwrap_or(cur_disp);
        st.pending_display = Some(PendingDisplayChange {
            target: next_disp,
            previous,
            revert_remaining: DISPLAY_REVERT_TIMEOUT_SECS,
            apply_on_tick: true,
            reverting: false,
        });
    }
    Ok(())
}

pub fn pending_display_revert_secs() -> Option<f32> {
    state_lock().lock().ok().and_then(|st| {
        st.pending_display
            .as_ref()
            .filter(|p| !p.reverting)
            .map(|p| p.revert_remaining.max(0.0))
    })
}

pub fn confirm_display_change() {
    let target = state_lock().lock().ok().and_then(|mut st| {
        st.pending_display.take().map(|p| p.target)
    });
    if let Some(disp) = target {
        let _ = config_store::update_qol(|c| {
            c.display.fullscreen_mode = disp.fullscreen_mode;
            c.display.width = disp.width;
            c.display.height = disp.height;
            c.display.persist_resolution = disp.persist_resolution;
        });
        if let Some(g) = GLOBALS.get().copied() {
            if is_engine_ready(g) {
                let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                    if let Some(gus) = get_game_user_settings(g) {
                        let _ = save_settings(g, gus);
                    }
                }));
            }
        }
    }
}

pub fn revert_display_change() {
    if let Ok(mut st) = state_lock().lock() {
        if let Some(p) = st.pending_display.as_mut() {
            p.reverting = true;
            p.apply_on_tick = true;
            p.revert_remaining = 0.0;
        }
    }
}

pub fn request_cvar_matrix_refresh() -> u64 {
    let gen = CVAR_MATRIX_GEN.load(Ordering::Acquire);
    REFRESH_CVAR_MATRIX.store(true, Ordering::Release);
    gen
}

pub fn cvar_matrix_generation() -> u64 {
    CVAR_MATRIX_GEN.load(Ordering::Acquire)
}

pub fn cvar_matrix_snapshot() -> Vec<CvarFlagsSnapshot> {
    state_lock()
        .lock()
        .map(|st| st.cvar_matrix.clone())
        .unwrap_or_default()
}

pub fn fps_stats_snapshot(reset: bool) -> (usize, f32, f32, f32, f32) {
    let mut vals = state_lock()
        .lock()
        .map(|mut st| {
            let v = st.dt_samples.clone();
            if reset {
                st.dt_samples.clear();
            }
            v
        })
        .unwrap_or_default();
    if vals.is_empty() {
        return (0, 0.0, 0.0, 0.0, 0.0);
    }
    let n = vals.len();
    let sum: f32 = vals.iter().sum();
    let avg_ms = (sum / n as f32) * 1000.0;
    let avg_fps = if sum > 0.0 { n as f32 / sum } else { 0.0 };
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p50_ms = vals[n / 2] * 1000.0;
    let p95_ms = vals[((n * 95) / 100).min(n - 1)] * 1000.0;
    (n, avg_fps, avg_ms, p50_ms, p95_ms)
}

pub fn request_qa_travel_level(row_name: &str) {
    let trimmed = row_name.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Ok(mut st) = state_lock().lock() {
        st.qa_travel_req = Some(trimmed.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lutt_qol_schema::{AaMethod, UpscalePreset};

    #[test]
    fn rdata_cvar_list_has_exact_34_unique_entries() {
        assert_eq!(VERIFIED_RDATA_CVARS.len(), 34);
        let mut sorted = VERIFIED_RDATA_CVARS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 34);
    }

    #[test]
    fn all_six_presets_generate_expected_cvar_plans() {
        let pos = |plan: &[(&'static str, String)], key: &str| {
            plan.iter().position(|(k, _)| *k == key)
        };
        let assert_stock_dgim0 = |plan: &[(&'static str, String)]| {
            assert!(plan.contains(&("sg.GlobalIlluminationQuality", "3".to_string())));
            assert!(plan.contains(&("r.DynamicGlobalIlluminationMethod", "0".to_string())));
            assert!(plan.contains(&("r.Lumen.DiffuseIndirect.Allow", "1".to_string())));
            assert!(plan.contains(&("r.Lumen.ScreenProbeGather.DownsampleFactor", "16".to_string())));
            assert!(plan.contains(&("r.Lumen.ScreenProbeGather.TracingOctahedronResolution", "8".to_string())));
            assert!(pos(plan, "sg.GlobalIlluminationQuality") < pos(plan, "r.DynamicGlobalIlluminationMethod"));
        };
        for preset in [
            GraphicsPreset::Vanilla,
            GraphicsPreset::Balanced,
            GraphicsPreset::LaptopSaver,
            GraphicsPreset::LowEndIgpu,
            GraphicsPreset::D3DMetalMac,
            GraphicsPreset::Custom,
        ] {
            let mut cfg = QolConfig::default();
            cfg.apply_graphics_preset(preset);
            let plan = build_cvar_plan(&cfg, false, None, false);
            match preset {
                GraphicsPreset::Vanilla => assert!(plan.is_empty()),
                GraphicsPreset::Custom => assert_stock_dgim0(&plan),
                GraphicsPreset::Balanced => {
                    assert!(plan.contains(&("r.ScreenPercentage", "67".to_string())));
                    assert!(plan.contains(&("r.ReflectionMethod", "2".to_string())));
                    assert!(plan.contains(&("t.MaxFPS", "60".to_string())));
                    assert_stock_dgim0(&plan);
                }
                GraphicsPreset::LaptopSaver => {
                    assert!(plan.contains(&("r.ScreenPercentage", "58".to_string())));
                    assert!(plan.contains(&("r.VolumetricFog", "0".to_string())));
                    assert!(plan.contains(&("r.SSFS", "0".to_string())));
                    assert!(plan.contains(&("r.Lumen.Reflections.Allow", "0".to_string())));
                    assert_stock_dgim0(&plan);
                }
                GraphicsPreset::LowEndIgpu => {
                    assert!(plan.contains(&("r.ScreenPercentage", "50".to_string())));
                    assert!(plan.contains(&("r.Shadow.Virtual.Enable", "0".to_string())));
                    assert!(plan.contains(&("t.MaxFPS", "40".to_string())));
                    assert!(plan.contains(&("r.Lumen.Reflections.Allow", "0".to_string())));
                    assert_stock_dgim0(&plan);
                }
                GraphicsPreset::D3DMetalMac => {
                    assert!(plan.contains(&("r.ScreenPercentage", "67".to_string())));
                    assert!(plan.contains(&("r.ReflectionMethod", "0".to_string())));
                    assert!(plan.contains(&("r.Shadow.Virtual.Enable", "0".to_string())));
                    assert_stock_dgim0(&plan);
                }
            }
        }
        // Switching back to Vanilla after opting into Lumen resets DGIM to 0.
        let vanilla_after_lumen = build_cvar_plan(&QolConfig::default(), false, None, true);
        assert_stock_dgim0(&vanilla_after_lumen);

        // Opt-in Lumen modes remain available as explicit desktop overrides.
        for (mode, sg_val, downsample, oct_res) in [
            (LumenGiMode::FastLumen, "1", "32", "8"),
            (LumenGiMode::UltraLowLumen, "0", "32", "4"),
            (LumenGiMode::Lumen, "3", "16", "8"),
        ] {
            let mut cfg = QolConfig::default();
            cfg.graphics.lumen_gi = mode;
            let plan = build_cvar_plan(&cfg, false, None, false);
            assert!(plan.contains(&("sg.GlobalIlluminationQuality", sg_val.to_string())));
            assert!(plan.contains(&("r.DynamicGlobalIlluminationMethod", "1".to_string())));
            assert!(plan.contains(&("r.Lumen.DiffuseIndirect.Allow", "1".to_string())));
            assert!(plan.contains(&("r.Lumen.ScreenProbeGather.DownsampleFactor", downsample.to_string())));
            assert!(plan.contains(&("r.Lumen.ScreenProbeGather.TracingOctahedronResolution", oct_res.to_string())));
            assert!(pos(&plan, "sg.GlobalIlluminationQuality") < pos(&plan, "r.DynamicGlobalIlluminationMethod"));
        }

        // Off mode explicitly disables GI and diffuse indirect Lumen.
        let mut off_cfg = QolConfig::default();
        off_cfg.graphics.lumen_gi = LumenGiMode::Off;
        let off_plan = build_cvar_plan(&off_cfg, false, None, false);
        assert!(off_plan.contains(&("sg.GlobalIlluminationQuality", "0".to_string())));
        assert!(off_plan.contains(&("r.DynamicGlobalIlluminationMethod", "0".to_string())));
        assert!(off_plan.contains(&("r.Lumen.DiffuseIndirect.Allow", "0".to_string())));

        // Vanilla restore resets every tuned Lumen CVar and orders sg.* before r.Lumen.*
        let restore = vanilla_restore_cvars();
        assert!(restore.contains(&("sg.GlobalIlluminationQuality", "3")));
        assert!(restore.contains(&("r.DynamicGlobalIlluminationMethod", "0")));
        assert!(restore.contains(&("r.Lumen.ScreenProbeGather.DownsampleFactor", "16")));
        assert!(restore.contains(&("r.Lumen.ScreenProbeGather.TracingOctahedronResolution", "8")));
        let sg_i = restore.iter().position(|(k, _)| *k == "sg.GlobalIlluminationQuality").unwrap();
        let allow_i = restore.iter().position(|(k, _)| *k == "r.Lumen.DiffuseIndirect.Allow").unwrap();
        assert!(sg_i < allow_i);
    }

    #[test]
    fn main_menu_fps_cap_and_tsr_fields() {
        let mut cfg = QolConfig::default();
        cfg.display.fps_cap = 120;
        cfg.display.main_menu_fps_cap = 30;
        cfg.graphics.apply_upscale_preset(UpscalePreset::Quality67);
        cfg.graphics.aa_method = AaMethod::Tsr;
        cfg.graphics.sharpen = 0.5;
        let menu_plan = build_cvar_plan(&cfg, true, Some(120), false);
        let play_plan = build_cvar_plan(&cfg, false, Some(30), false);
        assert!(menu_plan.contains(&("t.MaxFPS", "30".to_string())));
        assert!(play_plan.contains(&("t.MaxFPS", "120".to_string())));
        assert!(play_plan.contains(&("r.TSR.History.ScreenPercentage", "200".to_string())));
        assert!(play_plan.contains(&("r.Tonemapper.Sharpen", "0.50".to_string())));
        assert!(play_plan.contains(&("r.AntiAliasingMethod", "4".to_string())));
    }

    #[test]
    fn display_mode_validation_and_revert_lifecycle() {
        assert!(request_display_mode_change(FullscreenPref::Windowed, 320, 200).is_err());
        request_display_mode_change(FullscreenPref::Windowed, 1600, 900).expect("valid");
        let rem = pending_display_revert_secs().expect("timer active");
        assert!((rem - DISPLAY_REVERT_TIMEOUT_SECS).abs() < 0.01);
        revert_display_change();
        assert!(pending_display_revert_secs().is_none());
        shutdown();
        assert!(pending_display_revert_secs().is_none());
    }
}
