//! Camera mode persistence, FOV, ultrawide Vert+, camera reset, and photo-mode controls.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::{UltrawideMode, ViewModePref};
use lutt_ue5::camera_ue::{
    camera_post_process_ptr, set_camera_constrain_aspect_ratio, set_camera_fov,
    set_local_player_aspect_constraint, AspectRatioAxisConstraint,
};
use lutt_ue5::types::FVector;
use lutt_ue5::{
    fname_from_str, global_name_pool, is_engine_ready, is_readable_range, resolve_property_offset,
    EFindName, EngineGlobals, FRotator, FStructProperty, UObject,
};

use crate::config_store;
use crate::ui_core::registry::ue_ui;
use crate::world_state;

pub const PHOTO_TETHER_MAX_CM: f64 = 15_000.0; // 150 m
const ZONE_SETTLE_SECS: f32 = 0.40;
const ULTRA_FOV_THROTTLE_SECS: f32 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq)]
struct PhotoPpOverrides {
    dof_fstop: f32,
    exposure_bias: f32,
    vignette: f32,
    bloom: f32,
    roll_deg: f32,
    dirty: bool,
}

impl Default for PhotoPpOverrides {
    fn default() -> Self {
        Self {
            dof_fstop: 4.0,
            exposure_bias: 0.0,
            vignette: 0.4,
            bloom: 0.675,
            roll_deg: 0.0,
            dirty: false,
        }
    }
}

#[derive(Default)]
struct CameraFnameIds {
    ready: AtomicBool,
    switch_view_mode: AtomicU32,
    switch_default_view_mode: AtomicU32,
    receive_begin_play: AtomicU32,
    receive_end_play: AtomicU32,
    loading_finished: AtomicU32,
    match_scene_capture: AtomicU32,
}

#[derive(Default)]
struct CameraState {
    vert_plus_applied: bool,
    pending_view_mode_reapply: bool,
    pending_camera_reset: bool,
    photo_anchor: Option<FVector>,
    photo_base_speed: Option<f32>,
    photo_pp: PhotoPpOverrides,
    photo_pp_touched: bool,
    uv_accum_secs: f32,
    last_uv_rev: u64,
    last_uv_zone: String,
    last_uv_photo: bool,
    last_uv_cine: bool,
}

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static STATE: OnceLock<Mutex<CameraState>> = OnceLock::new();
static PHOTO_MODE_ACTIVE: AtomicBool = AtomicBool::new(false);
static APPLYING_VIEW_MODE: AtomicBool = AtomicBool::new(false);
static FNAMES: CameraFnameIds = CameraFnameIds {
    ready: AtomicBool::new(false),
    switch_view_mode: AtomicU32::new(0),
    switch_default_view_mode: AtomicU32::new(0),
    receive_begin_play: AtomicU32::new(0),
    receive_end_play: AtomicU32::new(0),
    loading_finished: AtomicU32::new(0),
    match_scene_capture: AtomicU32::new(0),
};

fn state_lock() -> &'static Mutex<CameraState> {
    STATE.get_or_init(|| Mutex::new(CameraState::default()))
}

#[inline]
pub(crate) const fn should_enable_vert_plus(mode: UltrawideMode, vp_w: f32, vp_h: f32) -> bool {
    match mode {
        UltrawideMode::Off => false,
        UltrawideMode::Always => true,
        UltrawideMode::Auto => vp_h > 1.0 && (vp_w / vp_h) > 1.85,
    }
}

#[inline]
pub(crate) const fn enum_byte_to_view_mode(val: u8) -> Option<ViewModePref> {
    match val {
        0 => Some(ViewModePref::Cinematic),
        1 => Some(ViewModePref::FirstPerson),
        2 => Some(ViewModePref::ThirdPerson),
        _ => None,
    }
}

#[inline]
pub(crate) const fn view_mode_to_enum_byte(pref: ViewModePref) -> Option<u8> {
    match pref {
        ViewModePref::Vanilla => None,
        ViewModePref::Cinematic | ViewModePref::Isometric25D => Some(0),
        ViewModePref::FirstPerson => Some(1),
        ViewModePref::ThirdPerson => Some(2),
    }
}

#[inline]
pub(crate) fn can_apply_saved_view_mode(snap: &world_state::WorldStateSnapshot) -> bool {
    snap.in_playable_world
        && !snap.loading_screen
        && snap.zone_elapsed_secs >= ZONE_SETTLE_SECS
        && !snap.cinematic_playing
        && !snap.in_bike
        && !snap.in_photo_mode
        && !snap.in_wardrobe
}

#[inline]
pub(crate) fn sanitize_photo_pp(
    dof_fstop: f32,
    exposure_bias: f32,
    vignette: f32,
    bloom: f32,
    roll_deg: f32,
) -> (f32, f32, f32, f32, f32) {
    let f = |v: f32, def: f32, lo: f32, hi: f32| {
        if v.is_finite() { v.clamp(lo, hi) } else { def }
    };
    (
        f(dof_fstop, 4.0, 0.7, 32.0),
        f(exposure_bias, 0.0, -4.0, 4.0),
        f(vignette, 0.4, 0.0, 1.0),
        f(bloom, 0.675, 0.0, 8.0),
        f(roll_deg, 0.0, -45.0, 45.0),
    )
}

pub(crate) fn clamp_tether_cm(anchor: FVector, pos: FVector, max_cm: f64) -> (FVector, bool) {
    let dx = pos.x - anchor.x;
    let dy = pos.y - anchor.y;
    let dz = pos.z - anchor.z;
    let dist_sq = dx * dx + dy * dy + dz * dz;
    let limit_sq = max_cm * max_cm;
    if !dist_sq.is_finite() || dist_sq <= limit_sq {
        return (pos, false);
    }
    let scale = max_cm / dist_sq.sqrt();
    (
        FVector {
            x: anchor.x + dx * scale,
            y: anchor.y + dy * scale,
            z: anchor.z + dz * scale,
        },
        true,
    )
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
    set(&FNAMES.switch_view_mode, "Switch View Mode");
    set(&FNAMES.switch_default_view_mode, "SwitchToDefaultViewModeForCurrentInput");
    set(&FNAMES.receive_begin_play, "ReceiveBeginPlay");
    set(&FNAMES.receive_end_play, "ReceiveEndPlay");
    set(&FNAMES.loading_finished, "LoadingFinishedDispatcher");
    set(&FNAMES.match_scene_capture, "MatchSceneCaptureToCamera");
    FNAMES.ready.store(true, Ordering::Release);
}

unsafe fn object_class_name(g: &EngineGlobals, obj: *mut c_void) -> Option<String> {
    let uobj = obj as *const UObject;
    if uobj.is_null() || (*uobj).class_private.is_null() {
        return None;
    }
    let pool = global_name_pool(g)?;
    pool.resolve_name((*(*uobj).class_private).base.base.base.name_private)
}

unsafe fn write_pp_override_float(
    g: &EngineGlobals,
    cam: *mut UObject,
    override_prop: &str,
    value_prop: &str,
    val: f32,
) {
    let Some(pp_ptr) = camera_post_process_ptr(g, cam) else { return };
    let Some(pool) = global_name_pool(g) else { return };
    if (*cam).class_private.is_null() {
        return;
    }
    let Some(prop) = lutt_ue5::find_property(&(*(*cam).class_private).base, pool, "PostProcessSettings") else {
        return;
    };
    let sp = prop as *const FStructProperty;
    if (*sp).struct_type.is_null() {
        return;
    }
    let st = &(*(*sp).struct_type).base;
    if let Some(ov) = resolve_property_offset(st, pool, override_prop) {
        let _ = lutt_ue5::reflection::write_bool_property(pp_ptr, &ov, true);
    }
    if let Some(vp) = resolve_property_offset(st, pool, value_prop) {
        let addr = (pp_ptr as usize).saturating_add(vp.offset);
        if is_readable_range(addr, size_of::<f32>()) {
            *(addr as *mut f32) = val;
        }
    }
}

unsafe fn find_active_camera_component(g: &EngineGlobals, owner: *mut UObject) -> Option<*mut UObject> {
    for prop in ["Camera", "FollowCamera", "FirstPersonCamera", "CameraComponent"] {
        if let Some(cam) = ue_ui::read_obj_prop(g, owner, prop) {
            return Some(cam);
        }
    }
    None
}

unsafe fn apply_ultrawide_and_fov(g: &EngineGlobals, snap: &world_state::WorldStateSnapshot) {
    let Some(world) = ue_ui::get_live_gworld(g) else { return };
    let Some(pc) = ue_ui::get_primary_player_controller(g, world) else { return };
    let cfg = config_store::qol_snapshot();

    let vp = ue_ui::get_viewport_size(g, pc).unwrap_or([1920.0, 1080.0]);
    let enable = should_enable_vert_plus(cfg.display.ultrawide_vert_plus, vp[0], vp[1]);
    let prev = state_lock().lock().map(|s| s.vert_plus_applied).unwrap_or(false);
    if enable || prev {
        if let Some(lp) = ue_ui::read_obj_prop(g, pc, "Player") {
            let mode = if enable {
                AspectRatioAxisConstraint::MaintainYFOV
            } else {
                AspectRatioAxisConstraint::MaintainXFOV
            };
            let _ = set_local_player_aspect_constraint(g, lp, mode);
            if let Ok(mut st) = state_lock().lock() {
                st.vert_plus_applied = enable;
            }
        }
    }

    if !snap.in_playable_world || snap.cinematic_playing || snap.in_photo_mode {
        return;
    }
    let pawn = ue_ui::find_fn_on_obj(g, pc, "K2_GetPawn").and_then(|f| {
        let mut p = ue_ui::DynParams::new();
        p.call(g, pc, f).ok()?;
        p.read_prop::<*mut UObject>(g, f, "ReturnValue")
    });
    if let Some(cam) = pawn.and_then(|p| find_active_camera_component(g, p)) {
        if enable {
            let _ = set_camera_constrain_aspect_ratio(g, cam, false);
        }
        if cfg.display.fov_degrees >= 60.0 {
            let _ = set_camera_fov(g, cam, cfg.display.fov_degrees.clamp(60.0, 110.0));
        }
    }
}

unsafe fn apply_photo_mode_tick(g: &EngineGlobals) {
    let pawns = ue_ui::find_live_objects_by_class(g, "Pawn_PhotoMode_C");
    let Some(&pawn) = pawns.first() else {
        // Unexpected teardown: guarantee clean exit state restore.
        restore_after_photo_mode(g, true);
        return;
    };
    let (pp, touched, anchor) = state_lock()
        .lock()
        .map(|s| (s.photo_pp, s.photo_pp_touched, s.photo_anchor))
        .unwrap_or_default();

    // Enforce 150m tether clamp around entry anchor.
    if let Some(fn_loc) = ue_ui::find_fn_on_obj(g, pawn, "K2_GetActorLocation") {
        let mut p = ue_ui::DynParams::new();
        if p.call(g, pawn, fn_loc).is_ok() {
            if let Some(pos) = p.read_prop::<FVector>(g, fn_loc, "ReturnValue") {
                if let Some(origin) = anchor {
                    let (clamped, did_clamp) = clamp_tether_cm(origin, pos, PHOTO_TETHER_MAX_CM);
                    if did_clamp {
                        if let Some(fn_set) = ue_ui::find_fn_on_obj(g, pawn, "K2_SetActorLocation") {
                            let mut sp = ue_ui::DynParams::new();
                            sp.write_prop(g, fn_set, "NewLocation", clamped);
                            sp.write_bool(g, fn_set, "bSweep", false);
                            sp.write_bool(g, fn_set, "bTeleport", true);
                            let _ = sp.call(g, pawn, fn_set);
                        }
                    }
                } else if let Ok(mut st) = state_lock().lock() {
                    st.photo_anchor = Some(pos);
                }
            }
        }
    }

    // Scale Photo Mode free-cam movement speed relative to captured pawn baseline.
    let speed_mult = config_store::qol_snapshot().camera.photo_freecam_speed.clamp(0.25, 4.0);
    if let Some(move_comp) = ue_ui::read_obj_prop(g, pawn, "MovementComponent")
        .or_else(|| ue_ui::read_obj_prop(g, pawn, "FloatingPawnMovement"))
    {
        if !(*move_comp).class_private.is_null() {
            if let Some(pool) = global_name_pool(g) {
                if let Some(info) = resolve_property_offset(&(*(*move_comp).class_private).base, pool, "MaxSpeed") {
                    let addr = (move_comp as usize).saturating_add(info.offset);
                    if is_readable_range(addr, size_of::<f32>()) {
                        let base = state_lock()
                            .lock()
                            .ok()
                            .and_then(|mut s| {
                                let b = *s.photo_base_speed.get_or_insert(*(addr as *const f32));
                                (b.is_finite() && b > 1.0).then_some(b)
                            });
                        if let Some(b) = base {
                            *(addr as *mut f32) = b * speed_mult;
                        }
                    }
                }
            }
        }
    }

    if let Some(cam) = ue_ui::read_obj_prop(g, pawn, "Camera") {
        if touched || pp.dirty {
            write_pp_override_float(g, cam, "bOverride_DepthOfFieldFstop", "DepthOfFieldFstop", pp.dof_fstop);
            write_pp_override_float(g, cam, "bOverride_AutoExposureBias", "AutoExposureBias", pp.exposure_bias);
            write_pp_override_float(g, cam, "bOverride_VignetteIntensity", "VignetteIntensity", pp.vignette);
            write_pp_override_float(g, cam, "bOverride_BloomIntensity", "BloomIntensity", pp.bloom);
            write_pp_override_float(g, cam, "bOverride_FilmSlope", "FilmSlope", 0.88);
            if let Some(fn_rot) = ue_ui::find_fn_on_obj(g, cam, "K2_SetRelativeRotation") {
                let mut rp = ue_ui::DynParams::new();
                rp.write_prop(g, fn_rot, "NewRotation", FRotator { pitch: 0.0, yaw: 0.0, roll: pp.roll_deg as f64 });
                let _ = rp.call(g, cam, fn_rot);
            }
            if let Some(fn_match) = ue_ui::find_fn_on_obj(g, pawn, "MatchSceneCaptureToCamera") {
                let mut mp = ue_ui::DynParams::new();
                let _ = mp.call(g, pawn, fn_match);
            }
            if let Ok(mut st) = state_lock().lock() {
                st.photo_pp.dirty = false;
            }
        }
    }
}

unsafe fn restore_after_photo_mode(g: &EngineGlobals, abnormal_exit: bool) {
    PHOTO_MODE_ACTIVE.store(false, Ordering::Release);
    world_state::set_in_photo_mode(false);
    if let Ok(mut st) = state_lock().lock() {
        st.photo_anchor = None;
        st.photo_base_speed = None;
        st.photo_pp_touched = false;
    }
    if let Some(world) = ue_ui::get_live_gworld(g) {
        if let Some(pc) = ue_ui::get_primary_player_controller(g, world) {
            if let Some(pawn) = ue_ui::find_fn_on_obj(g, pc, "K2_GetPawn").and_then(|f| {
                let mut p = ue_ui::DynParams::new();
                p.call(g, pc, f).ok()?;
                p.read_prop::<*mut UObject>(g, f, "ReturnValue")
            }) {
                if let Some(fn_vt) = ue_ui::find_fn_on_obj(g, pc, "SetViewTargetWithBlend") {
                    let mut p = ue_ui::DynParams::new();
                    p.write_prop(g, fn_vt, "NewViewTarget", pawn);
                    let _ = p.call(g, pc, fn_vt);
                }
            }
            if abnormal_exit {
                let _ = ue_ui::flush_player_pressed_keys(g);
                if let Some(fn_mode) = ue_ui::find_fn_on_obj(g, pc, "SetInputMode_GameOnly") {
                    let mut p = ue_ui::DynParams::new();
                    let _ = p.call(g, pc, fn_mode);
                }
            }
        }
    }
}

unsafe fn apply_saved_view_mode(g: &EngineGlobals, target: u8) {
    let comps = ue_ui::find_live_objects_by_class(g, "ViewModeManagerComponent_C");
    let Some(&comp) = comps.first() else { return };
    let Some(func) = ue_ui::find_fn_on_obj(g, comp, "Switch View Mode") else { return };
    APPLYING_VIEW_MODE.store(true, Ordering::Release);
    let mut p = ue_ui::DynParams::new();
    p.write_prop::<u8>(g, func, "NewViewMode", target);
    let _ = p.call(g, comp, func);
    APPLYING_VIEW_MODE.store(false, Ordering::Release);
}

unsafe fn invoke_camera_reset(g: &EngineGlobals) -> bool {
    let mut ran = false;
    for comp in ue_ui::find_live_objects_by_class(g, "ViewModeManagerComponent_C") {
        if let Some(f) = ue_ui::find_fn_on_obj(g, comp, "ResetSpringArmRelativeRotation") {
            let mut p = ue_ui::DynParams::new();
            if p.call(g, comp, f).is_ok() {
                ran = true;
            }
        }
    }
    for ch in ue_ui::find_live_objects_by_class(g, "BP_HolidayCharacter_C") {
        if let Some(f) = ue_ui::find_fn_on_obj(g, ch, "OrientToLevel") {
            let mut p = ue_ui::DynParams::new();
            if p.call(g, ch, f).is_ok() {
                ran = true;
            }
        }
    }
    ran
}

pub fn init(globals: &'static EngineGlobals) {
    let _ = GLOBALS.set(globals);
    PHOTO_MODE_ACTIVE.store(false, Ordering::Release);
    APPLYING_VIEW_MODE.store(false, Ordering::Release);
}

pub fn on_engine_tick(dt: f32) {
    let Some(g) = GLOBALS.get().copied() else { return };
    if !is_engine_ready(g) {
        return;
    }
    let safe_dt = world_state::sanitize_dt(dt, 0.25);
    let snap = world_state::snapshot();
    let rev = config_store::qol_revision();
    let run_uv = state_lock()
        .lock()
        .map(|mut s| {
            s.uv_accum_secs += safe_dt;
            let dirty = s.last_uv_rev != rev
                || s.last_uv_zone != snap.location_id
                || s.last_uv_photo != snap.in_photo_mode
                || s.last_uv_cine != snap.cinematic_playing;
            if dirty || s.uv_accum_secs >= ULTRA_FOV_THROTTLE_SECS {
                s.uv_accum_secs = 0.0;
                s.last_uv_rev = rev;
                s.last_uv_zone = snap.location_id.clone();
                s.last_uv_photo = snap.in_photo_mode;
                s.last_uv_cine = snap.cinematic_playing;
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if run_uv {
            apply_ultrawide_and_fov(g, &snap);
        }

        let (do_reapply, do_reset) = state_lock()
            .lock()
            .map(|mut s| {
                let r = s.pending_camera_reset;
                s.pending_camera_reset = false;
                (s.pending_view_mode_reapply, r)
            })
            .unwrap_or((false, false));

        if do_reset {
            let _ = invoke_camera_reset(g);
        }
        if do_reapply && can_apply_saved_view_mode(&snap) {
            let cfg = config_store::qol_snapshot();
            if cfg.camera.remember_view_mode {
                if let Some(mode_byte) = view_mode_to_enum_byte(cfg.camera.last_view_mode) {
                    apply_saved_view_mode(g, mode_byte);
                }
            }
            if let Ok(mut s) = state_lock().lock() {
                s.pending_view_mode_reapply = false;
            }
        }
        if PHOTO_MODE_ACTIVE.load(Ordering::Acquire) {
            apply_photo_mode_tick(g);
        }
    }));
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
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

    if fn_id == FNAMES.switch_view_mode.load(Ordering::Relaxed) && !APPLYING_VIEW_MODE.load(Ordering::Acquire) {
        let snap = world_state::snapshot();
        if !parms.is_null() && can_apply_saved_view_mode(&snap) {
            let raw = unsafe { *(parms as *const u8) };
            if let Some(pref) = enum_byte_to_view_mode(raw) {
                let cfg = config_store::qol_snapshot();
                if cfg.camera.remember_view_mode && cfg.camera.last_view_mode != pref {
                    let _ = config_store::update_qol(|c| c.camera.last_view_mode = pref);
                }
            }
        }
        return false;
    }

    if fn_id == FNAMES.switch_default_view_mode.load(Ordering::Relaxed) {
        let cfg = config_store::qol_snapshot();
        let snap = world_state::snapshot();
        if cfg.camera.remember_view_mode
            && view_mode_to_enum_byte(cfg.camera.last_view_mode).is_some()
            && snap.in_playable_world
            && !snap.cinematic_playing
            && !snap.in_bike
            && !snap.in_photo_mode
            && !snap.in_wardrobe
        {
            if let Ok(mut s) = state_lock().lock() {
                s.pending_view_mode_reapply = true;
            }
            return true;
        }
        return false;
    }

    if fn_id == FNAMES.loading_finished.load(Ordering::Relaxed) {
        if let Ok(mut s) = state_lock().lock() {
            s.pending_view_mode_reapply = true;
        }
        return false;
    }

    if fn_id == FNAMES.receive_begin_play.load(Ordering::Relaxed) {
        if let Some(cls) = unsafe { object_class_name(g, obj) } {
            if cls == "Pawn_PhotoMode_C" {
                PHOTO_MODE_ACTIVE.store(true, Ordering::Release);
                world_state::set_in_photo_mode(true);
            } else if cls == "BP_HolidayCharacter_C" {
                if let Ok(mut s) = state_lock().lock() {
                    s.pending_view_mode_reapply = true;
                }
            }
        }
        return false;
    }

    if fn_id == FNAMES.receive_end_play.load(Ordering::Relaxed) {
        if let Some(cls) = unsafe { object_class_name(g, obj) } {
            if cls == "Pawn_PhotoMode_C" {
                let _ = catch_unwind(AssertUnwindSafe(|| unsafe { restore_after_photo_mode(g, false) }));
            }
        }
        return false;
    }

    if fn_id == FNAMES.match_scene_capture.load(Ordering::Relaxed) && PHOTO_MODE_ACTIVE.load(Ordering::Acquire) {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { apply_photo_mode_tick(g) }));
    }
    false
}

pub fn shutdown() {
    if PHOTO_MODE_ACTIVE.load(Ordering::Acquire) {
        if let Some(g) = GLOBALS.get().copied() {
            if is_engine_ready(g) {
                let _ = catch_unwind(AssertUnwindSafe(|| unsafe { restore_after_photo_mode(g, false) }));
            }
        }
    }
    PHOTO_MODE_ACTIVE.store(false, Ordering::Release);
    world_state::set_in_photo_mode(false);
    APPLYING_VIEW_MODE.store(false, Ordering::Release);
    if let Ok(mut s) = state_lock().lock() {
        *s = CameraState::default();
    }
}

pub fn trigger_camera_reset() -> bool {
    let Some(g) = GLOBALS.get().copied() else { return false };
    if !is_engine_ready(g) {
        if let Ok(mut s) = state_lock().lock() {
            s.pending_camera_reset = true;
        }
        return false;
    }
    catch_unwind(AssertUnwindSafe(|| unsafe { invoke_camera_reset(g) })).unwrap_or(false)
}

pub fn set_photo_pp_overrides(
    dof_fstop: f32,
    exposure_bias: f32,
    vignette: f32,
    bloom: f32,
    roll_deg: f32,
) {
    let (d, e, v, b, r) = sanitize_photo_pp(dof_fstop, exposure_bias, vignette, bloom, roll_deg);
    if let Ok(mut s) = state_lock().lock() {
        s.photo_pp = PhotoPpOverrides {
            dof_fstop: d,
            exposure_bias: e,
            vignette: v,
            bloom: b,
            roll_deg: r,
            dirty: true,
        };
        s.photo_pp_touched = true;
    }
}

pub fn photo_mode_active() -> bool {
    PHOTO_MODE_ACTIVE.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ultrawide_vert_plus_threshold() {
        assert!(!should_enable_vert_plus(UltrawideMode::Off, 3440.0, 1440.0));
        assert!(should_enable_vert_plus(UltrawideMode::Always, 1920.0, 1080.0));
        assert!(!should_enable_vert_plus(UltrawideMode::Auto, 1920.0, 1080.0));
        assert!(should_enable_vert_plus(UltrawideMode::Auto, 3440.0, 1440.0));
        assert!(!should_enable_vert_plus(UltrawideMode::Auto, 1920.0, 0.0));
    }

    #[test]
    fn view_mode_roundtrip_and_settle_guards() {
        assert_eq!(enum_byte_to_view_mode(0), Some(ViewModePref::Cinematic));
        assert_eq!(enum_byte_to_view_mode(1), Some(ViewModePref::FirstPerson));
        assert_eq!(enum_byte_to_view_mode(2), Some(ViewModePref::ThirdPerson));
        assert_eq!(enum_byte_to_view_mode(9), None);
        assert_eq!(view_mode_to_enum_byte(ViewModePref::Vanilla), None);
        assert_eq!(view_mode_to_enum_byte(ViewModePref::FirstPerson), Some(1));

        let mut snap = world_state::WorldStateSnapshot {
            in_playable_world: true,
            zone_elapsed_secs: 1.0,
            ..Default::default()
        };
        assert!(can_apply_saved_view_mode(&snap));
        snap.zone_elapsed_secs = 0.1;
        assert!(!can_apply_saved_view_mode(&snap));
        snap.zone_elapsed_secs = 1.0;
        snap.in_bike = true;
        assert!(!can_apply_saved_view_mode(&snap));
        snap.in_bike = false;
        snap.in_photo_mode = true;
        assert!(!can_apply_saved_view_mode(&snap));
    }

    #[test]
    fn photo_pp_clamping_and_tether() {
        let (d, e, v, b, r) = sanitize_photo_pp(f32::NAN, 99.0, -2.0, 20.0, -180.0);
        assert_eq!((d, e, v, b, r), (4.0, 4.0, 0.0, 8.0, -45.0));

        let origin = FVector { x: 100.0, y: 200.0, z: 300.0 };
        let inside = FVector { x: 500.0, y: 200.0, z: 300.0 };
        assert!(!clamp_tether_cm(origin, inside, PHOTO_TETHER_MAX_CM).1);
        let far = FVector { x: 100.0 + 30_000.0, y: 200.0, z: 300.0 };
        let (clamped, did_clamp) = clamp_tether_cm(origin, far, PHOTO_TETHER_MAX_CM);
        assert!(did_clamp);
        assert!((clamped.x - (100.0 + PHOTO_TETHER_MAX_CM)).abs() < 1e-3);
    }

    #[test]
    fn public_api_safe_without_engine() {
        set_photo_pp_overrides(2.8, 0.5, 0.3, 1.0, 5.0);
        assert!(!photo_mode_active());
        assert!(!trigger_camera_reset());
        shutdown();
    }
}
