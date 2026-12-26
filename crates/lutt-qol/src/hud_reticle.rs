//! Custom snow reticle overlay, HUD scaling, subtitle scaling, and HUD toggle.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use lutt_assets::reticle_png;
use lutt_qol_schema::{ReticleHudConfig, ReticleStyle};
use lutt_ue5::types::{slate_visibility, FVector2D, FWeakObjectPtr};
use lutt_ue5::{
    call_original_process_event, fname_from_str, global_name_pool, is_engine_ready, EFindName,
    EngineGlobals, FUObjectArray, UObject,
};

use crate::config_store;
use crate::runtime::logger;
use crate::ui_core::modal_stack;
use crate::ui_core::registry::{linear_from_rgba, ue_ui};
use crate::world_state;

const RETICLE_SCAN_INTERVAL_SECS: f32 = 1.0;
const RETICLE_FALLBACK_APPLY_SECS: f32 = 0.12;

#[derive(Default)]
struct HudReticleState {
    tex_cache: HashMap<String, FWeakObjectPtr>,
    rooted_ptrs: Vec<usize>,
    last_hud_hidden_applied: Option<bool>,
    saved_hud_vis: Option<u8>,
    last_hud_scale_applied: Option<f32>,
    last_sub_scale_applied: Option<f32>,
    last_zone: String,
    scan_accum_secs: f32,
    fallback_accum_secs: f32,
    cached_huds: Vec<FWeakObjectPtr>,
    cached_subs: Vec<FWeakObjectPtr>,
    cached_crosshairs: Vec<FWeakObjectPtr>,
    cached_cursors: Vec<FWeakObjectPtr>,
    crosshair_collapsed_by_mod: bool,
    cursor_collapsed_by_mod: bool,
    last_logged_apply: Option<(String, ReticleStyle)>,
    logged_pe_tick_cls: Vec<String>,
    logged_restore_cls: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReticleSlot {
    Crosshair,
    Cursor,
}

impl ReticleSlot {
    fn from_class(cls_name: &str) -> Option<Self> {
        match cls_name {
            "Widget_AimCrosshair_C" => Some(Self::Crosshair),
            "W_Cursor_C" => Some(Self::Cursor),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReticleVisAction {
    None,
    Collapse,
    RestoreVanilla,
}

fn step_reticle_vis_flag(
    collapsed_by_mod: &mut bool,
    show: bool,
    is_vanilla: bool,
    parent_hidden: bool,
    cur_img_vis: Option<u8>,
) -> ReticleVisAction {
    if !show {
        if cur_img_vis != Some(slate_visibility::COLLAPSED) {
            *collapsed_by_mod = true;
            ReticleVisAction::Collapse
        } else {
            ReticleVisAction::None
        }
    } else if is_vanilla {
        if *collapsed_by_mod && !parent_hidden {
            *collapsed_by_mod = false;
            ReticleVisAction::RestoreVanilla
        } else {
            ReticleVisAction::None
        }
    } else if !parent_hidden {
        *collapsed_by_mod = false;
        ReticleVisAction::None
    } else {
        ReticleVisAction::None
    }
}

fn apply_state_vis_transition(
    s: &mut HudReticleState,
    slot: ReticleSlot,
    show: bool,
    is_vanilla: bool,
    parent_hidden: bool,
    cur_img_vis: Option<u8>,
) -> ReticleVisAction {
    let flag = match slot {
        ReticleSlot::Crosshair => &mut s.crosshair_collapsed_by_mod,
        ReticleSlot::Cursor => &mut s.cursor_collapsed_by_mod,
    };
    step_reticle_vis_flag(flag, show, is_vanilla, parent_hidden, cur_img_vis)
}

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static STATE: OnceLock<Mutex<HudReticleState>> = OnceLock::new();
static HUD_HIDDEN_REQUESTED: AtomicBool = AtomicBool::new(false);
static IN_POST_TICK: AtomicBool = AtomicBool::new(false);
static TICK_FNAME_ID: AtomicU32 = AtomicU32::new(0);
static TICK_CACHE_READY: AtomicBool = AtomicBool::new(false);

fn state_lock() -> &'static Mutex<HudReticleState> {
    STATE.get_or_init(|| Mutex::new(HudReticleState::default()))
}

/// Pure visibility gate for HUD hiding; auto-reveals during menus, cutscenes, and modals.
#[inline]
pub(crate) fn effective_hud_hidden(
    requested: bool,
    snap: &world_state::WorldStateSnapshot,
    modal_open: bool,
) -> bool {
    requested
        && snap.in_playable_world
        && !snap.pause_menu_open
        && !snap.cinematic_playing
        && !snap.loading_screen
        && !snap.in_photo_mode
        && !snap.in_wardrobe
        && !modal_open
}

/// Pure visibility gate for crosshair and cursor widgets matching native gameplay rules.
#[inline]
pub(crate) fn should_show_reticle(
    cfg: &ReticleHudConfig,
    snap: &world_state::WorldStateSnapshot,
    modal_open: bool,
    hud_hidden: bool,
) -> bool {
    cfg.reticle_style != ReticleStyle::Hidden
        && !hud_hidden
        && !snap.cinematic_playing
        && !snap.pause_menu_open
        && !snap.loading_screen
        && !snap.in_photo_mode
        && !snap.in_wardrobe
        && !modal_open
}

unsafe fn set_render_scale(g: &EngineGlobals, widget: *mut UObject, scale: f64) {
    if let Some(f) = ue_ui::find_fn_on_obj(g, widget, "SetRenderScale") {
        let mut p = ue_ui::DynParams::new();
        if p.write_prop(g, f, "Scale", FVector2D { x: scale, y: scale }) {
            let _ = p.call(g, widget, f);
        }
    }
}

unsafe fn set_render_pivot(g: &EngineGlobals, widget: *mut UObject, px: f64, py: f64) {
    if let Some(f) = ue_ui::find_fn_on_obj(g, widget, "SetRenderTransformPivot") {
        let mut p = ue_ui::DynParams::new();
        if p.write_prop(g, f, "Pivot", FVector2D { x: px, y: py }) {
            let _ = p.call(g, widget, f);
        }
    }
}

unsafe fn resolve_reticle_texture(
    g: &EngineGlobals,
    world: *mut UObject,
    style: ReticleStyle,
) -> Option<*mut UObject> {
    let asset_id = style.asset_id()?;
    let png = reticle_png(asset_id)?;
    let mut st = state_lock().lock().ok()?;
    let existed = st.tex_cache.contains_key(asset_id);
    let tex = ue_ui::ensure_rooted_texture(g, world, &mut st.tex_cache, asset_id, png)?;
    if !existed {
        st.rooted_ptrs.push(tex as usize);
    }
    Some(tex)
}

unsafe fn apply_reticle_to_image(
    g: &EngineGlobals,
    widget: *mut UObject,
    cls_name: &str,
    image_prop: &str,
    world: *mut UObject,
    cfg: &ReticleHudConfig,
    show: bool,
) {
    let Some(img) = ue_ui::read_obj_prop(g, widget, image_prop) else { return };
    let is_vanilla = cfg.reticle_style == ReticleStyle::Vanilla;
    let cur_img_vis = if !show {
        ue_ui::get_widget_visibility(g, img)
    } else {
        None
    };
    let parent_hidden = if show {
        let parent_vis = ue_ui::get_widget_visibility(g, widget);
        matches!(
            parent_vis,
            Some(slate_visibility::COLLAPSED) | Some(slate_visibility::HIDDEN)
        )
    } else {
        false
    };
    let vis_action = if let Some(slot) = ReticleSlot::from_class(cls_name) {
        state_lock()
            .lock()
            .ok()
            .map(|mut s| apply_state_vis_transition(&mut s, slot, show, is_vanilla, parent_hidden, cur_img_vis))
            .unwrap_or(ReticleVisAction::None)
    } else if !show {
        ReticleVisAction::Collapse
    } else {
        ReticleVisAction::None
    };
    if !show {
        if vis_action == ReticleVisAction::Collapse {
            ue_ui::set_widget_visibility(g, img, slate_visibility::COLLAPSED);
        }
        return;
    }
    if is_vanilla {
        if vis_action == ReticleVisAction::RestoreVanilla {
            let vis_before = ue_ui::get_widget_visibility(g, img);
            ue_ui::set_widget_visibility(g, img, slate_visibility::HIT_TEST_INVISIBLE);
            let should_log = state_lock()
                .lock()
                .ok()
                .map(|mut s| {
                    if s.logged_restore_cls.iter().any(|c| c == cls_name) {
                        false
                    } else {
                        s.logged_restore_cls.push(cls_name.to_string());
                        true
                    }
                })
                .unwrap_or(false);
            if should_log {
                logger::info(
                    "HUD_RETICLE",
                    &format!("restored_vanilla cls={cls_name} vis_before={vis_before:?} vis_after=HIT_TEST_INVISIBLE"),
                );
            }
        }
    } else {
        if parent_hidden {
            return;
        }
        ue_ui::set_widget_visibility(g, img, slate_visibility::HIT_TEST_INVISIBLE);
        let tex_opt = resolve_reticle_texture(g, world, cfg.reticle_style);
        if let Some(tex) = tex_opt {
            ue_ui::set_image_texture(g, img, tex);
        }
        let target_px = 36.0;
        let desired_ok = if let Some(fd) = ue_ui::find_fn_on_obj(g, img, "SetDesiredSizeOverride") {
            let mut p = ue_ui::DynParams::new();
            if p.write_prop(g, fd, "DesiredSize", FVector2D { x: target_px, y: target_px }) {
                p.call(g, img, fd).is_ok()
            } else {
                false
            }
        } else {
            false
        };
        let mut slot_cls = String::new();
        let mut auto_ok = false;
        let mut size_ok = false;
        if let Some(slot) = ue_ui::read_obj_prop(g, img, "Slot") {
            if let Some(pool) = global_name_pool(g) {
                if !(*slot).class_private.is_null() {
                    slot_cls = pool
                        .resolve_name((*(*slot).class_private).base.base.base.name_private)
                        .unwrap_or_default();
                }
            }
            if let Some(fa) = ue_ui::find_fn_on_obj(g, slot, "SetAutoSize") {
                let mut p = ue_ui::DynParams::new();
                if p.write_bool(g, fa, "InbAutoSize", true) {
                    auto_ok = p.call(g, slot, fa).is_ok();
                }
            }
            if let Some(fs) = ue_ui::find_fn_on_obj(g, slot, "SetSize") {
                let mut p = ue_ui::DynParams::new();
                if p.write_prop(g, fs, "InSize", FVector2D { x: target_px, y: target_px }) {
                    size_ok = p.call(g, slot, fs).is_ok();
                }
            }
            if let Some(fal) = ue_ui::find_fn_on_obj(g, slot, "SetAlignment") {
                let mut p = ue_ui::DynParams::new();
                if p.write_prop(g, fal, "InAlignment", FVector2D { x: 0.5, y: 0.5 }) {
                    let _ = p.call(g, slot, fal);
                }
            }
        }
        ue_ui::set_image_color(g, img, linear_from_rgba(cfg.reticle_color.linear_rgba(), None));
        ue_ui::set_widget_render_opacity(g, img, 1.0);
        let should_log = state_lock()
            .lock()
            .ok()
            .map(|mut s| {
                let key = (cls_name.to_string(), cfg.reticle_style);
                if s.last_logged_apply.as_ref() == Some(&key) {
                    false
                } else {
                    s.last_logged_apply = Some(key);
                    true
                }
            })
            .unwrap_or(false);
        if should_log {
            logger::info(
                "HUD_RETICLE",
                &format!(
                    "applied cls={cls_name} style={:?} color={:?} scale={:.2} tex_ok={} desired_ok={desired_ok} slot={slot_cls} auto_ok={auto_ok} size_ok={size_ok}",
                    cfg.reticle_style,
                    cfg.reticle_color,
                    cfg.reticle_scale,
                    tex_opt.is_some()
                ),
            );
        }
    }
    let scale = cfg.reticle_scale.clamp(0.75, 2.0) as f64;
    if cfg.reticle_style != ReticleStyle::Vanilla || (scale - 1.0).abs() > 0.001 {
        set_render_pivot(g, img, 0.5, 0.5);
        set_render_scale(g, img, scale);
    }
}

unsafe fn refresh_cached_widgets(g: &EngineGlobals, zone: &str, force: bool) {
    let Ok(mut s) = state_lock().lock() else { return };
    s.cached_huds.retain(|&w| ue_ui::resolve_weak(g, w).is_some());
    s.cached_subs.retain(|&w| ue_ui::resolve_weak(g, w).is_some());
    s.cached_crosshairs.retain(|&w| ue_ui::resolve_weak(g, w).is_some());
    s.cached_cursors.retain(|&w| ue_ui::resolve_weak(g, w).is_some());
    let zone_changed = s.last_zone != zone;
    if !force && !zone_changed {
        return;
    }
    s.last_zone = zone.to_string();
    s.scan_accum_secs = 0.0;
    s.cached_huds.clear();
    s.cached_subs.clear();
    s.cached_crosshairs.clear();
    s.cached_cursors.clear();
    let Some(pool) = global_name_pool(g) else { return };
    let objs = ue_ui::find_live_objects_by_classes(
        g,
        &[
            "UI_PlayerHUD_C",
            "UI_Subtitles_C",
            "W_Subtitles_C",
            "Widget_AimCrosshair_C",
            "W_Cursor_C",
        ],
    );
    for obj in objs {
        if obj.is_null() || (*obj).class_private.is_null() {
            continue;
        }
        let Some(cls) = pool.resolve_name((*(*obj).class_private).base.base.base.name_private) else {
            continue;
        };
        let weak = ue_ui::make_weak(g, obj);
        match cls.as_str() {
            "UI_PlayerHUD_C" => s.cached_huds.push(weak),
            "UI_Subtitles_C" | "W_Subtitles_C" => s.cached_subs.push(weak),
            "Widget_AimCrosshair_C" => s.cached_crosshairs.push(weak),
            "W_Cursor_C" => s.cached_cursors.push(weak),
            _ => {}
        }
    }
}

unsafe fn apply_hud_and_subtitle_scaling(
    g: &EngineGlobals,
    cfg: &ReticleHudConfig,
    hidden: bool,
) {
    let hud_scale = cfg.hud_scale.clamp(0.85, 1.50) as f64;
    let sub_scale = cfg.subtitle_scale.clamp(0.85, 1.50) as f64;

    let (prev_hidden, saved_vis, prev_hud_scale, prev_sub_scale, huds, subs) = {
        let Ok(s) = state_lock().lock() else { return };
        (
            s.last_hud_hidden_applied,
            s.saved_hud_vis,
            s.last_hud_scale_applied,
            s.last_sub_scale_applied,
            s.cached_huds.clone(),
            s.cached_subs.clone(),
        )
    };

    let hid_changed = prev_hidden != Some(hidden);
    let hud_scale_changed = prev_hud_scale.is_none_or(|p| (p - hud_scale as f32).abs() > 0.001);
    let sub_scale_changed = prev_sub_scale.is_none_or(|p| (p - sub_scale as f32).abs() > 0.001);

    if hid_changed || (hud_scale_changed && ((hud_scale - 1.0).abs() > 0.001 || prev_hud_scale.is_some_and(|p| (p - 1.0).abs() > 0.001))) {
        let mut captured_vis = saved_vis;
        for w in huds {
            let Some(hud) = ue_ui::resolve_weak(g, w) else { continue };
            if hid_changed {
                if hidden {
                    if let Some(cur) = ue_ui::get_widget_visibility(g, hud) {
                        captured_vis = Some(cur);
                    }
                    ue_ui::set_widget_visibility(g, hud, slate_visibility::COLLAPSED);
                } else if prev_hidden == Some(true) {
                    let restore = captured_vis.unwrap_or(slate_visibility::SELF_HIT_TEST_INVISIBLE);
                    ue_ui::set_widget_visibility(g, hud, restore);
                }
            }
            if hud_scale_changed && ((hud_scale - 1.0).abs() > 0.001 || prev_hud_scale.is_some_and(|p| (p - 1.0).abs() > 0.001)) {
                // Pivot + SetRenderScale keeps anchored layout intact without touching negative offsets.
                set_render_pivot(g, hud, 0.5, 0.5);
                set_render_scale(g, hud, hud_scale);
            }
        }
        if let Ok(mut s) = state_lock().lock() {
            s.saved_hud_vis = captured_vis;
            s.last_hud_hidden_applied = Some(hidden);
            s.last_hud_scale_applied = Some(hud_scale as f32);
        }
    } else if hid_changed {
        if let Ok(mut s) = state_lock().lock() {
            s.last_hud_hidden_applied = Some(hidden);
        }
    }

    if sub_scale_changed && ((sub_scale - 1.0).abs() > 0.001 || prev_sub_scale.is_some_and(|p| (p - 1.0).abs() > 0.001)) {
        for w in subs {
            let Some(sub) = ue_ui::resolve_weak(g, w) else { continue };
            set_render_pivot(g, sub, 0.5, 1.0);
            set_render_scale(g, sub, sub_scale);
        }
        if let Ok(mut s) = state_lock().lock() {
            s.last_sub_scale_applied = Some(sub_scale as f32);
        }
    }
}

fn cache_tick_fname(g: &EngineGlobals) {
    if let Ok(fnm) = unsafe { fname_from_str(g, "Tick", EFindName::Find) } {
        if fnm.comparison_index != 0 {
            TICK_FNAME_ID.store(fnm.comparison_index, Ordering::Release);
            TICK_CACHE_READY.store(true, Ordering::Release);
        }
    }
}

unsafe fn widget_image_prop_for_class(g: &EngineGlobals, obj: *mut c_void) -> Option<(&'static str, &'static str)> {
    let uobj = obj as *const UObject;
    if uobj.is_null() || (*uobj).class_private.is_null() {
        return None;
    }
    let pool = global_name_pool(g)?;
    let name = pool.resolve_name((*(*uobj).class_private).base.base.base.name_private)?;
    match name.as_str() {
        "Widget_AimCrosshair_C" => Some(("Widget_AimCrosshair_C", "Image_23")),
        "W_Cursor_C" => Some(("W_Cursor_C", "Image_45")),
        _ => None,
    }
}

pub fn init(globals: &'static EngineGlobals) {
    let _ = GLOBALS.set(globals);
    HUD_HIDDEN_REQUESTED.store(false, Ordering::Release);
    IN_POST_TICK.store(false, Ordering::Release);
}

pub fn on_engine_tick(dt: f32) {
    let Some(g) = GLOBALS.get().copied() else { return };
    if !is_engine_ready(g) {
        return;
    }
    let safe_dt = world_state::sanitize_dt(dt, 0.25);
    let snap = world_state::snapshot();
    let modal_open = modal_stack::has_any_modal();
    let hidden = effective_hud_hidden(HUD_HIDDEN_REQUESTED.load(Ordering::Acquire), &snap, modal_open);
    let cfg = config_store::qol_snapshot().reticle_hud;
    let show = should_show_reticle(&cfg, &snap, modal_open, hidden);

    let (do_scan, do_fallback, any_collapsed_by_mod) = state_lock()
        .lock()
        .map(|mut s| {
            s.scan_accum_secs += safe_dt;
            s.fallback_accum_secs += safe_dt;
            let ds = s.scan_accum_secs >= RETICLE_SCAN_INTERVAL_SECS || s.last_zone != snap.location_id;
            if ds {
                s.scan_accum_secs = 0.0;
            }
            let df = s.fallback_accum_secs >= RETICLE_FALLBACK_APPLY_SECS;
            if df {
                s.fallback_accum_secs = 0.0;
            }
            (ds, df, s.crosshair_collapsed_by_mod || s.cursor_collapsed_by_mod)
        })
        .unwrap_or((false, false, false));

    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if do_scan {
            refresh_cached_widgets(g, &snap.location_id, true);
        } else {
            refresh_cached_widgets(g, &snap.location_id, false);
        }
        apply_hud_and_subtitle_scaling(g, &cfg, hidden);
        if do_fallback && (hidden || cfg.reticle_style != ReticleStyle::Vanilla || !show || any_collapsed_by_mod) {
            if let Some(world) = ue_ui::get_live_gworld(g) {
                let (crosshairs, cursors) = state_lock()
                    .lock()
                    .map(|s| (s.cached_crosshairs.clone(), s.cached_cursors.clone()))
                    .unwrap_or_default();
                for w in crosshairs {
                    if let Some(ch) = ue_ui::resolve_weak(g, w) {
                        apply_reticle_to_image(g, ch, "Widget_AimCrosshair_C", "Image_23", world, &cfg, show);
                    }
                }
                for w in cursors {
                    if let Some(cur) = ue_ui::resolve_weak(g, w) {
                        apply_reticle_to_image(g, cur, "W_Cursor_C", "Image_45", world, &cfg, show);
                    }
                }
            }
        }
    }));
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    if obj.is_null() || func.is_null() || IN_POST_TICK.load(Ordering::Acquire) {
        return false;
    }
    let Some(g) = GLOBALS.get().copied() else { return false };
    if !TICK_CACHE_READY.load(Ordering::Acquire) {
        cache_tick_fname(g);
    }
    let tick_id = TICK_FNAME_ID.load(Ordering::Relaxed);
    if tick_id == 0 {
        return false;
    }
    let fn_id = unsafe { (*(func as *const UObject)).name_private.comparison_index };
    if fn_id != tick_id {
        return false;
    }
    let Some((cls_name, img_prop)) = (unsafe { widget_image_prop_for_class(g, obj) }) else {
        return false;
    };
    if let Ok(mut s) = state_lock().lock() {
        if !s.logged_pe_tick_cls.iter().any(|c| c == cls_name) {
            s.logged_pe_tick_cls.push(cls_name.to_string());
            logger::info("HUD_RETICLE", &format!("process_event_tick cls={cls_name}"));
        }
    }

    IN_POST_TICK.store(true, Ordering::Release);
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        let _ = call_original_process_event(obj, func, parms);
        if let Some(world) = ue_ui::get_live_gworld(g) {
            let snap = world_state::snapshot();
            let modal_open = modal_stack::has_any_modal();
            let hidden = effective_hud_hidden(HUD_HIDDEN_REQUESTED.load(Ordering::Acquire), &snap, modal_open);
            let cfg = config_store::qol_snapshot().reticle_hud;
            let show = should_show_reticle(&cfg, &snap, modal_open, hidden);
            apply_reticle_to_image(g, obj as *mut UObject, cls_name, img_prop, world, &cfg, show);
        }
    }));
    IN_POST_TICK.store(false, Ordering::Release);
    true
}

pub fn shutdown() {
    HUD_HIDDEN_REQUESTED.store(false, Ordering::Release);
    if let Some(g) = GLOBALS.get().copied() {
        if is_engine_ready(g) {
            let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                let (saved_vis, ch_col, cur_col) = state_lock()
                    .lock()
                    .ok()
                    .map(|s| (s.saved_hud_vis, s.crosshair_collapsed_by_mod, s.cursor_collapsed_by_mod))
                    .unwrap_or((None, false, false));
                for hud in ue_ui::find_live_objects_by_class(g, "UI_PlayerHUD_C") {
                    let vis = saved_vis.unwrap_or(slate_visibility::SELF_HIT_TEST_INVISIBLE);
                    ue_ui::set_widget_visibility(g, hud, vis);
                }
                if ch_col {
                    for ch in ue_ui::find_live_objects_by_class(g, "Widget_AimCrosshair_C") {
                        if let Some(img) = ue_ui::read_obj_prop(g, ch, "Image_23") {
                            ue_ui::set_widget_visibility(g, img, slate_visibility::HIT_TEST_INVISIBLE);
                        }
                    }
                }
                if cur_col {
                    for cur in ue_ui::find_live_objects_by_class(g, "W_Cursor_C") {
                        if let Some(img) = ue_ui::read_obj_prop(g, cur, "Image_45") {
                            ue_ui::set_widget_visibility(g, img, slate_visibility::HIT_TEST_INVISIBLE);
                        }
                    }
                }
                if g.guobject_array != 0 {
                    let arr = &*(g.guobject_array as *const FUObjectArray);
                    let ptrs = state_lock()
                        .lock()
                        .map(|mut s| core::mem::take(&mut s.rooted_ptrs))
                        .unwrap_or_default();
                    for ptr in ptrs {
                        if ptr != 0 {
                            arr.remove_from_root(ptr as *mut UObject);
                        }
                    }
                }
            }));
        }
    }
    if let Ok(mut s) = state_lock().lock() {
        s.tex_cache.clear();
        s.rooted_ptrs.clear();
        s.last_hud_hidden_applied = None;
        s.saved_hud_vis = None;
        s.last_hud_scale_applied = None;
        s.last_sub_scale_applied = None;
        s.last_zone.clear();
        s.scan_accum_secs = 0.0;
        s.fallback_accum_secs = 0.0;
        s.cached_huds.clear();
        s.cached_subs.clear();
        s.cached_crosshairs.clear();
        s.cached_cursors.clear();
        s.crosshair_collapsed_by_mod = false;
        s.cursor_collapsed_by_mod = false;
        s.last_logged_apply = None;
        s.logged_pe_tick_cls.clear();
        s.logged_restore_cls.clear();
    }
}

pub fn toggle_hide_hud() -> bool {
    let prev = HUD_HIDDEN_REQUESTED.load(Ordering::Acquire);
    let next = !prev;
    HUD_HIDDEN_REQUESTED.store(next, Ordering::Release);
    next
}

pub fn is_hud_hidden() -> bool {
    HUD_HIDDEN_REQUESTED.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_auto_reveals_for_menus_modals_and_cutscenes() {
        let mut snap = world_state::WorldStateSnapshot {
            in_playable_world: true,
            ..Default::default()
        };
        assert!(effective_hud_hidden(true, &snap, false));
        assert!(!effective_hud_hidden(false, &snap, false));
        assert!(!effective_hud_hidden(true, &snap, true));

        snap.pause_menu_open = true;
        assert!(!effective_hud_hidden(true, &snap, false));
        snap.pause_menu_open = false;
        snap.cinematic_playing = true;
        assert!(!effective_hud_hidden(true, &snap, false));
        snap.cinematic_playing = false;
        snap.in_photo_mode = true;
        assert!(!effective_hud_hidden(true, &snap, false));
    }

    #[test]
    fn reticle_visibility_and_embedded_assets() {
        let snap = world_state::WorldStateSnapshot {
            in_playable_world: true,
            ..Default::default()
        };
        let mut cfg = ReticleHudConfig::default();
        assert!(should_show_reticle(&cfg, &snap, false, false));
        assert!(!should_show_reticle(&cfg, &snap, true, false));
        assert!(!should_show_reticle(&cfg, &snap, false, true));
        cfg.reticle_style = ReticleStyle::Hidden;
        assert!(!should_show_reticle(&cfg, &snap, false, false));

        for style in [
            ReticleStyle::RingOutline,
            ReticleStyle::DotHalo,
            ReticleStyle::CrosshairCozy,
            ReticleStyle::Diamond,
            ReticleStyle::StarPip,
            ReticleStyle::Bracket,
        ] {
            let id = style.asset_id().expect("asset id");
            assert!(reticle_png(id).is_some(), "missing reticle png for {id}");
        }
    }

    #[test]
    fn toggle_hide_hud_flips_state() {
        shutdown();
        assert!(!is_hud_hidden());
        assert!(toggle_hide_hud());
        assert!(is_hud_hidden());
        assert!(!toggle_hide_hud());
        assert!(!is_hud_hidden());
    }

    #[test]
    fn vanilla_reticle_pause_hide_and_resume_restores_per_widget() {
        let mut st = HudReticleState::default();
        let vis_ht = Some(slate_visibility::HIT_TEST_INVISIBLE);
        let vis_col = Some(slate_visibility::COLLAPSED);

        // Initial Vanilla gameplay: nothing collapsed, no visibility writes.
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, true, true, false, vis_ht),
            ReticleVisAction::None
        );
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Cursor, true, true, false, vis_ht),
            ReticleVisAction::None
        );

        // Pause / Hide HUD (!show): collapses both once, skips redundant writes while collapsed.
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, false, true, false, vis_ht),
            ReticleVisAction::Collapse
        );
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Cursor, false, true, false, vis_ht),
            ReticleVisAction::Collapse
        );
        assert!(st.crosshair_collapsed_by_mod && st.cursor_collapsed_by_mod);
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, false, true, false, vis_col),
            ReticleVisAction::None
        );
        assert!(st.crosshair_collapsed_by_mod && st.cursor_collapsed_by_mod);

        // Resume: restoring Crosshair must NOT prematurely clear Cursor's flag.
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, true, true, false, vis_col),
            ReticleVisAction::RestoreVanilla
        );
        assert!(!st.crosshair_collapsed_by_mod);
        assert!(st.cursor_collapsed_by_mod);

        // Hidden parent defers Cursor restore until parent is visible again.
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Cursor, true, true, true, vis_col),
            ReticleVisAction::None
        );
        assert!(st.cursor_collapsed_by_mod);
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Cursor, true, true, false, vis_col),
            ReticleVisAction::RestoreVanilla
        );
        assert!(!st.crosshair_collapsed_by_mod && !st.cursor_collapsed_by_mod);

        // Second resume tick is a no-op once flags are cleared.
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, true, true, false, vis_ht),
            ReticleVisAction::None
        );

        // Hidden -> Vanilla transition restores both widgets cleanly.
        let snap = world_state::WorldStateSnapshot {
            in_playable_world: true,
            ..Default::default()
        };
        let mut cfg = ReticleHudConfig {
            reticle_style: ReticleStyle::Hidden,
            ..Default::default()
        };
        let show_hidden = should_show_reticle(&cfg, &snap, false, false);
        assert!(!show_hidden);
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, show_hidden, false, false, vis_ht),
            ReticleVisAction::Collapse
        );
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Cursor, show_hidden, false, false, vis_ht),
            ReticleVisAction::Collapse
        );
        cfg.reticle_style = ReticleStyle::Vanilla;
        let show_vanilla = should_show_reticle(&cfg, &snap, false, false);
        assert!(show_vanilla);
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, show_vanilla, true, false, vis_col),
            ReticleVisAction::RestoreVanilla
        );
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Cursor, show_vanilla, true, false, vis_col),
            ReticleVisAction::RestoreVanilla
        );
        assert!(!st.crosshair_collapsed_by_mod && !st.cursor_collapsed_by_mod);

        // Non-vanilla resume clears flags too.
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, false, false, false, vis_ht),
            ReticleVisAction::Collapse
        );
        assert_eq!(
            apply_state_vis_transition(&mut st, ReticleSlot::Crosshair, true, false, false, vis_col),
            ReticleVisAction::None
        );
        assert!(!st.crosshair_collapsed_by_mod);
    }
}
