//! Four-channel Wwise audio mixer, focus mute, intro mute sync, and footstep fix.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, Ordering};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::AudioConfig;
use lutt_ue5::audio_ue::{bink_set_volume, set_output_bus_volume, set_rtpc_value};
use lutt_ue5::{
    global_name_pool, is_engine_ready, is_readable_range, resolve_property_offset, EngineGlobals,
    FVector, FWeakObjectPtr, UFunction, UObject,
};

use crate::config_store;
use crate::runtime::{logger, win32};
use crate::ui_core::{modal_stack, registry::ue_ui};
use crate::world_state;

const RTPC_MUSIC_NAME: &str = "Volume_Music";
const RTPC_SFX_NAME: &str = "Volume_SFX";
const RTPC_DIALOGUE_NAME: &str = "Volume_Dialogue";

const RTPC_MUSIC_PATH: &str =
    "/Game/WwiseAudio/Game_Parameters/Default_Work_Unit/Volume_Music.Volume_Music";
const RTPC_SFX_PATH: &str =
    "/Game/WwiseAudio/Game_Parameters/Default_Work_Unit/Volume_SFX.Volume_SFX";
const RTPC_DIALOGUE_PATH: &str =
    "/Game/WwiseAudio/Game_Parameters/Default_Work_Unit/Volume_Dialogue.Volume_Dialogue";

const FOOTSTEP_MIN_SPEED_CM_S: f64 = 5.0;
const FOOTSTEP_MIN_MOVE_CM: f64 = 1.5;
const FOOTSTEP_RECENT_MOVE_MS: u64 = 150;
const FOCUS_POLL_INTERVAL_SECS: f32 = 0.25;
const INTRO_SYNC_INTERVAL_SECS: f32 = 0.20;

/// Computed effective gains for Wwise output bus, RTPC channels, and Bink2 intro player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioLevels {
    pub master_bus: f32,
    pub music_rtpc: f32,
    pub sfx_rtpc: f32,
    pub dialogue_rtpc: f32,
    pub bink_volume: f32,
    pub muted_unfocused: bool,
}

/// Pure gain calculation shared by runtime apply and unit tests.
pub fn compute_audio_levels(
    cfg: &AudioConfig,
    focused: bool,
    rtpc_max_scale: f32,
) -> AudioLevels {
    let scale = if rtpc_max_scale.is_finite() && rtpc_max_scale > 0.0 {
        rtpc_max_scale
    } else {
        1.0
    };
    if !focused && cfg.mute_unfocused {
        return AudioLevels {
            master_bus: 0.0,
            music_rtpc: 0.0,
            sfx_rtpc: 0.0,
            dialogue_rtpc: 0.0,
            bink_volume: 0.0,
            muted_unfocused: true,
        };
    }
    let m = (cfg.master_pct.min(100) as f32) / 100.0;
    let music = (cfg.music_pct.min(100) as f32) / 100.0;
    let sfx = (cfg.sfx_pct.min(100) as f32) / 100.0;
    let dialogue = (cfg.dialogue_pct.min(100) as f32) / 100.0;
    AudioLevels {
        master_bus: m,
        music_rtpc: (m * music * scale).clamp(0.0, scale),
        sfx_rtpc: (m * sfx * scale).clamp(0.0, scale),
        dialogue_rtpc: (m * dialogue * scale).clamp(0.0, scale),
        bink_volume: (m * sfx).clamp(0.0, 1.0),
        muted_unfocused: false,
    }
}

/// True when all four sliders and focus mute match untouched vanilla defaults.
pub fn is_vanilla_mixer_config(cfg: &AudioConfig) -> bool {
    cfg.master_pct == 100
        && cfg.music_pct == 100
        && cfg.sfx_pct == 100
        && cfg.dialogue_pct == 100
        && !cfg.mute_unfocused
}

/// Pure gate deciding whether `AnimNotify_Step` / `AnimNotify_Step_Crutch` should be suppressed.
pub fn should_suppress_footstep(
    fix_enabled: bool,
    pause_open: bool,
    modal_open: bool,
    cinematic: bool,
    is_falling: bool,
    horizontal_speed_cm_s: f64,
    has_recent_displacement: bool,
) -> bool {
    if !fix_enabled {
        return false;
    }
    if pause_open || modal_open || cinematic || is_falling {
        return true;
    }
    let speed = if horizontal_speed_cm_s.is_finite() {
        horizontal_speed_cm_s.max(0.0)
    } else {
        0.0
    };
    speed < FOOTSTEP_MIN_SPEED_CM_S && !has_recent_displacement
}

/// Tracks recent horizontal pawn movement so brief walk-cycle transitions keep footsteps intact.
#[derive(Debug, Clone, Default)]
pub struct DisplacementTracker {
    last_pos: Option<[f64; 3]>,
    last_move_ms: u64,
}

impl DisplacementTracker {
    pub fn record(&mut self, pos: [f64; 3], now_ms: u64) {
        if !pos[0].is_finite() || !pos[1].is_finite() || !pos[2].is_finite() {
            return;
        }
        if let Some(prev) = self.last_pos {
            let dx = pos[0] - prev[0];
            let dy = pos[1] - prev[1];
            let dist_2d = (dx * dx + dy * dy).sqrt();
            if dist_2d >= FOOTSTEP_MIN_MOVE_CM {
                self.last_move_ms = now_ms;
            }
        }
        self.last_pos = Some(pos);
    }

    pub fn has_recent_displacement(&self, now_ms: u64) -> bool {
        self.last_move_ms != 0 && now_ms.saturating_sub(self.last_move_ms) <= FOOTSTEP_RECENT_MOVE_MS
    }

    pub fn reset(&mut self) {
        self.last_pos = None;
        self.last_move_ms = 0;
    }
}

struct AudioState {
    globals: Option<&'static EngineGlobals>,
    last_qol_rev: u64,
    applied_non_vanilla: bool,
    window_focused: bool,
    last_polled_fg: bool,
    muted_by_focus: bool,
    rtpc_max_scale: f32,
    rtpc_scale_logged: bool,
    rtpc_music: FWeakObjectPtr,
    rtpc_sfx: FWeakObjectPtr,
    rtpc_dialogue: FWeakObjectPtr,
    active_movie_widget: FWeakObjectPtr,
    active_bink_player: FWeakObjectPtr,
    bink_diag_logged_ptr: usize,
    focus_poll_accum: f32,
    intro_sync_accum: f32,
    displacement: DisplacementTracker,
    last_zone: String,
    footsteps_suppressed: u64,
    last_footstep_log_count: u64,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            globals: None,
            last_qol_rev: 0,
            applied_non_vanilla: false,
            window_focused: true,
            last_polled_fg: true,
            muted_by_focus: false,
            rtpc_max_scale: 1.0,
            rtpc_scale_logged: false,
            rtpc_music: FWeakObjectPtr::INVALID,
            rtpc_sfx: FWeakObjectPtr::INVALID,
            rtpc_dialogue: FWeakObjectPtr::INVALID,
            active_movie_widget: FWeakObjectPtr::INVALID,
            active_bink_player: FWeakObjectPtr::INVALID,
            bink_diag_logged_ptr: 0,
            focus_poll_accum: 0.0,
            intro_sync_accum: 0.0,
            displacement: DisplacementTracker::default(),
            last_zone: String::new(),
            footsteps_suppressed: 0,
            last_footstep_log_count: 0,
        }
    }
}

static STATE: OnceLock<Mutex<AudioState>> = OnceLock::new();
static FORCE_REAPPLY: AtomicBool = AtomicBool::new(false);
static PENDING_INTRO_SYNC: AtomicBool = AtomicBool::new(false);

fn state_lock() -> &'static Mutex<AudioState> {
    STATE.get_or_init(|| Mutex::new(AudioState::default()))
}

pub fn init(globals: &'static EngineGlobals) {
    let fg = win32::is_current_process_foreground();
    if let Ok(mut st) = state_lock().lock() {
        *st = AudioState {
            globals: Some(globals),
            window_focused: fg,
            last_polled_fg: fg,
            last_zone: world_state::current_location_id(),
            ..AudioState::default()
        };
    }
    FORCE_REAPPLY.store(false, Ordering::Release);
    PENDING_INTRO_SYNC.store(false, Ordering::Release);
}

pub fn force_reapply_audio() {
    FORCE_REAPPLY.store(true, Ordering::Release);
    logger::info("AUDIO_MIXER", "force reapply requested");
}

pub fn shutdown() {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let (globals, restore_bus) = match state_lock().lock() {
            Ok(mut st) => {
                let g = st.globals.take();
                let restore = st.muted_by_focus;
                st.muted_by_focus = false;
                st.active_movie_widget = FWeakObjectPtr::INVALID;
                st.active_bink_player = FWeakObjectPtr::INVALID;
                st.displacement.reset();
                (g, restore)
            }
            Err(_) => (None, false),
        };
        if restore_bus {
            if let Some(g) = globals {
                if is_engine_ready(g) {
                    let _ = unsafe { set_output_bus_volume(g, 1.0, core::ptr::null_mut()) };
                }
            }
        }
    }));
}

pub fn on_engine_tick(dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| on_engine_tick_inner(dt)));
}

fn on_engine_tick_inner(dt: f32) {
    let safe_dt = world_state::sanitize_dt(dt, 0.25);
    let globals = match state_lock().lock() {
        Ok(st) => st.globals,
        Err(_) => return,
    };
    let Some(g) = globals else { return };
    if !is_engine_ready(g) {
        return;
    }

    let cfg = config_store::qol_snapshot().audio;
    let rev = config_store::qol_revision();
    let cur_zone = world_state::current_location_id();

    let (need_apply, need_intro_sync, focused, rtpc_scale) = {
        let Ok(mut st) = state_lock().lock() else { return };
        if !st.last_zone.eq_ignore_ascii_case(&cur_zone) {
            st.last_zone = cur_zone;
            st.displacement.reset();
        }
        st.focus_poll_accum += safe_dt;
        let mut focus_changed = false;
        if st.focus_poll_accum >= FOCUS_POLL_INTERVAL_SECS {
            st.focus_poll_accum = 0.0;
            let fg = win32::is_current_process_foreground();
            if fg != st.last_polled_fg {
                st.last_polled_fg = fg;
                st.window_focused = fg;
                focus_changed = true;
            }
        }
        let forced = FORCE_REAPPLY.swap(false, Ordering::AcqRel);
        let rev_changed = rev != st.last_qol_rev;
        let vanilla = is_vanilla_mixer_config(&cfg);
        let should_apply = forced
            || (focus_changed && (cfg.mute_unfocused || st.muted_by_focus))
            || (rev_changed && (!vanilla || st.applied_non_vanilla));
        if rev_changed {
            st.last_qol_rev = rev;
        }
        st.intro_sync_accum += safe_dt;
        let mut intro_sync = PENDING_INTRO_SYNC.swap(false, Ordering::AcqRel);
        if cfg.enforce_intro_mute
            && !st.active_movie_widget.is_explicitly_null()
            && st.intro_sync_accum >= INTRO_SYNC_INTERVAL_SECS
        {
            st.intro_sync_accum = 0.0;
            intro_sync = true;
        }
        (should_apply, intro_sync, st.window_focused, st.rtpc_max_scale)
    };

    if need_apply {
        unsafe { apply_mixer_levels(g, &cfg, focused, rtpc_scale) };
    }
    if need_intro_sync {
        unsafe { sync_active_intro_bink(g, &cfg, focused, rtpc_scale) };
    }
}

unsafe fn resolve_rtpc_obj(g: &EngineGlobals, cached: &mut FWeakObjectPtr, path: &str) -> *mut UObject {
    if !cached.is_explicitly_null() {
        if let Some(obj) = ue_ui::resolve_weak(g, *cached) {
            return obj;
        }
        *cached = FWeakObjectPtr::INVALID;
    }
    let obj = ue_ui::find_object_cached_safe(g, path, false);
    if !obj.is_null() {
        *cached = ue_ui::make_weak(g, obj);
    }
    obj
}

unsafe fn apply_mixer_levels(g: &EngineGlobals, cfg: &AudioConfig, focused: bool, rtpc_scale: f32) {
    let levels = compute_audio_levels(cfg, focused, rtpc_scale);
    let bus_res = set_output_bus_volume(g, levels.master_bus, core::ptr::null_mut());

    let (mut music_w, mut sfx_w, mut dlg_w) = state_lock()
        .lock()
        .map(|st| (st.rtpc_music, st.rtpc_sfx, st.rtpc_dialogue))
        .unwrap_or((FWeakObjectPtr::INVALID, FWeakObjectPtr::INVALID, FWeakObjectPtr::INVALID));

    let music_obj = resolve_rtpc_obj(g, &mut music_w, RTPC_MUSIC_PATH);
    let sfx_obj = resolve_rtpc_obj(g, &mut sfx_w, RTPC_SFX_PATH);
    let dlg_obj = resolve_rtpc_obj(g, &mut dlg_w, RTPC_DIALOGUE_PATH);

    let r_m = set_rtpc_value(g, music_obj, levels.music_rtpc, 0, core::ptr::null_mut(), RTPC_MUSIC_NAME);
    let r_s = set_rtpc_value(g, sfx_obj, levels.sfx_rtpc, 0, core::ptr::null_mut(), RTPC_SFX_NAME);
    let r_d = set_rtpc_value(g, dlg_obj, levels.dialogue_rtpc, 0, core::ptr::null_mut(), RTPC_DIALOGUE_NAME);

    if let Ok(mut st) = state_lock().lock() {
        st.rtpc_music = music_w;
        st.rtpc_sfx = sfx_w;
        st.rtpc_dialogue = dlg_w;
        st.muted_by_focus = levels.muted_unfocused;
        st.applied_non_vanilla = !is_vanilla_mixer_config(cfg);
    }

    if bus_res.is_err() || r_m.is_err() || r_s.is_err() || r_d.is_err() {
        logger::warn(
            "AUDIO_MIXER",
            &format!(
                "apply partial bus={:?} music={:?} sfx={:?} dlg={:?}",
                bus_res.is_ok(),
                r_m.is_ok(),
                r_s.is_ok(),
                r_d.is_ok()
            ),
        );
    }
}

unsafe fn find_bink_player_for_widget(g: &EngineGlobals, widget: *mut UObject) -> *mut UObject {
    if !widget.is_null() {
        for prop in ["BinkMediaPlayer", "MediaPlayer", "MoviePlayer", "BinkPlayer"] {
            if let Some(obj) = ue_ui::read_obj_prop(g, widget, prop) {
                return obj;
            }
        }
    }
    ue_ui::find_live_objects_by_class(g, "BinkMediaPlayer")
        .into_iter()
        .next()
        .unwrap_or(core::ptr::null_mut())
}

unsafe fn sync_active_intro_bink(g: &EngineGlobals, cfg: &AudioConfig, focused: bool, rtpc_scale: f32) {
    if !cfg.enforce_intro_mute {
        return;
    }
    apply_mixer_levels(g, cfg, focused, rtpc_scale);

    let (widget_w, mut bink_w, prev_diag_ptr) = state_lock()
        .lock()
        .map(|st| (st.active_movie_widget, st.active_bink_player, st.bink_diag_logged_ptr))
        .unwrap_or((FWeakObjectPtr::INVALID, FWeakObjectPtr::INVALID, 0));

    let widget = if !widget_w.is_explicitly_null() {
        ue_ui::resolve_weak(g, widget_w).unwrap_or(core::ptr::null_mut())
    } else {
        core::ptr::null_mut()
    };
    let mut bink = if !bink_w.is_explicitly_null() {
        ue_ui::resolve_weak(g, bink_w).unwrap_or(core::ptr::null_mut())
    } else {
        core::ptr::null_mut()
    };
    if bink.is_null() {
        bink = find_bink_player_for_widget(g, widget);
        if !bink.is_null() {
            bink_w = ue_ui::make_weak(g, bink);
        }
    }

    let levels = compute_audio_levels(cfg, focused, rtpc_scale);
    if !bink.is_null() {
        let res = bink_set_volume(g, bink, levels.bink_volume);
        let bink_addr = bink as usize;
        if bink_addr != prev_diag_ptr {
            let obj_name = global_name_pool(g)
                .and_then(|p| p.resolve_name((*bink).name_private))
                .unwrap_or_else(|| "unknown".to_string());
            logger::info(
                "AUDIO_INTRO",
                &format!(
                    "[RUNTIME CHECK] bink_player={obj_name} addr={bink_addr:#x} set_vol={:.2} ok={} err={:?} note=verify_bink_track0_vs_Play_OpeningDrivev03",
                    levels.bink_volume,
                    res.is_ok(),
                    res.as_ref().err()
                ),
            );
            if let Ok(mut st) = state_lock().lock() {
                st.bink_diag_logged_ptr = bink_addr;
                st.active_bink_player = bink_w;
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

unsafe fn read_focus_param(g: &EngineGlobals, ufunc: *mut UFunction, parms: *mut c_void) -> Option<bool> {
    if parms.is_null() {
        return None;
    }
    let pool = global_name_pool(g)?;
    for name in ["bHasFocus", "HasFocus", "bIsFocused", "IsFocused", "bFocused", "Focused"] {
        if let Some(info) = resolve_property_offset(&(*ufunc).base, pool, name) {
            if info.bool_meta.is_some() {
                if let Some(val) = lutt_ue5::read_bool_property(parms as *const u8, &info) {
                    return Some(val);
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

unsafe fn read_fvector_prop(g: &EngineGlobals, obj: *mut UObject, name: &str) -> Option<FVector> {
    if obj.is_null() || (*obj).class_private.is_null() {
        return None;
    }
    let pool = global_name_pool(g)?;
    let info = resolve_property_offset(&(*(*obj).class_private).base, pool, name)?;
    if info.element_size < size_of::<FVector>() as i32
        || !is_readable_range(obj as usize + info.offset, size_of::<FVector>())
    {
        return None;
    }
    Some(core::ptr::read_unaligned(
        (obj as *const u8).add(info.offset) as *const FVector,
    ))
}

unsafe fn read_anim_is_falling(g: &EngineGlobals, anim: *mut UObject) -> bool {
    for prop in ["bIsFalling", "IsFalling", "bIsInAir", "IsInAir"] {
        if let Some(val) = ue_ui::read_bool_prop(g, anim, prop) {
            return val;
        }
    }
    if let Some(get_owner) = ue_ui::find_fn_on_obj(g, anim, "TryGetPawnOwner") {
        let mut p = ue_ui::DynParams::new();
        if p.call(g, anim, get_owner).is_ok() {
            if let Some(pawn) = p.read_prop::<*mut UObject>(g, get_owner, "ReturnValue") {
                if let Some(move_comp) = ue_ui::read_obj_prop(g, pawn, "CharacterMovement") {
                    if let Some(fn_fall) = ue_ui::find_fn_on_obj(g, move_comp, "IsFalling") {
                        let mut pf = ue_ui::DynParams::new();
                        if pf.call(g, move_comp, fn_fall).is_ok() {
                            if let Some(falling) = pf.read_bool(g, fn_fall, "ReturnValue") {
                                return falling;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

unsafe fn read_anim_speed_and_pos(g: &EngineGlobals, anim: *mut UObject) -> (f64, Option<[f64; 3]>) {
    let mut speed_2d = 0.0_f64;
    if let Some(vel) = read_fvector_prop(g, anim, "Velocity") {
        speed_2d = (vel.x * vel.x + vel.y * vel.y).sqrt();
    }
    let mut pos_opt = None;
    if let Some(get_owner) = ue_ui::find_fn_on_obj(g, anim, "TryGetPawnOwner") {
        let mut p = ue_ui::DynParams::new();
        if p.call(g, anim, get_owner).is_ok() {
            if let Some(pawn) = p.read_prop::<*mut UObject>(g, get_owner, "ReturnValue") {
                if !pawn.is_null() {
                    if speed_2d == 0.0 {
                        if let Some(fn_vel) = ue_ui::find_fn_on_obj(g, pawn, "GetVelocity") {
                            let mut pv = ue_ui::DynParams::new();
                            if pv.call(g, pawn, fn_vel).is_ok() {
                                if let Some(v) = pv.read_prop::<FVector>(g, fn_vel, "ReturnValue") {
                                    speed_2d = (v.x * v.x + v.y * v.y).sqrt();
                                }
                            }
                        }
                    }
                    if let Some(fn_loc) = ue_ui::find_fn_on_obj(g, pawn, "K2_GetActorLocation") {
                        let mut pl = ue_ui::DynParams::new();
                        if pl.call(g, pawn, fn_loc).is_ok() {
                            if let Some(loc) = pl.read_prop::<FVector>(g, fn_loc, "ReturnValue") {
                                pos_opt = Some([loc.x, loc.y, loc.z]);
                            }
                        }
                    }
                }
            }
        }
    }
    (speed_2d, pos_opt)
}

unsafe fn sniff_rtpc_scale(g: &EngineGlobals, ufunc: *mut UFunction, parms: *mut c_void) {
    if parms.is_null() {
        return;
    }
    let Some(pool) = global_name_pool(g) else { return };
    let val_info = resolve_property_offset(&(*ufunc).base, pool, "Value");
    let obj_info = resolve_property_offset(&(*ufunc).base, pool, "RTPCValue");
    let name_info = resolve_property_offset(&(*ufunc).base, pool, "RTPC");
    let Some(vi) = val_info else { return };
    if vi.offset + size_of::<f32>() > (*ufunc).parms_size as usize {
        return;
    }
    let val = core::ptr::read_unaligned((parms as *const u8).add(vi.offset) as *const f32);
    if !val.is_finite() {
        return;
    }
    let mut rtpc_name = None;
    let mut rtpc_obj = core::ptr::null_mut();
    if let Some(oi) = obj_info {
        if oi.offset + size_of::<*mut UObject>() <= (*ufunc).parms_size as usize {
            rtpc_obj = core::ptr::read_unaligned(
                (parms as *const u8).add(oi.offset) as *const *mut UObject,
            );
            if !rtpc_obj.is_null() && is_readable_range(rtpc_obj as usize, size_of::<UObject>()) {
                rtpc_name = pool.resolve_name((*rtpc_obj).name_private);
            }
        }
    }
    if rtpc_name.is_none() {
        if let Some(ni) = name_info {
            if ni.offset + size_of::<lutt_ue5::FName>() <= (*ufunc).parms_size as usize {
                let fnm = core::ptr::read_unaligned(
                    (parms as *const u8).add(ni.offset) as *const lutt_ue5::FName,
                );
                rtpc_name = pool.resolve_name(fnm);
            }
        }
    }
    let Some(name) = rtpc_name else { return };
    let is_vol = matches!(name.as_str(), RTPC_MUSIC_NAME | RTPC_SFX_NAME | RTPC_DIALOGUE_NAME);
    if !is_vol {
        return;
    }
    if let Ok(mut st) = state_lock().lock() {
        if !rtpc_obj.is_null() {
            let weak = ue_ui::make_weak(g, rtpc_obj);
            match name.as_str() {
                RTPC_MUSIC_NAME => st.rtpc_music = weak,
                RTPC_SFX_NAME => st.rtpc_sfx = weak,
                RTPC_DIALOGUE_NAME => st.rtpc_dialogue = weak,
                _ => {}
            }
        }
        if val > 1.5 && st.rtpc_max_scale < 50.0 {
            st.rtpc_max_scale = 100.0;
            if !st.rtpc_scale_logged {
                st.rtpc_scale_logged = true;
                logger::info(
                    "AUDIO_MIXER",
                    &format!("[RUNTIME CHECK] detected Wwise RTPC {name} range=0..100 (sample={val:.1})"),
                );
            }
            FORCE_REAPPLY.store(true, Ordering::Release);
        }
    }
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

    match func_name.as_str() {
        "AnimNotify_Step" | "AnimNotify_Step_Crutch" => {
            let cls = object_class_name(g, obj as *mut UObject).unwrap_or_default();
            if !cls.contains("AnimBP_Holiday") {
                return false;
            }
            let cfg = config_store::qol_snapshot().audio;
            if !cfg.fix_looping_footsteps {
                return false;
            }
            let pause_open = world_state::is_pause_menu_open();
            let modal_open = modal_stack::has_any_modal();
            let cinematic = world_state::is_cinematic_playing();
            let is_falling = read_anim_is_falling(g, obj as *mut UObject);
            let (speed_2d, pos_opt) = read_anim_speed_and_pos(g, obj as *mut UObject);
            let now_ms = world_state::now_unix_ms();
            let recent_move = state_lock()
                .lock()
                .map(|mut st| {
                    if let Some(p) = pos_opt {
                        st.displacement.record(p, now_ms);
                    }
                    st.displacement.has_recent_displacement(now_ms)
                })
                .unwrap_or(false);
            if should_suppress_footstep(
                true,
                pause_open,
                modal_open,
                cinematic,
                is_falling,
                speed_2d,
                recent_move,
            ) {
                if let Ok(mut st) = state_lock().lock() {
                    st.footsteps_suppressed = st.footsteps_suppressed.saturating_add(1);
                    if st.footsteps_suppressed == 1
                        || st.footsteps_suppressed >= st.last_footstep_log_count + 50
                    {
                        st.last_footstep_log_count = st.footsteps_suppressed;
                        logger::info(
                            "AUDIO_FOOTSTEP",
                            &format!(
                                "suppressed={cnt} speed_2d={speed_2d:.1} falling={is_falling} pause={pause_open} modal={modal_open}",
                                cnt = st.footsteps_suppressed
                            ),
                        );
                    }
                }
                return true;
            }
            return false;
        }
        "WindowFocusChanged" => {
            if let Some(focused) = read_focus_param(g, ufunc, parms) {
                let mut changed = false;
                if let Ok(mut st) = state_lock().lock() {
                    if st.window_focused != focused {
                        st.window_focused = focused;
                        st.last_polled_fg = focused;
                        changed = true;
                    }
                }
                if changed {
                    let cfg = config_store::qol_snapshot().audio;
                    if cfg.mute_unfocused {
                        FORCE_REAPPLY.store(true, Ordering::Release);
                    }
                }
            }
        }
        "SetRTPCValue" => {
            sniff_rtpc_scale(g, ufunc, parms);
        }
        "ApplyAllUserOptions" => {
            let cfg = config_store::qol_snapshot().audio;
            if !is_vanilla_mixer_config(&cfg) || cfg.enforce_intro_mute {
                FORCE_REAPPLY.store(true, Ordering::Release);
            }
        }
        "Construct" => {
            let cls = object_class_name(g, obj as *mut UObject).unwrap_or_default();
            if cls.contains("UI_MovieCutscenePlayer") {
                if let Ok(mut st) = state_lock().lock() {
                    st.active_movie_widget = ue_ui::make_weak(g, obj as *mut UObject);
                    st.active_bink_player = FWeakObjectPtr::INVALID;
                    st.bink_diag_logged_ptr = 0;
                }
                PENDING_INTRO_SYNC.store(true, Ordering::Release);
            } else if cls.contains("W_MainMenu") {
                let cfg = config_store::qol_snapshot().audio;
                if !is_vanilla_mixer_config(&cfg) || cfg.enforce_intro_mute {
                    FORCE_REAPPLY.store(true, Ordering::Release);
                }
            }
        }
        "Destruct" => {
            let cls = object_class_name(g, obj as *mut UObject).unwrap_or_default();
            if cls.contains("UI_MovieCutscenePlayer") {
                if let Ok(mut st) = state_lock().lock() {
                    st.active_movie_widget = FWeakObjectPtr::INVALID;
                    st.active_bink_player = FWeakObjectPtr::INVALID;
                }
            }
        }
        "PostAkEvent" | "PostEvent" => {
            if let Some(cls) = object_class_name(g, obj as *mut UObject) {
                if cls.contains("Ak") || cls.contains("MovieCutscenePlayer") {
                    let cfg = config_store::qol_snapshot().audio;
                    if cfg.enforce_intro_mute {
                        let is_opening = event_mentions_opening_drive(g, ufunc, parms);
                        if is_opening {
                            let (focused, scale) = state_lock()
                                .lock()
                                .map(|st| (st.window_focused, st.rtpc_max_scale))
                                .unwrap_or((true, 1.0));
                            apply_mixer_levels(g, &cfg, focused, scale);
                            PENDING_INTRO_SYNC.store(true, Ordering::Release);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    false
}

unsafe fn event_mentions_opening_drive(
    g: &EngineGlobals,
    ufunc: *mut UFunction,
    parms: *mut c_void,
) -> bool {
    if parms.is_null() {
        return false;
    }
    let Some(pool) = global_name_pool(g) else { return false };
    for prop in ["AkEvent", "Event"] {
        if let Some(info) = resolve_property_offset(&(*ufunc).base, pool, prop) {
            if info.offset + size_of::<*mut UObject>() <= (*ufunc).parms_size as usize {
                let ev = core::ptr::read_unaligned(
                    (parms as *const u8).add(info.offset) as *const *mut UObject,
                );
                if !ev.is_null() && is_readable_range(ev as usize, size_of::<UObject>()) {
                    if let Some(name) = pool.resolve_name((*ev).name_private) {
                        if name.contains("OpeningDrive") {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_levels_apply_master_multiplier_and_focus_mute() {
        let mut cfg = AudioConfig::default();
        assert!(is_vanilla_mixer_config(&cfg));
        let full = compute_audio_levels(&cfg, true, 1.0);
        assert_eq!(full.master_bus, 1.0);
        assert_eq!(full.music_rtpc, 1.0);
        assert_eq!(full.sfx_rtpc, 1.0);
        assert_eq!(full.dialogue_rtpc, 1.0);
        assert_eq!(full.bink_volume, 1.0);
        assert!(!full.muted_unfocused);

        cfg.master_pct = 50;
        cfg.music_pct = 80;
        cfg.sfx_pct = 60;
        cfg.dialogue_pct = 40;
        assert!(!is_vanilla_mixer_config(&cfg));
        let mix = compute_audio_levels(&cfg, true, 1.0);
        assert!((mix.master_bus - 0.50).abs() < 1e-5);
        assert!((mix.music_rtpc - 0.40).abs() < 1e-5);
        assert!((mix.sfx_rtpc - 0.30).abs() < 1e-5);
        assert!((mix.dialogue_rtpc - 0.20).abs() < 1e-5);
        assert!((mix.bink_volume - 0.30).abs() < 1e-5);

        let scaled = compute_audio_levels(&cfg, true, 100.0);
        assert!((scaled.music_rtpc - 40.0).abs() < 1e-3);
        assert!((scaled.sfx_rtpc - 30.0).abs() < 1e-3);
        assert!((scaled.dialogue_rtpc - 20.0).abs() < 1e-3);
        assert!((scaled.bink_volume - 0.30).abs() < 1e-5);

        // Unfocused with mute_unfocused=false stays audible.
        let unfocused_open = compute_audio_levels(&cfg, false, 1.0);
        assert!(!unfocused_open.muted_unfocused);
        assert!((unfocused_open.master_bus - 0.50).abs() < 1e-5);

        // Unfocused with mute_unfocused=true zeroes every channel and Bink2.
        cfg.mute_unfocused = true;
        let muted = compute_audio_levels(&cfg, false, 100.0);
        assert!(muted.muted_unfocused);
        assert_eq!(muted.master_bus, 0.0);
        assert_eq!(muted.music_rtpc, 0.0);
        assert_eq!(muted.sfx_rtpc, 0.0);
        assert_eq!(muted.dialogue_rtpc, 0.0);
        assert_eq!(muted.bink_volume, 0.0);
    }

    #[test]
    fn footstep_suppression_and_displacement_tracker() {
        assert!(!should_suppress_footstep(false, true, true, true, true, 0.0, false));
        assert!(should_suppress_footstep(true, true, false, false, false, 300.0, true));
        assert!(should_suppress_footstep(true, false, true, false, false, 300.0, true));
        assert!(should_suppress_footstep(true, false, false, true, false, 300.0, true));
        assert!(should_suppress_footstep(true, false, false, false, true, 300.0, true));
        assert!(should_suppress_footstep(true, false, false, false, false, 4.9, false));
        assert!(!should_suppress_footstep(true, false, false, false, false, 4.9, true));
        assert!(!should_suppress_footstep(true, false, false, false, false, 5.0, false));
        assert!(should_suppress_footstep(true, false, false, false, false, f64::NAN, false));

        let mut dt = DisplacementTracker::default();
        dt.record([100.0, 200.0, 50.0], 1000);
        assert!(!dt.has_recent_displacement(1050));
        dt.record([100.5, 200.5, 50.0], 1050);
        assert!(!dt.has_recent_displacement(1050));
        dt.record([103.0, 200.5, 50.0], 1100);
        assert!(dt.has_recent_displacement(1200));
        assert!(!dt.has_recent_displacement(1300));
    }
}
