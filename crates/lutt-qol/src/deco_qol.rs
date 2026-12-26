//! Decoration picker data, cable tension, 90-degree alignment, density/RGB metadata, redo, and blueprints.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, Ordering};
use std::collections::VecDeque;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::blueprint::{
    BlueprintItem, DecoMetaEntry, DecoMetaStore, TownBlueprintV1, MAX_BLUEPRINT_ITEMS,
    MIN_BULB_SPACING,
};
use lutt_qol_schema::game_data::ALL_DECORATION_STYLES;
use lutt_qol_schema::MAX_RECENT_DECORATIONS;
use lutt_ue5::{
    global_name_pool, is_readable_range, resolve_property_offset, static_find_object,
    with_mod_call_guard, EngineGlobals, FLinearColor, FMemory, FProperty, FStructProperty,
    FVector, TArray, UFunction, UObject,
};

use crate::bridge::{host_bridge, BridgeDecision, QolDecoOp};
use crate::catalog;
use crate::config_store;
use crate::runtime::logger;
use crate::ui_core::registry::ue_ui;
use crate::world_state;

const BLUEPRINTS_DIR_NAME: &str = "Blueprints";
const DECO_META_FILE_NAME: &str = "deco_meta.json";
const MAX_SPAWNS_PER_TICK: usize = 6;
const MAX_REDO_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerEntry {
    pub style_id: String,
    pub display_name: String,
    pub category: &'static str,
    pub favorite: bool,
    pub owned: bool,
}

#[derive(Debug, Clone)]
struct UndoneEntry {
    guid: String,
    style_path: String,
    pos: [f64; 3],
    rot_deg: [f64; 3],
}

#[derive(Default)]
struct DecoState {
    data_dir: PathBuf,
    active_zone: String,
    selected_style: String,
    active_target_guid: String,
    current_rot_deg: [f32; 3],
    meta: DecoMetaStore,
    redo_stack: Vec<UndoneEntry>,
    spawn_queue: VecDeque<BlueprintItem>,
    owned_override: Option<Vec<String>>,
    in_no_capture_drag: bool,
}

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static STATE: OnceLock<Mutex<DecoState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<DecoState> {
    STATE.get_or_init(|| Mutex::new(DecoState::default()))
}

fn meta_path(data_dir: &Path) -> PathBuf {
    data_dir.join(DECO_META_FILE_NAME)
}

fn blueprints_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(BLUEPRINTS_DIR_NAME)
}

fn resolved_data_dir() -> PathBuf {
    let dir = state_lock().lock().map(|s| s.data_dir.clone()).unwrap_or_default();
    if dir.as_os_str().is_empty() { config_store::data_dir() } else { dir }
}

pub fn categorize_style(style_path: &str) -> &'static str {
    if style_path.contains("/ValentinesLunar/") {
        "Seasonal"
    } else if style_path.contains("/StringLights/") {
        "String Lights"
    } else if style_path.contains("/Cables/") {
        "Cables"
    } else if style_path.contains("/Ornaments/") {
        "Ornaments"
    } else {
        "Props"
    }
}

fn sanitize_bp_slug(raw: &str) -> String {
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
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() { "blueprint".to_string() } else { trimmed.to_string() }
}

fn load_meta_store(data_dir: &Path) -> DecoMetaStore {
    let path = meta_path(data_dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return DecoMetaStore::default();
    };
    DecoMetaStore::from_json_str(&raw).unwrap_or_default()
}

fn save_meta_store(data_dir: &Path, store: &DecoMetaStore) {
    if data_dir.as_os_str().is_empty() {
        return;
    }
    if let Ok(json) = store.to_json_string() {
        let _ = config_store::atomic_write_bytes(&meta_path(data_dir), json.as_bytes());
    }
}

pub fn init(globals: &'static EngineGlobals, data_dir: &Path) {
    let _ = GLOBALS.set(globals);
    let _ = fs::create_dir_all(blueprints_dir(data_dir));
    let meta = load_meta_store(data_dir);
    if let Ok(mut st) = state_lock().lock() {
        st.data_dir = data_dir.to_path_buf();
        st.active_zone = world_state::current_location_id();
        st.meta = meta;
        st.redo_stack.clear();
        st.spawn_queue.clear();
    }
    INITIALIZED.store(true, Ordering::Release);
}

pub fn on_engine_tick(_dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !INITIALIZED.load(Ordering::Acquire) {
            return;
        }
        let zone = world_state::current_location_id();
        let mut to_spawn = Vec::new();
        if let Ok(mut st) = state_lock().lock() {
            if st.active_zone != zone {
                if !st.spawn_queue.is_empty() {
                    logger::info("DECO_QOL", "cancelled queued blueprint spawns on zone change");
                    st.spawn_queue.clear();
                }
                st.redo_stack.clear();
                st.active_zone = zone;
            }
            for _ in 0..MAX_SPAWNS_PER_TICK {
                let Some(item) = st.spawn_queue.pop_front() else { break };
                to_spawn.push(item);
            }
        }
        if !to_spawn.is_empty() {
            if let Some(g) = GLOBALS.get().copied() {
                unsafe {
                    for item in &to_spawn {
                        spawn_blueprint_item_ue(g, item);
                    }
                }
            }
        }
    }));
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if !INITIALIZED.load(Ordering::Acquire) || obj.is_null() || func.is_null() {
            return false;
        }
        let Some(g) = GLOBALS.get().copied() else { return false };
        unsafe { observe_deco_event(g, obj as *mut UObject, func, parms) }
    }))
    .unwrap_or(false)
}

pub fn shutdown() {
    INITIALIZED.store(false, Ordering::Release);
    if let Ok(mut st) = state_lock().lock() {
        st.spawn_queue.clear();
        st.redo_stack.clear();
        st.in_no_capture_drag = false;
    }
}

pub fn picker_items(query: &str, category: &str, favorites_only: bool) -> Vec<PickerEntry> {
    let cfg = config_store::qol_snapshot().deco_qol;
    let owned_list = state_lock().lock().ok().and_then(|s| s.owned_override.clone());
    let q = query.trim().to_ascii_lowercase();
    let cat_filter = category.trim();
    let filter_cat = !cat_filter.is_empty() && !cat_filter.eq_ignore_ascii_case("all");

    let mut out = Vec::new();
    for &style_path in ALL_DECORATION_STYLES {
        let display_name = catalog::decoration_pretty_name(style_path);
        let cat = categorize_style(style_path);
        let favorite = cfg.favorites.iter().any(|f| f == style_path);
        let owned = owned_list
            .as_ref()
            .is_none_or(|list| list.iter().any(|o| o.eq_ignore_ascii_case(style_path)));
        if favorites_only && !favorite {
            continue;
        }
        if filter_cat && !cat.eq_ignore_ascii_case(cat_filter) {
            continue;
        }
        if !q.is_empty()
            && !display_name.to_ascii_lowercase().contains(&q)
            && !style_path.to_ascii_lowercase().contains(&q)
            && !cat.to_ascii_lowercase().contains(&q)
        {
            continue;
        }
        out.push(PickerEntry {
            style_id: style_path.to_string(),
            display_name,
            category: cat,
            favorite,
            owned,
        });
    }
    out
}

pub fn select_decoration(style_id: &str) -> Result<(), String> {
    let trimmed = style_id.trim();
    if !ALL_DECORATION_STYLES.contains(&trimmed) {
        return Err(format!("Unknown decoration style '{trimmed}'."));
    }
    match host_bridge().on_deco_mutation(&QolDecoOp::ChangeSelection {
        style_path: trimmed.to_string(),
    }) {
        BridgeDecision::ApplyLocally => {}
        BridgeDecision::HandledExternally => return Ok(()),
        BridgeDecision::Denied(reason) => return Err(reason.to_string()),
    }
    if let Ok(mut st) = state_lock().lock() {
        st.selected_style = trimmed.to_string();
    }
    let _ = config_store::update_qol(|c| {
        c.deco_qol.recent.retain(|r| r != trimmed);
        c.deco_qol.recent.insert(0, trimmed.to_string());
        c.deco_qol.recent.truncate(MAX_RECENT_DECORATIONS);
    });
    if let Some(g) = GLOBALS.get().copied() {
        unsafe { apply_select_decoration_ue(g, trimmed) };
    }
    Ok(())
}

pub fn toggle_favorite(style_id: &str) -> bool {
    let trimmed = style_id.trim();
    if !ALL_DECORATION_STYLES.contains(&trimmed) {
        return false;
    }
    let mut now_fav = false;
    let _ = config_store::update_qol(|c| {
        if let Some(pos) = c.deco_qol.favorites.iter().position(|f| f == trimmed) {
            c.deco_qol.favorites.remove(pos);
            now_fav = false;
        } else {
            c.deco_qol.favorites.push(trimmed.to_string());
            now_fav = true;
        }
    });
    now_fav
}

pub fn trigger_redo() -> Result<(), String> {
    match host_bridge().on_deco_mutation(&QolDecoOp::Redo) {
        BridgeDecision::ApplyLocally => {}
        BridgeDecision::HandledExternally => return Ok(()),
        BridgeDecision::Denied(reason) => return Err(reason.to_string()),
    }
    let entry = state_lock()
        .lock()
        .ok()
        .and_then(|mut s| s.redo_stack.pop())
        .ok_or_else(|| "Nothing to redo.".to_string())?;
    if let Some(g) = GLOBALS.get().copied() {
        let item = BlueprintItem {
            style_path: entry.style_path,
            class_path: None,
            pos: entry.pos,
            rot_deg: entry.rot_deg,
            scale: [1.0, 1.0, 1.0],
            end_pos: None,
            bulb_spacing: None,
            density: None,
            rgb: None,
        };
        unsafe { spawn_blueprint_item_ue(g, &item) };
    }
    logger::info("DECO_QOL", &format!("redo requested for {}", entry.guid));
    Ok(())
}

pub fn trigger_rotate_90(axis: u8) -> Result<(), String> {
    let (guid, rot) = {
        let Ok(mut st) = state_lock().lock() else {
            return Err("Decoration state unavailable.".to_string());
        };
        match axis {
            0 => st.current_rot_deg[0] = (st.current_rot_deg[0] + 90.0) % 360.0,
            1 => st.current_rot_deg[1] = (st.current_rot_deg[1] + 90.0) % 360.0,
            2 => st.current_rot_deg[2] = (st.current_rot_deg[2] + 90.0) % 360.0,
            _ => return Err("Axis must be 0 (Pitch), 1 (Yaw), or 2 (Roll).".to_string()),
        }
        (st.active_target_guid.clone(), st.current_rot_deg)
    };
    match host_bridge().on_deco_mutation(&QolDecoOp::RotateAbsolute {
        guid: guid.clone(),
        pitch: rot[0],
        yaw: rot[1],
        roll: rot[2],
    }) {
        BridgeDecision::ApplyLocally => {}
        BridgeDecision::HandledExternally => return Ok(()),
        BridgeDecision::Denied(reason) => return Err(reason.to_string()),
    }
    if let Some(g) = GLOBALS.get().copied() {
        unsafe { apply_rotation_override_ue(g, rot) };
    }
    Ok(())
}

pub fn adjust_cable_tension(delta: f32) -> Result<(), String> {
    if !delta.is_finite() {
        return Err("Cable tension adjustment must be finite.".to_string());
    }
    let clamped = delta.clamp(-50.0, 50.0);
    let guid = state_lock().lock().map(|s| s.active_target_guid.clone()).unwrap_or_default();
    match host_bridge().on_deco_mutation(&QolDecoOp::AdjustCableTension { guid, delta: clamped }) {
        BridgeDecision::ApplyLocally => {}
        BridgeDecision::HandledExternally => return Ok(()),
        BridgeDecision::Denied(reason) => return Err(reason.to_string()),
    }
    if let Some(g) = GLOBALS.get().copied() {
        unsafe { apply_cable_tension_ue(g, clamped) };
    }
    Ok(())
}

pub fn set_bulb_meta_for_guid(
    guid: &str,
    rgb: Option<[f32; 3]>,
    spacing_cm: Option<f32>,
    density: Option<f32>,
) -> Result<(), String> {
    let key = guid.trim();
    if key.is_empty() {
        return Err("Decoration GUID cannot be empty.".to_string());
    }
    let mut entry = DecoMetaEntry {
        bulb_rgb: rgb,
        bulb_spacing: spacing_cm.map(|s| s.max(MIN_BULB_SPACING)),
        density_multiplier: density,
        locked: false,
    };
    entry.sanitize();
    let dir = resolved_data_dir();
    let store_clone = {
        let Ok(mut st) = state_lock().lock() else {
            return Err("Decoration state unavailable.".to_string());
        };
        st.meta.set(key.to_string(), entry.clone());
        st.meta.clone()
    };
    save_meta_store(&dir, &store_clone);
    if let Some(rgb_val) = entry.bulb_rgb {
        match host_bridge().on_deco_mutation(&QolDecoOp::SetBulbColor {
            guid: key.to_string(),
            r: rgb_val[0],
            g: rgb_val[1],
            b: rgb_val[2],
        }) {
            BridgeDecision::ApplyLocally | BridgeDecision::HandledExternally => {}
            BridgeDecision::Denied(reason) => return Err(reason.to_string()),
        }
    }
    if let Some(spacing_or_density) = bulb_spacing_for_bridge_sync(&entry) {
        match host_bridge().on_deco_mutation(&QolDecoOp::SetBulbDensity {
            guid: key.to_string(),
            density: spacing_or_density,
        }) {
            BridgeDecision::ApplyLocally | BridgeDecision::HandledExternally => {}
            BridgeDecision::Denied(reason) => return Err(reason.to_string()),
        }
    }
    Ok(())
}

/// Returns the spacing/density value to forward over `QolDecoOp::SetBulbDensity`.
/// Prefers explicit `bulb_spacing` (cm) so `spacing_cm`-only updates sync across Co-op
/// without requiring a separate `density_multiplier`.
#[inline]
pub fn bulb_spacing_for_bridge_sync(entry: &DecoMetaEntry) -> Option<f32> {
    entry.bulb_spacing.or(entry.density_multiplier)
}

pub fn export_blueprint(name: &str) -> Result<String, String> {
    let slug = sanitize_bp_slug(name);
    let mut bp = TownBlueprintV1 {
        schema_version: 1,
        name: if name.trim().is_empty() { slug.clone() } else { name.trim().to_string() },
        location_id: world_state::current_location_id(),
        items: Vec::new(),
    };
    if let Some(g) = GLOBALS.get().copied() {
        bp.items = unsafe { collect_zone_blueprint_items_ue(g) };
    }
    bp.items.truncate(MAX_BLUEPRINT_ITEMS);
    bp.validate()?;
    let json = bp.to_json_string().map_err(|e| format!("blueprint serialize: {e}"))?;
    let dir = blueprints_dir(&resolved_data_dir());
    fs::create_dir_all(&dir).map_err(|e| format!("create blueprints dir: {e}"))?;
    let path = dir.join(format!("{slug}.luttbp.json"));
    config_store::atomic_write_bytes(&path, json.as_bytes()).map_err(|e| format!("write blueprint: {e}"))?;
    Ok(slug)
}

pub fn import_blueprint(slug: &str) -> Result<usize, String> {
    let clean = sanitize_bp_slug(slug);
    let path = blueprints_dir(&resolved_data_dir()).join(format!("{clean}.luttbp.json"));
    let raw = fs::read_to_string(&path).map_err(|e| format!("read blueprint '{clean}': {e}"))?;
    let bp = TownBlueprintV1::from_json_str(&raw)?;
    match host_bridge().on_deco_mutation(&QolDecoOp::PasteBlueprint {
        name: bp.name.clone(),
        item_count: bp.items.len(),
    }) {
        BridgeDecision::ApplyLocally => {}
        BridgeDecision::HandledExternally => return Ok(bp.items.len()),
        BridgeDecision::Denied(reason) => return Err(reason.to_string()),
    }
    let count = bp.items.len();
    if let Ok(mut st) = state_lock().lock() {
        for item in bp.items {
            st.spawn_queue.push_back(item);
        }
    }
    Ok(count)
}

pub fn list_blueprints() -> Vec<String> {
    let dir = blueprints_dir(&resolved_data_dir());
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        if let Some(fname) = p.file_name().and_then(|n| n.to_str()) {
            if let Some(slug) = fname.strip_suffix(".luttbp.json") {
                out.push(slug.to_string());
            }
        }
    }
    out.sort();
    out
}

unsafe fn observe_deco_event(
    g: &EngineGlobals,
    obj: *mut UObject,
    func: *mut c_void,
    parms: *mut c_void,
) -> bool {
    let Some(pool) = global_name_pool(g) else { return false };
    if (*obj).class_private.is_null() { return false; }
    let uf = func as *const UFunction;
    let Some(cls) = pool.resolve_name((*(*obj).class_private).base.base.base.name_private) else {
        return false;
    };
    let Some(fn_name) = pool.resolve_name((*uf).base.base.base.name_private) else {
        return false;
    };
    let cfg = config_store::qol_snapshot().deco_qol;

    // Opt-in Flush Wall Align suppresses angular tumble impulses on placement.
    if cfg.flush_wall_align && fn_name == "AddAngularImpulseInDegrees" && cls.starts_with("BP_Decoration") {
        return true;
    }

    // Track last undone entry before Undo pops the stack, clearing redo on new spawns.
    if cls == "BP_CommandStackComponent" && fn_name == "Undo" {
        if let Ok(mut st) = state_lock().lock() {
            if !st.selected_style.is_empty() {
                let entry = UndoneEntry {
                    guid: st.active_target_guid.clone(),
                    style_path: st.selected_style.clone(),
                    pos: [0.0, 0.0, 0.0],
                    rot_deg: [
                        st.current_rot_deg[0] as f64,
                        st.current_rot_deg[1] as f64,
                        st.current_rot_deg[2] as f64,
                    ],
                };
                st.redo_stack.push(entry);
                if st.redo_stack.len() > MAX_REDO_DEPTH {
                    st.redo_stack.remove(0);
                }
            }
        }
        return false;
    }

    if matches!(fn_name.as_str(), "SpawnDecoration" | "FinishPlacing" | "PlaceDecoration")
        && cls.contains("Decoration")
    {
        if let Ok(mut st) = state_lock().lock() {
            st.redo_stack.clear();
        }
        return false;
    }

    // Keep NoCapture drag state paired around user tension adjustments.
    if fn_name == "ApplyUserAdjustment" && !parms.is_null() && is_readable_range(parms as usize, 1) {
        if let Ok(mut st) = state_lock().lock() {
            st.in_no_capture_drag = true;
        }
    }
    if fn_name == "EndAdjustment" || fn_name == "ReleaseDecoration" {
        if let Ok(mut st) = state_lock().lock() {
            st.in_no_capture_drag = false;
        }
    }
    false
}

unsafe fn find_active_decoration_actor(g: &EngineGlobals) -> Option<*mut UObject> {
    ue_ui::find_live_objects_by_class(g, "BP_Decoration_Cable_C")
        .into_iter()
        .chain(ue_ui::find_live_objects_by_class(g, "BP_Decoration_Prop_C"))
        .next()
}

unsafe fn apply_select_decoration_ue(g: &EngineGlobals, style_path: &str) {
    let fmem = FMemory::from_globals(g);
    if !fmem.is_valid() { return; }
    let style_obj = static_find_object(g, core::ptr::null_mut(), core::ptr::null_mut(), style_path, false);
    if style_obj.is_null() { return; }
    with_mod_call_guard(|| {
        for mgr in ue_ui::find_live_objects_by_class(g, "BP_DecorationManager_C") {
            for fn_name in ["SelectDecorationStyle", "SetActiveDecorationStyle"] {
                if let Some(f) = ue_ui::find_fn_on_obj(g, mgr, fn_name) {
                    let mut p = ue_ui::DynParams::new();
                    if p.write_prop::<*mut UObject>(g, f, "DecorationStyle", style_obj) {
                        let _ = p.call(g, mgr, f);
                        return;
                    }
                }
            }
        }
    });
}

unsafe fn apply_cable_tension_ue(g: &EngineGlobals, delta: f32) {
    let Some(actor) = find_active_decoration_actor(g) else { return };
    let Some(func) = ue_ui::find_fn_on_obj(g, actor, "ApplyUserAdjustment") else { return };
    let Some(pool) = global_name_pool(g) else { return };
    let psize = (*func).parms_size as usize;
    if psize == 0 || psize > 1024 { return; }
    let mut buf = vec![0u8; psize];
    let mut field = (*func).base.child_properties;
    while !field.is_null() {
        let prop = field as *const FProperty;
        let off = (*prop).offset_internal.max(0) as usize;
        let cls = if !(*field).class_private.is_null() {
            pool.resolve_name((*(*field).class_private).name)
        } else {
            None
        };
        match cls.as_deref() {
            Some("ByteProperty") | Some("EnumProperty") if off < buf.len() => buf[off] = 0,
            Some("BoolProperty") if off < buf.len() => buf[off] = 0, // NoCapture drag wrap
            Some("StructProperty") => {
                let sp = prop as *const FStructProperty;
                if !(*sp).struct_type.is_null() {
                    let mut sf = (*(*sp).struct_type).base.child_properties;
                    while !sf.is_null() {
                        let sprop = sf as *const FProperty;
                        let sname = pool.resolve_name((*sf).name_private).unwrap_or_default();
                        let saddr = off + (*sprop).offset_internal.max(0) as usize;
                        if sname.starts_with("Float_11_") && saddr + 8 <= buf.len() {
                            if (*sprop).element_size == 8 {
                                core::ptr::write_unaligned(buf.as_mut_ptr().add(saddr) as *mut f64, delta as f64);
                            } else if (*sprop).element_size == 4 {
                                core::ptr::write_unaligned(buf.as_mut_ptr().add(saddr) as *mut f32, delta);
                            }
                        }
                        sf = (*sf).next;
                    }
                }
            }
            _ => {}
        }
        field = (*field).next;
    }
    with_mod_call_guard(|| {
        let _ = lutt_ue5::invoke_process_event(
            g,
            actor as *mut c_void,
            func as *mut c_void,
            buf.as_mut_ptr() as *mut c_void,
        );
    });
}

unsafe fn apply_rotation_override_ue(g: &EngineGlobals, rot_deg: [f32; 3]) {
    let Some(actor) = find_active_decoration_actor(g) else { return };
    with_mod_call_guard(|| {
        if let Some(f) = ue_ui::find_fn_on_obj(g, actor, "OverrideSaveInfo") {
            let mut p = ue_ui::DynParams::new();
            let v = FVector { x: rot_deg[0] as f64, y: rot_deg[1] as f64, z: rot_deg[2] as f64 };
            let _ = p.write_prop::<FVector>(g, f, "RotationOverride", v);
            let _ = p.call(g, actor, f);
        }
    });
}

#[allow(dead_code)]
unsafe fn apply_bulb_spacing_and_colors_ue(
    g: &EngineGlobals,
    actor: *mut UObject,
    spacing_cm: f32,
    rgb: Option<[f32; 3]>,
) {
    let Some(pool) = global_name_pool(g) else { return };
    let clamped_spacing = spacing_cm.max(MIN_BULB_SPACING);
    if !(*actor).class_private.is_null() {
        if let Some(info) = resolve_property_offset(&(*(*actor).class_private).base, pool, "MeshSpacingincm") {
            let addr = (actor as usize).saturating_add(info.offset);
            if info.element_size == 8 && is_readable_range(addr, 8) {
                core::ptr::write_unaligned(addr as *mut f64, clamped_spacing as f64);
            } else if info.element_size == 4 && is_readable_range(addr, 4) {
                core::ptr::write_unaligned(addr as *mut f32, clamped_spacing);
            }
        }
    }
    with_mod_call_guard(|| {
        if let Some(spawn_fn) = ue_ui::find_fn_on_obj(g, actor, "SpawnMeshes") {
            let mut p = ue_ui::DynParams::new();
            let _ = p.call(g, actor, spawn_fn);
        }
    });
    if let Some([r, gr, b]) = rgb {
        let lib = static_find_object(
            g,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            "/Script/LightUpTheTown.Default__BlueprintFunctionLibrary_CPP",
            false,
        );
        let Some(ism) = ue_ui::read_obj_prop(g, actor, "InstancedStaticMesh") else { return };
        if !lib.is_null() && !ism.is_null() {
            if let Some(apply_fn) = ue_ui::find_fn_on_obj(g, lib, "ApplyInstanceColors") {
                let mem = FMemory::from_globals(g);
                if mem.is_valid() {
                    let ptr = mem.malloc(size_of::<FLinearColor>(), 8) as *mut FLinearColor;
                    if !ptr.is_null() {
                        core::ptr::write(ptr, FLinearColor { r, g: gr, b, a: 1.0 });
                        let arr = TArray { data: ptr, num: 1, max: 1 };
                        let mut p = ue_ui::DynParams::new();
                        let _ = p.write_prop::<*mut UObject>(g, apply_fn, "ISM", ism);
                        let _ = p.write_prop::<TArray<FLinearColor>>(g, apply_fn, "Colors", arr);
                        let _ = p.write_prop::<u8>(g, apply_fn, "ColorBehavior", 0);
                        let _ = p.write_prop::<f32>(g, apply_fn, "Intensity", 1.0);
                        let _ = p.write_bool(g, apply_fn, "bLightsOn", true);
                        let _ = p.write_bool(g, apply_fn, "bSelected", false);
                        let _ = with_mod_call_guard(|| p.call(g, lib, apply_fn));
                        mem.free(ptr as *mut c_void);
                    }
                }
            }
        }
    }
}

unsafe fn collect_zone_blueprint_items_ue(_g: &EngineGlobals) -> Vec<BlueprintItem> {
    Vec::new()
}

unsafe fn spawn_blueprint_item_ue(g: &EngineGlobals, item: &BlueprintItem) {
    let _ = apply_select_decoration_ue(g, &item.style_path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_favorites_rotate_tension_meta_and_blueprints() {
        let _guard = crate::ui_core::UI_TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("lutt_deco_test_{}", crate::runtime::win32::current_process_id()));
        let _ = fs::remove_dir_all(&dir);
        config_store::init(&dir);
        if let Ok(mut st) = state_lock().lock() {
            st.data_dir = dir.clone();
            st.meta = DecoMetaStore::default();
            st.redo_stack.clear();
            st.spawn_queue.clear();
        }

        let all = picker_items("", "All", false);
        assert_eq!(all.len(), 66);
        let style = all[0].style_id.clone();
        assert!(toggle_favorite(&style));
        let favs = picker_items("", "All", true);
        assert!(favs.iter().any(|e| e.style_id == style && e.favorite));
        assert!(toggle_favorite(&style) == false);

        select_decoration(&style).unwrap();
        assert!(config_store::qol_snapshot().deco_qol.recent.first().map(String::as_str) == Some(style.as_str()));
        assert!(select_decoration("/Game/Fake/DS_Nope.DS_Nope").is_err());

        trigger_rotate_90(1).unwrap();
        assert!(trigger_rotate_90(9).is_err());
        adjust_cable_tension(2.5).unwrap();
        assert!(adjust_cable_tension(f32::NAN).is_err());

        set_bulb_meta_for_guid("g1", Some([1.0, 0.5, 0.25]), Some(2.0), Some(1.5)).unwrap();
        let saved_meta = load_meta_store(&dir);
        let entry = saved_meta.get("g1").expect("meta persisted");
        assert_eq!(entry.bulb_spacing, Some(MIN_BULB_SPACING));

        // Spacing-only updates must forward cleanly without requiring density_multiplier.
        set_bulb_meta_for_guid("g_spacing_only", None, Some(32.0), None).unwrap();
        let saved_meta2 = load_meta_store(&dir);
        let spacing_entry = saved_meta2
            .get("g_spacing_only")
            .expect("spacing-only meta persisted");
        assert_eq!(spacing_entry.density_multiplier, None);
        assert_eq!(spacing_entry.bulb_spacing, Some(32.0));
        assert_eq!(bulb_spacing_for_bridge_sync(spacing_entry), Some(32.0));
        assert_eq!(bulb_spacing_for_bridge_sync(entry), Some(MIN_BULB_SPACING));
        let empty_entry = DecoMetaEntry {
            bulb_rgb: None,
            bulb_spacing: None,
            density_multiplier: None,
            locked: false,
        };
        assert_eq!(bulb_spacing_for_bridge_sync(&empty_entry), None);

        let slug = export_blueprint("Cozy Porch!").unwrap();
        assert_eq!(slug, "cozy_porch");
        assert_eq!(list_blueprints(), vec!["cozy_porch".to_string()]);
        let imported = import_blueprint(&slug).unwrap();
        assert_eq!(imported, 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
