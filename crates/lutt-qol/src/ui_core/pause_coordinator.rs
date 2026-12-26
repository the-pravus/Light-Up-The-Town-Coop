//! Deterministic pause-menu button ordering across standalone and hosted editions.
//!
//! Replaces hard dependencies on edition-specific button injection flags so the
//! `"community patch"` and `"controls"` buttons mount cleanly in any edition and
//! tighten vertical spacing on compact viewports (such as `1280x800`).

use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::collections::{BTreeSet, HashSet};
use std::sync::{Mutex, OnceLock};

use crate::bridge::host_bridge;
use crate::runtime::logger;

pub const DEFAULT_PAUSE_SLOT_PADDING_PX: f32 = 4.0;
pub const COMPACT_PAUSE_SLOT_PADDING_PX: f32 = 2.0;
pub const COMPACT_VIEWPORT_HEIGHT_THRESHOLD: i32 = 800;
pub const COMPACT_CHILD_COUNT_THRESHOLD: usize = 9;
pub const UNIFORM_PAUSE_FONT_PT: f32 = 19.0;
/// `EStretch::ScaleToFit = 2` in UE 5.4.4.
pub const STRETCH_SCALE_TO_FIT: u8 = 2;
/// `EStretchDirection::DownOnly = 1` in UE 5.4.4.
pub const STRETCH_DIR_DOWN_ONLY: u8 = 1;
pub const COMPACT_SIBLING_VERTICAL_PAD_PX: f32 = 1.5;
pub const MAX_BUTTON_INTERNAL_VERTICAL_PAD_PX: f32 = 3.0;
pub const OUTER_HEIGHT_MIN_EXPAND_PX: f64 = 400.0;
pub const OUTER_HEIGHT_MAX_EXPAND_TRIGGER_PX: f64 = 840.0;
pub const OUTER_HEIGHT_EXPAND_FACTOR: f64 = 1.15;
pub const OUTER_HEIGHT_CAP_PX: f64 = 880.0;
pub const OUTER_STRETCH_MIN_MARGIN_PX: f32 = 60.0;
pub const OUTER_STRETCH_MAX_TRIM_PX: f32 = 35.0;
pub const OUTER_STRETCH_FLOOR_MARGIN_PX: f32 = 50.0;
/// `ESlateSizeRule::Automatic = 0`, `ESlateSizeRule::Fill = 1` in UE 5.4.4.
pub const SLATE_SIZE_RULE_AUTOMATIC: u8 = 0;
pub const SLATE_SIZE_RULE_FILL: u8 = 1;

/// UE 5.4.4 `FSlateChildSize` (`sizeof = 8`: `float Value` + `TEnumAsByte<ESlateSizeRule> SizeRule`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FSlateChildSize {
    pub value: f32,
    pub size_rule: u8,
    pub _pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<FSlateChildSize>() == 8);

impl FSlateChildSize {
    pub const fn fill(value: f32) -> Self {
        Self {
            value,
            size_rule: SLATE_SIZE_RULE_FILL,
            _pad: [0; 3],
        }
    }
}

/// Computes the `UVerticalBoxSlot::Size` for an injected `Widget_Pause_C` button.
///
/// Using `Fill(1.0)` (rather than UE's default `Automatic` size on `VerticalBox::AddChild`)
/// prevents 3 injected buttons from claiming full desired height and crushing the 8 stock
/// buttons below the minimum height required to display their labels at `1280x800`.
pub fn recommended_pause_slot_size(ref_size: Option<FSlateChildSize>) -> FSlateChildSize {
    match ref_size {
        Some(sz) if sz.size_rule == SLATE_SIZE_RULE_FILL && sz.value.is_finite() && sz.value > 0.0 => {
            sz
        }
        _ => FSlateChildSize::fill(1.0),
    }
}

/// Configures an injected `Widget_Pause_C` button's `UVerticalBoxSlot` with balanced `Fill`
/// sizing, sibling alignment, and compact vertical padding so stock labels are never crushed.
///
/// Returns `(applied_size, ref_size_opt, slot_pad_top)` for diagnostics.
///
/// # Safety
/// Must be called on the UE game thread with valid live `UObject` pointers.
pub unsafe fn configure_pause_button_slot(
    g: &lutt_ue5::EngineGlobals,
    ref_btn: *mut lutt_ue5::UObject,
    slot: *mut lutt_ue5::UObject,
    viewport_height: i32,
) -> (FSlateChildSize, Option<FSlateChildSize>, f32) {
    use crate::ui_core::registry::ue_ui;

    let slot_pad = recommended_pause_slot_padding(viewport_height);
    let ref_slot = ue_ui::read_obj_prop(g, ref_btn, "Slot");
    let ref_size = ref_slot.and_then(|rs| {
        let pool = lutt_ue5::global_name_pool(g)?;
        if (*rs).class_private.is_null() {
            return None;
        }
        let info = lutt_ue5::resolve_property_offset(&(*(*rs).class_private).base, pool, "Size")?;
        if info.element_size as usize != core::mem::size_of::<FSlateChildSize>() {
            return None;
        }
        let addr = (rs as usize).saturating_add(info.offset);
        if !lutt_ue5::is_readable_range(addr, core::mem::size_of::<FSlateChildSize>()) {
            return None;
        }
        Some(core::ptr::read_unaligned(addr as *const FSlateChildSize))
    });
    let target_size = recommended_pause_slot_size(ref_size);

    if let Some(set_size) = ue_ui::find_fn_on_obj(g, slot, "SetSize") {
        let mut p = ue_ui::DynParams::new();
        if p.write_prop(g, set_size, "InSize", target_size) {
            let _ = p.call(g, slot, set_size);
        }
    }

    if let Some(rs) = ref_slot {
        if let Some(pool) = lutt_ue5::global_name_pool(g) {
            if !(*rs).class_private.is_null() {
                let cls = &(*(*rs).class_private).base;
                for (prop_nm, fn_nm, param_nm) in [
                    ("HorizontalAlignment", "SetHorizontalAlignment", "InHorizontalAlignment"),
                    ("VerticalAlignment", "SetVerticalAlignment", "InVerticalAlignment"),
                ] {
                    if let Some(info) = lutt_ue5::resolve_property_offset(cls, pool, prop_nm) {
                        let addr = (rs as usize).saturating_add(info.offset);
                        if info.element_size == 1 && lutt_ue5::is_readable_range(addr, 1) {
                            let val = *(addr as *const u8);
                            if let Some(setter) = ue_ui::find_fn_on_obj(g, slot, fn_nm) {
                                let mut p = ue_ui::DynParams::new();
                                if p.write_prop(g, setter, param_nm, val) {
                                    let _ = p.call(g, slot, setter);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(set_pad) = ue_ui::find_fn_on_obj(g, slot, "SetPadding") {
        let mut p = ue_ui::DynParams::new();
        let pad = lutt_ue5::types::FMargin {
            left: 0.0,
            top: slot_pad,
            right: 0.0,
            bottom: 0.0,
        };
        if p.write_prop(g, set_pad, "InPadding", pad) {
            let _ = p.call(g, slot, set_pad);
        }
    }

    (target_size, ref_size, slot_pad)
}

/// Returns `true` when pause slots, button padding, and label scaling should normalize.
/// Triggers whenever `child_count >= 9` (regardless of `viewport_height`) or `viewport_height <= 800`.
pub fn should_compact_pause_layout(child_count: usize, viewport_height: i32) -> bool {
    child_count >= COMPACT_CHILD_COUNT_THRESHOLD
        || (viewport_height > 0 && viewport_height <= COMPACT_VIEWPORT_HEIGHT_THRESHOLD)
}

/// Normalizes any pause button label point size to `UNIFORM_PAUSE_FONT_PT` so short and long
/// labels share the same baseline before `UScaleBox` (`DownOnly`) guards overflow.
pub fn recommended_uniform_pause_font_pt(orig_size: f32) -> f32 {
    if orig_size.is_finite() && orig_size > 0.0 {
        orig_size.clamp(UNIFORM_PAUSE_FONT_PT, UNIFORM_PAUSE_FONT_PT)
    } else {
        UNIFORM_PAUSE_FONT_PT
    }
}

/// Clamps finite `FMargin` vertical fields (`top`, `bottom`) to `<= max_v`, preserving
/// `left`, `right`, and values already at or below `max_v`. Returns `(clamped, changed)`.
pub fn clamp_margin_vertical(
    m: lutt_ue5::types::FMargin,
    max_v: f32,
) -> (lutt_ue5::types::FMargin, bool) {
    let mut out = m;
    let mut changed = false;
    if out.top.is_finite() && out.top > max_v {
        out.top = max_v;
        changed = true;
    }
    if out.bottom.is_finite() && out.bottom > max_v {
        out.bottom = max_v;
        changed = true;
    }
    (out, changed)
}

/// Computes an expanded outer container height for fixed 8-row `Widget_Pause_C` cards
/// (`400..=840px` expanded by `1.15x`, capped at `880px`).
pub fn compute_expanded_outer_height(cur_h: f64) -> Option<f64> {
    if cur_h.is_finite() && (OUTER_HEIGHT_MIN_EXPAND_PX..=OUTER_HEIGHT_MAX_EXPAND_TRIGGER_PX).contains(&cur_h) {
        let next = (cur_h * OUTER_HEIGHT_EXPAND_FACTOR).min(OUTER_HEIGHT_CAP_PX);
        (next > cur_h).then_some(next)
    } else {
        None
    }
}

/// Computes `(new_pos_y, new_size_y)` for a fixed-height `UCanvasPanelSlot`, keeping the
/// card vertically centered relative to its `alignment_y` (`-delta/2` when `alignment_y == 0.0`).
pub fn compute_expanded_canvas_fixed_y(
    pos_y: f64,
    size_y: f64,
    alignment_y: f64,
) -> Option<(f64, f64)> {
    if !pos_y.is_finite() {
        return None;
    }
    let new_h = compute_expanded_outer_height(size_y)?;
    let delta = new_h - size_y;
    let align = if alignment_y.is_finite() {
        alignment_y.clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some((pos_y + delta * (align - 0.5), new_h))
}

/// Gently relaxes vertically stretched `UCanvasPanelSlot` margins (`top`/`bottom >= 60.0`)
/// by up to `35.0px` each while keeping at least `50.0px` top and bottom margin.
pub fn compute_relaxed_canvas_stretched_margins(
    m: lutt_ue5::types::FMargin,
) -> Option<lutt_ue5::types::FMargin> {
    if !m.top.is_finite()
        || !m.bottom.is_finite()
        || m.top < OUTER_STRETCH_MIN_MARGIN_PX
        || m.bottom < OUTER_STRETCH_MIN_MARGIN_PX
    {
        return None;
    }
    let new_top = (m.top - OUTER_STRETCH_MAX_TRIM_PX).max(OUTER_STRETCH_FLOOR_MARGIN_PX);
    let new_bottom = (m.bottom - OUTER_STRETCH_MAX_TRIM_PX).max(OUTER_STRETCH_FLOOR_MARGIN_PX);
    if new_top < m.top || new_bottom < m.bottom {
        Some(lutt_ue5::types::FMargin {
            left: m.left,
            top: new_top,
            right: m.right,
            bottom: new_bottom,
        })
    } else {
        None
    }
}

/// Returns `true` if compaction should run for `(pause_widget_ptr, parent_panel_ptr, child_count)`.
pub fn should_run_compaction(
    pause_widget_ptr: usize,
    parent_panel_ptr: usize,
    child_count: usize,
) -> bool {
    if parent_panel_ptr == 0 || child_count == 0 {
        return false;
    }
    let Ok(st) = state_lock().lock() else { return false };
    !(st.last_compacted_pause_ptr == pause_widget_ptr
        && st.last_compacted_panel_ptr == parent_panel_ptr
        && st.last_compacted_child_count == child_count)
}

pub fn mark_compacted(pause_widget_ptr: usize, parent_panel_ptr: usize, child_count: usize) {
    if let Ok(mut st) = state_lock().lock() {
        st.last_compacted_pause_ptr = pause_widget_ptr;
        st.last_compacted_panel_ptr = parent_panel_ptr;
        st.last_compacted_child_count = child_count;
    }
}

/// Claims a one-time height expansion for `container_ptr` inside `pause_widget_ptr`.
/// Returns `true` only on the first claim for that pair.
pub fn claim_container_scale(pause_widget_ptr: usize, container_ptr: usize) -> bool {
    if pause_widget_ptr == 0 || container_ptr == 0 {
        return false;
    }
    let Ok(mut st) = state_lock().lock() else { return false };
    st.scaled_containers.insert((pause_widget_ptr, container_ptr))
}

unsafe fn call_synchronize_properties(g: &lutt_ue5::EngineGlobals, widget: *mut lutt_ue5::UObject) {
    use crate::ui_core::registry::ue_ui;
    if let Some(sync_fn) = ue_ui::find_fn_on_obj(g, widget, "SynchronizeProperties") {
        if (*sync_fn).parms_size == 0 {
            let mut p = ue_ui::DynParams::new();
            let _ = p.call(g, widget, sync_fn);
        }
    }
}

unsafe fn read_margin_prop(
    pool: &lutt_ue5::FNamePool,
    obj: *mut lutt_ue5::UObject,
    prop_name: &str,
) -> Option<lutt_ue5::types::FMargin> {
    use lutt_ue5::types::FMargin;
    if obj.is_null() || (*obj).class_private.is_null() {
        return None;
    }
    let info = lutt_ue5::resolve_property_offset(&(*(*obj).class_private).base, pool, prop_name)?;
    if info.element_size as usize != core::mem::size_of::<FMargin>() {
        return None;
    }
    let addr = (obj as usize).saturating_add(info.offset);
    if !lutt_ue5::is_readable_range(addr, core::mem::size_of::<FMargin>()) {
        return None;
    }
    Some(core::ptr::read_unaligned(addr as *const FMargin))
}

unsafe fn call_set_margin_fn(
    g: &lutt_ue5::EngineGlobals,
    pool: &lutt_ue5::FNamePool,
    obj: *mut lutt_ue5::UObject,
    fn_name: &str,
    preferred_params: &[&str],
    margin: lutt_ue5::types::FMargin,
) -> bool {
    use crate::ui_core::registry::ue_ui;
    use lutt_ue5::types::FMargin;
    let Some(func) = ue_ui::find_fn_on_obj(g, obj, fn_name) else {
        return false;
    };
    let mut param_name: Option<String> = None;
    for nm in preferred_params {
        if let Some(info) = lutt_ue5::resolve_property_offset(&(*func).base, pool, nm) {
            if info.element_size as usize == core::mem::size_of::<FMargin>() {
                param_name = Some((*nm).to_string());
                break;
            }
        }
    }
    let Some(pnm) = param_name else {
        return false;
    };
    let mut p = ue_ui::DynParams::new();
    p.write_prop(g, func, &pnm, margin) && p.call(g, obj, func).is_ok()
}

unsafe fn call_set_enum_fn(
    g: &lutt_ue5::EngineGlobals,
    pool: &lutt_ue5::FNamePool,
    obj: *mut lutt_ue5::UObject,
    fn_name: &str,
    preferred_params: &[&str],
    value: u8,
) -> bool {
    use crate::ui_core::registry::ue_ui;
    let Some(func) = ue_ui::find_fn_on_obj(g, obj, fn_name) else {
        return false;
    };
    let mut param_info = None;
    for nm in preferred_params {
        if let Some(info) = lutt_ue5::resolve_property_offset(&(*func).base, pool, nm) {
            if info.element_size == 1 || info.element_size == 4 {
                param_info = Some(info);
                break;
            }
        }
    }
    let Some(info) = param_info else {
        return false;
    };
    let mut p = ue_ui::DynParams::new();
    let wrote = match info.element_size {
        1 => p.write_prop::<u8>(g, func, preferred_params.iter().find(|nm| lutt_ue5::resolve_property_offset(&(*func).base, pool, nm).map(|x| x.offset) == Some(info.offset)).copied().unwrap_or(""), value),
        4 => p.write_prop::<u32>(g, func, preferred_params.iter().find(|nm| lutt_ue5::resolve_property_offset(&(*func).base, pool, nm).map(|x| x.offset) == Some(info.offset)).copied().unwrap_or(""), value as u32),
        _ => false,
    };
    wrote && p.call(g, obj, func).is_ok()
}

unsafe fn call_set_font_fn(
    g: &lutt_ue5::EngineGlobals,
    pool: &lutt_ue5::FNamePool,
    obj: *mut lutt_ue5::UObject,
    info: lutt_ue5::types::FSlateFontInfo,
) -> bool {
    use crate::ui_core::registry::ue_ui;
    use lutt_ue5::types::FSlateFontInfo;
    let Some(func) = ue_ui::find_fn_on_obj(g, obj, "SetFont") else {
        return false;
    };
    let mut param_name: Option<&str> = None;
    for nm in ["InFontInfo", "FontInfo", "Font"] {
        if let Some(pinfo) = lutt_ue5::resolve_property_offset(&(*func).base, pool, nm) {
            if pinfo.element_size as usize == core::mem::size_of::<FSlateFontInfo>() {
                param_name = Some(nm);
                break;
            }
        }
    }
    let Some(pnm) = param_name else {
        return false;
    };
    let mut p = ue_ui::DynParams::new();
    p.write_prop(g, func, pnm, info) && p.call(g, obj, func).is_ok()
}

unsafe fn collect_button_widgets(
    g: &lutt_ue5::EngineGlobals,
    pool: &lutt_ue5::FNamePool,
    btn_root: *mut lutt_ue5::UObject,
) -> Vec<(*mut lutt_ue5::UObject, String)> {
    use crate::ui_core::registry::ue_ui;
    use lutt_ue5::{is_readable_range, resolve_property_offset, TArray, UObject};

    let mut out = Vec::new();
    let mut visited = HashSet::<usize>::new();
    let mut stack: Vec<(*mut UObject, usize)> = vec![(btn_root, 0)];

    let seed_widget_tree = |wt: *mut UObject, stack: &mut Vec<(*mut UObject, usize)>, depth: usize| {
        if wt.is_null() || (*wt).class_private.is_null() || !is_readable_range(wt as usize, core::mem::size_of::<UObject>()) {
            return;
        }
        if let Some(root) = ue_ui::read_obj_prop(g, wt, "RootWidget") {
            if ue_ui::is_plausible_user_ptr(root as usize) {
                stack.push((root, depth));
            }
        }
        if let Some(info) = resolve_property_offset(&(*(*wt).class_private).base, pool, "AllWidgets") {
            let addr = (wt as usize).saturating_add(info.offset);
            if is_readable_range(addr, core::mem::size_of::<TArray<*mut UObject>>()) {
                let arr = &*(addr as *const TArray<*mut UObject>);
                let n = (arr.num.max(0) as usize).min(128);
                if !arr.data.is_null()
                    && n > 0
                    && is_readable_range(arr.data as usize, n * core::mem::size_of::<usize>())
                {
                    for i in 0..n {
                        let ch = *arr.data.add(i);
                        if ue_ui::is_plausible_user_ptr(ch as usize) {
                            stack.push((ch, depth));
                        }
                    }
                }
            }
        }
    };

    while let Some((w, depth)) = stack.pop() {
        if depth > 16 || visited.len() >= 192 {
            continue;
        }
        if !ue_ui::is_plausible_user_ptr(w as usize)
            || !visited.insert(w as usize)
            || !is_readable_range(w as usize, core::mem::size_of::<UObject>())
            || (*w).class_private.is_null()
        {
            continue;
        }
        let cls_name = pool
            .resolve_name((*(*w).class_private).base.base.base.name_private)
            .unwrap_or_default();
        out.push((w, cls_name));

        if let Some(tw) = ue_ui::read_obj_prop(g, w, "TextWidget") {
            if ue_ui::is_plausible_user_ptr(tw as usize) {
                stack.push((tw, depth + 1));
            }
        }
        if let Some(wt) = ue_ui::read_obj_prop(g, w, "WidgetTree") {
            seed_widget_tree(wt, &mut stack, depth + 1);
        }
        if let (Some(cnt_fn), Some(at_fn)) = (
            ue_ui::find_fn_on_obj(g, w, "GetChildrenCount"),
            ue_ui::find_fn_on_obj(g, w, "GetChildAt"),
        ) {
            let mut cp = ue_ui::DynParams::new();
            if cp.call(g, w, cnt_fn).is_ok() {
                let cnt = cp.read_prop::<i32>(g, cnt_fn, "ReturnValue").unwrap_or(0).clamp(0, 64);
                for idx in (0..cnt).rev() {
                    let mut ap = ue_ui::DynParams::new();
                    ap.write_prop::<i32>(g, at_fn, "Index", idx);
                    if ap.call(g, w, at_fn).is_ok() {
                        if let Some(ch) = ap.read_prop::<*mut UObject>(g, at_fn, "ReturnValue") {
                            if ue_ui::is_plausible_user_ptr(ch as usize) {
                                stack.push((ch, depth + 1));
                            }
                        }
                    }
                }
            }
        } else if let Some(get_c) = ue_ui::find_fn_on_obj(g, w, "GetContent") {
            let mut gp = ue_ui::DynParams::new();
            if gp.call(g, w, get_c).is_ok() {
                if let Some(ch) = gp.read_prop::<*mut UObject>(g, get_c, "ReturnValue") {
                    if ue_ui::is_plausible_user_ptr(ch as usize) {
                        stack.push((ch, depth + 1));
                    }
                }
            }
        }
    }

    out
}

unsafe fn normalize_button_uniform_text_scale(
    g: &lutt_ue5::EngineGlobals,
    pool: &lutt_ue5::FNamePool,
    widgets: &[(*mut lutt_ue5::UObject, String)],
    orig_pts: &mut Vec<f32>,
) -> (usize, usize) {
    use crate::ui_core::registry::ue_ui;
    use lutt_ue5::types::FSlateFontInfo;
    use lutt_ue5::{is_readable_range, resolve_property_offset, TSharedPtr};

    let mut scaleboxes = 0usize;
    let mut texts = 0usize;
    let mut seen_texts = HashSet::<usize>::new();

    for (w, cls_name) in widgets {
        let w = *w;
        if cls_name == "ScaleBox" {
            let s_ok = call_set_enum_fn(
                g,
                pool,
                w,
                "SetStretch",
                &["InStretch", "Stretch"],
                STRETCH_SCALE_TO_FIT,
            );
            let d_ok = call_set_enum_fn(
                g,
                pool,
                w,
                "SetStretchDirection",
                &["InStretchDirection", "StretchDirection"],
                STRETCH_DIR_DOWN_ONLY,
            );
            if s_ok || d_ok {
                call_synchronize_properties(g, w);
                scaleboxes += 1;
            }
        }

        let mut text_targets = Vec::new();
        if cls_name.contains("TextBlock") {
            text_targets.push(w);
        }
        if let Some(tw) = ue_ui::read_obj_prop(g, w, "TextWidget") {
            if ue_ui::is_plausible_user_ptr(tw as usize)
                && is_readable_range(tw as usize, core::mem::size_of::<lutt_ue5::UObject>())
                && !(*tw).class_private.is_null()
            {
                text_targets.push(tw);
            }
        }

        for tw in text_targets {
            if !seen_texts.insert(tw as usize) {
                continue;
            }
            let Some(fprop) = resolve_property_offset(&(*(*tw).class_private).base, pool, "Font") else {
                continue;
            };
            if fprop.element_size as usize != core::mem::size_of::<FSlateFontInfo>() {
                continue;
            }
            let faddr = (tw as usize).saturating_add(fprop.offset);
            if !is_readable_range(faddr, core::mem::size_of::<FSlateFontInfo>()) {
                continue;
            }
            let mut info = core::ptr::read_unaligned(faddr as *const FSlateFontInfo);
            let orig_sz = info.size;
            if orig_pts.len() < 24 {
                orig_pts.push(orig_sz);
            }
            // Clear borrowed TSharedPtr before passing FSlateFontInfo by value to ProcessEvent.
            info.composite_font = TSharedPtr::default();
            if info.font_object.is_null() {
                info.font_object = ue_ui::resolve_lutt_font(g, true);
            }
            if info.font_object.is_null() {
                continue;
            }
            info.size = recommended_uniform_pause_font_pt(orig_sz);
            if call_set_font_fn(g, pool, tw, info) {
                call_synchronize_properties(g, tw);
                texts += 1;
            }
        }
    }

    (scaleboxes, texts)
}

unsafe fn clamp_button_widget_style(
    g: &lutt_ue5::EngineGlobals,
    pool: &lutt_ue5::FNamePool,
    w: *mut lutt_ue5::UObject,
    max_v: f32,
) -> bool {
    use crate::ui_core::registry::ue_ui;
    use lutt_ue5::types::FMargin;
    use lutt_ue5::{
        find_property, invoke_process_event, is_readable_range, resolve_property_offset,
        FFieldClass, FStructProperty, UScriptStruct,
    };
    if w.is_null() || (*w).class_private.is_null() {
        return false;
    }
    let Some(prop_ptr) = find_property(&(*(*w).class_private).base, pool, "WidgetStyle") else {
        return false;
    };
    if !is_readable_range(prop_ptr as usize, core::mem::size_of::<FStructProperty>()) {
        return false;
    }
    let prop = &*prop_ptr;
    let mut is_struct = false;
    let mut pcls_ptr = prop.base.class_private;
    for _ in 0..4 {
        if pcls_ptr.is_null() || !is_readable_range(pcls_ptr as usize, core::mem::size_of::<FFieldClass>()) {
            break;
        }
        let pcls = &*pcls_ptr;
        if pool.resolve_name(pcls.name).as_deref() == Some("StructProperty") {
            is_struct = true;
            break;
        }
        pcls_ptr = pcls.super_class;
    }
    if !is_struct {
        return false;
    }
    let struct_prop = &*(prop_ptr as *const FStructProperty);
    let script_struct = struct_prop.struct_type;
    if script_struct.is_null() || !is_readable_range(script_struct as usize, core::mem::size_of::<UScriptStruct>()) {
        return false;
    }
    let style_size = prop.element_size.max(0) as usize;
    let style_off = prop.offset_internal.max(0) as usize;
    let style_addr = (w as usize).saturating_add(style_off);
    if style_size == 0 || style_size > 4096 || !is_readable_range(style_addr, style_size) {
        return false;
    }
    let mut updated = vec![0u8; style_size];
    core::ptr::copy_nonoverlapping(style_addr as *const u8, updated.as_mut_ptr(), style_size);
    let mut changed = false;
    for field_name in ["NormalPadding", "PressedPadding"] {
        let Some(finfo) = resolve_property_offset(&(*script_struct).base, pool, field_name) else {
            continue;
        };
        if finfo.element_size as usize != core::mem::size_of::<FMargin>()
            || finfo.offset.saturating_add(core::mem::size_of::<FMargin>()) > style_size
        {
            continue;
        }
        let m_ptr = updated.as_mut_ptr().add(finfo.offset) as *mut FMargin;
        let orig = core::ptr::read_unaligned(m_ptr);
        let (clamped, did_clamp) = clamp_margin_vertical(orig, max_v);
        if did_clamp {
            core::ptr::write_unaligned(m_ptr, clamped);
            changed = true;
        }
    }
    if !changed {
        return false;
    }

    let mut applied_via_fn = false;
    if let Some(set_style) = ue_ui::find_fn_on_obj(g, w, "SetStyle") {
        let parms_size = (*set_style).parms_size as usize;
        let mut style_param = None;
        for pnm in ["InStyle", "NewStyle", "Style"] {
            if let Some(pinfo) = resolve_property_offset(&(*set_style).base, pool, pnm) {
                if pinfo.element_size as usize == style_size {
                    style_param = Some(pinfo);
                    break;
                }
            }
        }
        if let Some(pinfo) = style_param {
            let need = parms_size.max(pinfo.offset.saturating_add(style_size));
            if need <= 8192 && g.process_event != 0 {
                let mut buf = vec![0u128; (need + 15) / 16];
                let raw = buf.as_mut_ptr() as *mut u8;
                core::ptr::copy_nonoverlapping(updated.as_ptr(), raw.add(pinfo.offset), style_size);
                if invoke_process_event(
                    g,
                    w as *mut core::ffi::c_void,
                    set_style as *mut core::ffi::c_void,
                    raw as *mut core::ffi::c_void,
                )
                .is_ok()
                {
                    applied_via_fn = true;
                }
            }
        }
    }
    if !applied_via_fn {
        core::ptr::copy_nonoverlapping(updated.as_ptr(), style_addr as *mut u8, style_size);
    }
    call_synchronize_properties(g, w);
    true
}

unsafe fn clamp_button_internal_padding(
    g: &lutt_ue5::EngineGlobals,
    pool: &lutt_ue5::FNamePool,
    widgets: &[(*mut lutt_ue5::UObject, String)],
    max_v: f32,
    clamped_classes: &mut BTreeSet<String>,
) -> (usize, usize, usize) {
    use crate::ui_core::registry::ue_ui;

    let mut slot_clamps = 0usize;
    let mut widget_pad_clamps = 0usize;
    let mut style_clamps = 0usize;

    for (w, cls_name) in widgets {
        let w = *w;
        // 1. Clamp `Slot.Padding` vertical top/bottom.
        if let Some(slot) = ue_ui::read_obj_prop(g, w, "Slot") {
            if let Some(cur) = read_margin_prop(pool, slot, "Padding") {
                let (clamped, changed) = clamp_margin_vertical(cur, max_v);
                if changed
                    && call_set_margin_fn(g, pool, slot, "SetPadding", &["InPadding", "Padding"], clamped)
                {
                    slot_clamps += 1;
                    if clamped_classes.len() < 8 {
                        clamped_classes.insert(format!("{cls_name}.Slot"));
                    }
                }
            }
        }

        // 2. Clamp widget `Padding` / `ContentPadding` vertical top/bottom.
        for (prop_nm, fn_nm, params) in [
            ("Padding", "SetPadding", &["InPadding", "Padding"][..]),
            ("ContentPadding", "SetContentPadding", &["InPadding", "InContentPadding", "ContentPadding", "Padding"][..]),
        ] {
            if let Some(cur) = read_margin_prop(pool, w, prop_nm) {
                let (clamped, changed) = clamp_margin_vertical(cur, max_v);
                if changed && call_set_margin_fn(g, pool, w, fn_nm, params, clamped) {
                    call_synchronize_properties(g, w);
                    widget_pad_clamps += 1;
                    if clamped_classes.len() < 8 {
                        clamped_classes.insert(format!("{cls_name}.{prop_nm}"));
                    }
                }
            }
        }

        // 3. Clamp `UButton` / `UCommonButtonBase` `WidgetStyle.NormalPadding`/`PressedPadding`.
        if clamp_button_widget_style(g, pool, w, max_v) {
            style_clamps += 1;
            if clamped_classes.len() < 8 {
                clamped_classes.insert(format!("{cls_name}.WidgetStyle"));
            }
        }
    }

    (slot_clamps, widget_pad_clamps, style_clamps)
}

unsafe fn expand_outer_pause_containers(
    g: &lutt_ue5::EngineGlobals,
    pool: &lutt_ue5::FNamePool,
    pause_widget: *mut lutt_ue5::UObject,
    parent_panel: *mut lutt_ue5::UObject,
) -> Vec<String> {
    use crate::ui_core::registry::ue_ui;
    use lutt_ue5::types::{FAnchors, FMargin, FVector2D};
    use lutt_ue5::{is_readable_range, read_bool_property, resolve_property_offset, UObject};

    let pause_ptr = pause_widget as usize;
    let mut notes = Vec::new();
    let mut visited = HashSet::<usize>::new();
    visited.insert(parent_panel as usize);
    let mut cur = parent_panel;

    for _ in 0..5 {
        let Some(get_parent) = ue_ui::find_fn_on_obj(g, cur, "GetParent") else {
            break;
        };
        let mut gp = ue_ui::DynParams::new();
        if gp.call(g, cur, get_parent).is_err() {
            break;
        }
        let Some(anc) = gp.read_prop::<*mut UObject>(g, get_parent, "ReturnValue") else {
            break;
        };
        if anc.is_null()
            || anc == pause_widget
            || !is_readable_range(anc as usize, core::mem::size_of::<UObject>())
            || (*anc).class_private.is_null()
            || !visited.insert(anc as usize)
        {
            break;
        }
        let cls_name = pool
            .resolve_name((*(*anc).class_private).base.base.base.name_private)
            .unwrap_or_default();

        // 1. Fixed-height `USizeBox`.
        if cls_name == "SizeBox" {
            let cls_struct = &(*(*anc).class_private).base;
            let override_ok = resolve_property_offset(cls_struct, pool, "bOverride_HeightOverride")
                .and_then(|info| read_bool_property(anc as *const u8, &info))
                .unwrap_or(true);
            if override_ok {
                let h_opt = resolve_property_offset(cls_struct, pool, "HeightOverride").and_then(|info| {
                    let addr = (anc as usize).saturating_add(info.offset);
                    match info.element_size {
                        4 if is_readable_range(addr, 4) => Some(core::ptr::read_unaligned(addr as *const f32) as f64),
                        8 if is_readable_range(addr, 8) => Some(core::ptr::read_unaligned(addr as *const f64)),
                        _ => None,
                    }
                });
                if let Some(cur_h) = h_opt {
                    if let Some(new_h) = compute_expanded_outer_height(cur_h) {
                        if claim_container_scale(pause_ptr, anc as usize) {
                            if let Some(set_h) = ue_ui::find_fn_on_obj(g, anc, "SetHeightOverride") {
                                let mut sp = ue_ui::DynParams::new();
                                let wrote = if let Some(pinfo) = resolve_property_offset(&(*set_h).base, pool, "InHeightOverride") {
                                    match pinfo.element_size {
                                        4 => sp.write_prop(g, set_h, "InHeightOverride", new_h as f32),
                                        8 => sp.write_prop(g, set_h, "InHeightOverride", new_h),
                                        _ => false,
                                    }
                                } else {
                                    sp.write_prop(g, set_h, "HeightOverride", new_h as f32)
                                };
                                if wrote && sp.call(g, anc, set_h).is_ok() {
                                    notes.push(format!("SizeBox({cur_h:.1}->{new_h:.1})"));
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. `UCanvasPanelSlot` (fixed Y size OR stretched Y margins).
        if let Some(slot) = ue_ui::read_obj_prop(g, anc, "Slot") {
            let slot_cls = if !(*slot).class_private.is_null() {
                pool.resolve_name((*(*slot).class_private).base.base.base.name_private)
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if slot_cls == "CanvasPanelSlot" {
                let anchors = ue_ui::find_fn_on_obj(g, slot, "GetAnchors").and_then(|f| {
                    let mut p = ue_ui::DynParams::new();
                    p.call(g, slot, f).ok()?;
                    p.read_prop::<FAnchors>(g, f, "ReturnValue")
                });
                if let Some(ancs) = anchors {
                    let is_fixed_y = (ancs.maximum.y - ancs.minimum.y).abs() < 1e-4;
                    if is_fixed_y {
                        let align_y = ue_ui::find_fn_on_obj(g, slot, "GetAlignment")
                            .and_then(|f| {
                                let mut p = ue_ui::DynParams::new();
                                p.call(g, slot, f).ok()?;
                                p.read_prop::<FVector2D>(g, f, "ReturnValue").map(|v| v.y)
                            })
                            .unwrap_or(0.0);
                        let pos = ue_ui::find_fn_on_obj(g, slot, "GetPosition").and_then(|f| {
                            let mut p = ue_ui::DynParams::new();
                            p.call(g, slot, f).ok()?;
                            p.read_prop::<FVector2D>(g, f, "ReturnValue")
                        });
                        let sz = ue_ui::find_fn_on_obj(g, slot, "GetSize").and_then(|f| {
                            let mut p = ue_ui::DynParams::new();
                            p.call(g, slot, f).ok()?;
                            p.read_prop::<FVector2D>(g, f, "ReturnValue")
                        });
                        if let (Some(pos), Some(sz)) = (pos, sz) {
                            if let Some((new_py, new_h)) = compute_expanded_canvas_fixed_y(pos.y, sz.y, align_y) {
                                if claim_container_scale(pause_ptr, slot as usize) {
                                    let mut ok = false;
                                    if let Some(set_sz) = ue_ui::find_fn_on_obj(g, slot, "SetSize") {
                                        let mut p = ue_ui::DynParams::new();
                                        if p.write_prop(g, set_sz, "InSize", FVector2D { x: sz.x, y: new_h })
                                            && p.call(g, slot, set_sz).is_ok()
                                        {
                                            ok = true;
                                        }
                                    }
                                    if ok {
                                        if let Some(set_pos) = ue_ui::find_fn_on_obj(g, slot, "SetPosition") {
                                            let mut p = ue_ui::DynParams::new();
                                            let _ = p.write_prop(g, set_pos, "InPosition", FVector2D { x: pos.x, y: new_py })
                                                && p.call(g, slot, set_pos).is_ok();
                                        }
                                        notes.push(format!("CanvasFixed({:.1}->{:.1},y:{:.1}->{:.1})", sz.y, new_h, pos.y, new_py));
                                    }
                                }
                            }
                        }
                    } else if let Some(offsets) = ue_ui::find_fn_on_obj(g, slot, "GetOffsets").and_then(|f| {
                        let mut p = ue_ui::DynParams::new();
                        p.call(g, slot, f).ok()?;
                        p.read_prop::<FMargin>(g, f, "ReturnValue")
                    }) {
                        if let Some(new_off) = compute_relaxed_canvas_stretched_margins(offsets) {
                            if claim_container_scale(pause_ptr, slot as usize) {
                                if call_set_margin_fn(g, pool, slot, "SetOffsets", &["InOffset", "InOffsets", "Offsets"], new_off) {
                                    notes.push(format!(
                                        "CanvasStretch(t:{:.1}->{:.1},b:{:.1}->{:.1})",
                                        offsets.top, new_off.top, offsets.bottom, new_off.bottom
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }

        cur = anc;
    }

    notes
}

/// Shared, idempotent pause-menu compaction applied after each injected button mount.
///
/// When `child_count >= 9` (regardless of viewport height) or `viewport_height <= 800`:
/// - sets uniform `Fill(1.0)` + tight `top=1.5, bottom=1.5` vertical padding across ALL children;
/// - clamps excessive internal vertical padding (`<= 3.0`) inside every button child's widget tree;
/// - sets every button's `UScaleBox` to `ScaleToFit` + `DownOnly` and normalizes `TextBlock` font
///   size to `UNIFORM_PAUSE_FONT_PT` so short and long labels render evenly;
/// - gently expands fixed 8-row outer `SizeBox`/`CanvasPanelSlot` ancestors at most once per
///   `Widget_Pause_C` instance; and
/// - emits a concise 1-line `COOP_UI` diagnostic summary when `child_count >= 9`.
///
/// # Safety
/// Must be called on the UE game thread with valid live `UObject` pointers.
pub unsafe fn compact_pause_menu_layout(
    g: &lutt_ue5::EngineGlobals,
    pause_widget: *mut lutt_ue5::UObject,
    parent_panel: *mut lutt_ue5::UObject,
    ref_btn: *mut lutt_ue5::UObject,
    viewport_height: i32,
) {
    use crate::ui_core::registry::ue_ui;
    use lutt_ue5::types::FMargin;
    use lutt_ue5::{is_readable_range, UObject};

    if pause_widget.is_null()
        || parent_panel.is_null()
        || !is_readable_range(pause_widget as usize, core::mem::size_of::<UObject>())
        || !is_readable_range(parent_panel as usize, core::mem::size_of::<UObject>())
    {
        return;
    }
    let Some(pool) = lutt_ue5::global_name_pool(g) else {
        return;
    };
    let (Some(cnt_fn), Some(at_fn)) = (
        ue_ui::find_fn_on_obj(g, parent_panel, "GetChildrenCount"),
        ue_ui::find_fn_on_obj(g, parent_panel, "GetChildAt"),
    ) else {
        return;
    };
    let mut cp = ue_ui::DynParams::new();
    if cp.call(g, parent_panel, cnt_fn).is_err() {
        return;
    }
    let child_count = cp.read_prop::<i32>(g, cnt_fn, "ReturnValue").unwrap_or(0).clamp(0, 64) as usize;
    if !should_compact_pause_layout(child_count, viewport_height) {
        return;
    }
    let pause_ptr = pause_widget as usize;
    let panel_ptr = parent_panel as usize;
    if !should_run_compaction(pause_ptr, panel_ptr, child_count) {
        return;
    }
    mark_compacted(pause_ptr, panel_ptr, child_count);

    // Resolve uniform Fill size from ref button slot (defaults to Fill(1.0)).
    let ref_size = if !ref_btn.is_null() && is_readable_range(ref_btn as usize, core::mem::size_of::<UObject>()) {
        ue_ui::read_obj_prop(g, ref_btn, "Slot").and_then(|rs| {
            if (*rs).class_private.is_null() {
                return None;
            }
            let info = lutt_ue5::resolve_property_offset(&(*(*rs).class_private).base, pool, "Size")?;
            if info.element_size as usize != core::mem::size_of::<FSlateChildSize>() {
                return None;
            }
            let addr = (rs as usize).saturating_add(info.offset);
            is_readable_range(addr, core::mem::size_of::<FSlateChildSize>())
                .then(|| core::ptr::read_unaligned(addr as *const FSlateChildSize))
        })
    } else {
        None
    };
    let target_size = recommended_pause_slot_size(ref_size);

    let mut uniform_slots = 0usize;
    let mut total_slot_clamps = 0usize;
    let mut total_widget_pad_clamps = 0usize;
    let mut total_style_clamps = 0usize;
    let mut total_scaleboxes = 0usize;
    let mut total_texts = 0usize;
    let mut orig_pts = Vec::<f32>::new();
    let mut clamped_classes = BTreeSet::<String>::new();

    for idx in 0..child_count {
        let mut ap = ue_ui::DynParams::new();
        ap.write_prop::<i32>(g, at_fn, "Index", idx as i32);
        if ap.call(g, parent_panel, at_fn).is_err() {
            continue;
        }
        let Some(child) = ap.read_prop::<*mut UObject>(g, at_fn, "ReturnValue") else {
            continue;
        };
        if child.is_null() || !is_readable_range(child as usize, core::mem::size_of::<UObject>()) {
            continue;
        }

        // A. Uniform Fill(1.0) + tight vertical padding on every sibling slot (preserving left/right).
        if let Some(slot) = ue_ui::read_obj_prop(g, child, "Slot") {
            if let Some(set_size) = ue_ui::find_fn_on_obj(g, slot, "SetSize") {
                let mut sp = ue_ui::DynParams::new();
                if sp.write_prop(g, set_size, "InSize", target_size) {
                    let _ = sp.call(g, slot, set_size);
                }
            }
            let cur_pad = read_margin_prop(pool, slot, "Padding").unwrap_or(FMargin {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            });
            let compact_pad = FMargin {
                left: cur_pad.left,
                top: COMPACT_SIBLING_VERTICAL_PAD_PX,
                right: cur_pad.right,
                bottom: COMPACT_SIBLING_VERTICAL_PAD_PX,
            };
            if call_set_margin_fn(g, pool, slot, "SetPadding", &["InPadding", "Padding"], compact_pad) {
                uniform_slots += 1;
            }
        }

        // B. Clamp excessive internal vertical padding and normalize label scaling uniformly.
        let widgets = collect_button_widgets(g, pool, child);
        let (sc, wc, stc) = clamp_button_internal_padding(
            g,
            pool,
            &widgets,
            MAX_BUTTON_INTERNAL_VERTICAL_PAD_PX,
            &mut clamped_classes,
        );
        let (sbs, txts) = normalize_button_uniform_text_scale(g, pool, &widgets, &mut orig_pts);
        total_slot_clamps += sc;
        total_widget_pad_clamps += wc;
        total_style_clamps += stc;
        total_scaleboxes += sbs;
        total_texts += txts;
    }

    // C. Gently expand outer fixed 8-row container height once per Widget_Pause_C instance.
    let container_notes = expand_outer_pause_containers(g, pool, pause_widget, parent_panel);

    // D. Diagnostic summary logged once per child_count >= 9 (bridged to lutt_coop.log in hosted mode).
    if child_count >= COMPACT_CHILD_COUNT_THRESHOLD {
        let classes_str: Vec<&str> = clamped_classes.iter().map(String::as_str).collect();
        let orig_pts_str: Vec<String> = orig_pts.iter().map(|v| format!("{v:.1}")).collect();
        let containers_str = if container_notes.is_empty() {
            "none".to_string()
        } else {
            container_notes.join(",")
        };
        logger::info(
            "COOP_UI",
            &format!(
                "pause_layout_compacted child_count={child_count} vp_h={viewport_height} uniform_slots={uniform_slots} slot_clamps={total_slot_clamps} pad_clamps={total_widget_pad_clamps} style_clamps={total_style_clamps} scaleboxes={total_scaleboxes} texts={total_texts} font_pt={UNIFORM_PAUSE_FONT_PT:.1} orig_pts=[{}] clamped=[{}] containers=[{containers_str}]",
                orig_pts_str.join(","),
                classes_str.join(",")
            ),
        );
    }
}

/// Ordered logical entries managed inside `Widget_Pause_C`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseEntryKind {
    HostExtra,
    CommunityPatch,
    Controls,
}

#[derive(Default)]
struct PauseCoordinatorState {
    pause_widget_ptr: usize,
    community_patch_injected: bool,
    controls_injected: bool,
    last_compacted_pause_ptr: usize,
    last_compacted_panel_ptr: usize,
    last_compacted_child_count: usize,
    scaled_containers: HashSet<(usize, usize)>,
}

static STATE: OnceLock<Mutex<PauseCoordinatorState>> = OnceLock::new();
static COMMUNITY_PATCH_READY: AtomicBool = AtomicBool::new(false);
static CONTROLS_READY: AtomicBool = AtomicBool::new(false);
static ACTIVE_PAUSE_PTR: AtomicUsize = AtomicUsize::new(0);

fn state_lock() -> &'static Mutex<PauseCoordinatorState> {
    STATE.get_or_init(|| Mutex::new(PauseCoordinatorState::default()))
}

/// Vertical padding applied between pause-menu buttons, tightening on short screens.
pub fn recommended_pause_slot_padding(viewport_height: i32) -> f32 {
    if viewport_height > 0 && viewport_height <= COMPACT_VIEWPORT_HEIGHT_THRESHOLD {
        COMPACT_PAUSE_SLOT_PADDING_PX
    } else {
        DEFAULT_PAUSE_SLOT_PADDING_PX
    }
}

/// Deterministic pause menu button order: optional host entries, then Community Patch, then Controls.
pub fn ordered_pause_entries(include_host_extra: bool) -> Vec<PauseEntryKind> {
    let mut order = Vec::with_capacity(3);
    if include_host_extra {
        order.push(PauseEntryKind::HostExtra);
    }
    order.push(PauseEntryKind::CommunityPatch);
    order.push(PauseEntryKind::Controls);
    order
}

/// Reset injection tracking whenever a fresh `Widget_Pause_C` instance appears or closes.
pub fn set_active_pause_widget(pause_widget_ptr: usize) {
    let prev = ACTIVE_PAUSE_PTR.swap(pause_widget_ptr, Ordering::AcqRel);
    if prev != pause_widget_ptr {
        COMMUNITY_PATCH_READY.store(false, Ordering::Release);
        CONTROLS_READY.store(false, Ordering::Release);
        if let Ok(mut st) = state_lock().lock() {
            st.pause_widget_ptr = pause_widget_ptr;
            st.community_patch_injected = false;
            st.controls_injected = false;
            if st.last_compacted_pause_ptr != pause_widget_ptr {
                st.last_compacted_pause_ptr = pause_widget_ptr;
                st.last_compacted_panel_ptr = 0;
                st.last_compacted_child_count = 0;
            }
            st.scaled_containers.retain(|&(pw, _)| pw == pause_widget_ptr);
        }
    }
}

pub fn mark_community_patch_injected(pause_widget_ptr: usize) {
    if ACTIVE_PAUSE_PTR.load(Ordering::Acquire) != pause_widget_ptr {
        set_active_pause_widget(pause_widget_ptr);
    }
    COMMUNITY_PATCH_READY.store(true, Ordering::Release);
    if let Ok(mut st) = state_lock().lock() {
        st.community_patch_injected = true;
    }
}

pub fn mark_controls_injected(pause_widget_ptr: usize) {
    if ACTIVE_PAUSE_PTR.load(Ordering::Acquire) != pause_widget_ptr {
        set_active_pause_widget(pause_widget_ptr);
    }
    CONTROLS_READY.store(true, Ordering::Release);
    if let Ok(mut st) = state_lock().lock() {
        st.controls_injected = true;
    }
}

/// Returns `true` when any host-owned pause buttons have finished mounting (or none are needed).
pub fn are_host_buttons_ready(pause_widget_ptr: usize) -> bool {
    host_bridge().extra_pause_buttons_ready(pause_widget_ptr)
}

/// Returns `true` when the `"community patch"` entry is safe to inject into `pause_widget_ptr`.
pub fn is_pause_community_patch_ready(pause_widget_ptr: usize) -> bool {
    are_host_buttons_ready(pause_widget_ptr)
}

/// Returns `true` when the `"controls"` button is allowed to inject into the live pause menu.
pub fn is_pause_controls_ready(pause_widget_ptr: usize) -> bool {
    if pause_widget_ptr == 0 {
        return true;
    }
    if !are_host_buttons_ready(pause_widget_ptr) {
        return false;
    }
    ACTIVE_PAUSE_PTR.load(Ordering::Acquire) == pause_widget_ptr
        && COMMUNITY_PATCH_READY.load(Ordering::Acquire)
}

pub fn is_community_patch_injected() -> bool {
    COMMUNITY_PATCH_READY.load(Ordering::Acquire)
}

pub fn is_controls_injected() -> bool {
    CONTROLS_READY.load(Ordering::Acquire)
}

pub fn reset() {
    ACTIVE_PAUSE_PTR.store(0, Ordering::Release);
    COMMUNITY_PATCH_READY.store(false, Ordering::Release);
    CONTROLS_READY.store(false, Ordering::Release);
    if let Ok(mut st) = state_lock().lock() {
        *st = PauseCoordinatorState::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_tightens_on_compact_viewports() {
        assert_eq!(recommended_pause_slot_padding(1080), 4.0);
        assert_eq!(recommended_pause_slot_padding(900), 4.0);
        assert_eq!(recommended_pause_slot_padding(800), 2.0);
        assert_eq!(recommended_pause_slot_padding(720), 2.0);
        assert_eq!(recommended_pause_slot_padding(0), 4.0);
    }

    #[test]
    fn pause_slot_size_uses_fill_so_stock_buttons_never_collapse() {
        // Automatic ref or unreadable ref always upgrades to Fill(1.0) so 3 injected
        // buttons cannot steal full desired height and crush the 8 stock buttons.
        assert_eq!(recommended_pause_slot_size(None), FSlateChildSize::fill(1.0));
        let auto = FSlateChildSize {
            value: 1.0,
            size_rule: SLATE_SIZE_RULE_AUTOMATIC,
            _pad: [0; 3],
        };
        assert_eq!(recommended_pause_slot_size(Some(auto)), FSlateChildSize::fill(1.0));
        let custom_fill = FSlateChildSize::fill(1.25);
        assert_eq!(recommended_pause_slot_size(Some(custom_fill)), custom_fill);
        let invalid_fill = FSlateChildSize::fill(0.0);
        assert_eq!(recommended_pause_slot_size(Some(invalid_fill)), FSlateChildSize::fill(1.0));
    }

    #[test]
    fn deterministic_ordering_and_lifecycle() {
        assert_eq!(
            ordered_pause_entries(false),
            vec![PauseEntryKind::CommunityPatch, PauseEntryKind::Controls]
        );
        assert_eq!(
            ordered_pause_entries(true),
            vec![PauseEntryKind::HostExtra, PauseEntryKind::CommunityPatch, PauseEntryKind::Controls]
        );
        reset();
        set_active_pause_widget(0x1000);
        assert!(is_pause_community_patch_ready(0x1000));
        assert!(!is_pause_controls_ready(0x1000));
        mark_community_patch_injected(0x1000);
        assert!(is_pause_controls_ready(0x1000));
        mark_controls_injected(0x1000);
        assert!(is_community_patch_injected());
        assert!(is_controls_injected());
        set_active_pause_widget(0x2000);
        assert!(!is_community_patch_injected());
        assert!(!is_controls_injected());
        assert!(!is_pause_controls_ready(0x2000));
    }

    #[test]
    fn compact_pause_layout_triggers_clamping_expansion_and_idempotency() {
        use lutt_ue5::types::FMargin;

        // Triggers on child_count >= 9 independent of viewport_height, or vp_h <= 800.
        assert!(should_compact_pause_layout(9, 1080));
        assert!(should_compact_pause_layout(10, 1080));
        assert!(should_compact_pause_layout(11, 1440));
        assert!(should_compact_pause_layout(11, 800));
        assert!(should_compact_pause_layout(8, 800));
        assert!(should_compact_pause_layout(9, 720));
        assert!(!should_compact_pause_layout(8, 1080));
        assert!(!should_compact_pause_layout(8, 0));
        assert!(!should_compact_pause_layout(7, 1080));

        // Internal FMargin clamp preserves left/right and values <= 3.0.
        let big = FMargin {
            left: 18.0,
            top: 14.0,
            right: 22.0,
            bottom: 16.0,
        };
        let (clamped, changed) = clamp_margin_vertical(big, MAX_BUTTON_INTERNAL_VERTICAL_PAD_PX);
        assert!(changed);
        assert_eq!(clamped, FMargin { left: 18.0, top: 3.0, right: 22.0, bottom: 3.0 });

        let small = FMargin { left: 12.0, top: -2.0, right: 12.0, bottom: 2.5 };
        let (clamped_small, changed_small) = clamp_margin_vertical(small, MAX_BUTTON_INTERNAL_VERTICAL_PAD_PX);
        assert!(!changed_small);
        assert_eq!(clamped_small, small);

        // Outer height expansion bounded to 400..=840 * 1.15 <= 880.0.
        assert_eq!(compute_expanded_outer_height(350.0), None);
        assert_eq!(compute_expanded_outer_height(560.0), Some(644.0));
        assert_eq!(compute_expanded_outer_height(780.0), Some(880.0));
        assert_eq!(compute_expanded_outer_height(840.0), Some(880.0));
        assert_eq!(compute_expanded_outer_height(880.0), None);

        // Fixed CanvasPanelSlot shifts up by delta/2 when alignment_y == 0.0 and stays put at 0.5.
        let (py0, h0) = compute_expanded_canvas_fixed_y(120.0, 560.0, 0.0).unwrap();
        assert!((h0 - 644.0).abs() < 1e-6);
        assert!((py0 - 78.0).abs() < 1e-6);
        let (py_c, h_c) = compute_expanded_canvas_fixed_y(400.0, 560.0, 0.5).unwrap();
        assert!((h_c - 644.0).abs() < 1e-6);
        assert!((py_c - 400.0).abs() < 1e-6);

        // Stretched CanvasPanelSlot relaxes >= 60 margins by <= 35 while keeping >= 50.
        let rel = compute_relaxed_canvas_stretched_margins(FMargin {
            left: 400.0,
            top: 90.0,
            right: 400.0,
            bottom: 70.0,
        })
        .unwrap();
        assert_eq!(rel, FMargin { left: 400.0, top: 55.0, right: 400.0, bottom: 50.0 });
        assert_eq!(
            compute_relaxed_canvas_stretched_margins(FMargin {
                left: 400.0,
                top: 55.0,
                right: 400.0,
                bottom: 90.0,
            }),
            None
        );

        // Idempotency: (panel, child_count) runs once per count, container scales once per pause widget.
        reset();
        set_active_pause_widget(0xA000);
        assert!(should_run_compaction(0xA000, 0xB000, 10));
        mark_compacted(0xA000, 0xB000, 10);
        assert!(!should_run_compaction(0xA000, 0xB000, 10));
        assert!(should_run_compaction(0xA000, 0xB000, 11));
        mark_compacted(0xA000, 0xB000, 11);
        assert!(!should_run_compaction(0xA000, 0xB000, 11));

        assert!(claim_container_scale(0xA000, 0xC000));
        assert!(!claim_container_scale(0xA000, 0xC000));
        // Calling set_active_pause_widget with the SAME pointer preserves claim (idempotent).
        set_active_pause_widget(0xA000);
        assert!(!claim_container_scale(0xA000, 0xC000));
        // Fresh Widget_Pause_C clears state cleanly.
        set_active_pause_widget(0xD000);
        assert!(claim_container_scale(0xD000, 0xC000));
        assert!(should_run_compaction(0xD000, 0xB000, 11));
    }

    #[test]
    fn uniform_pause_font_and_stretch_constants() {
        assert_eq!(STRETCH_SCALE_TO_FIT, 2);
        assert_eq!(STRETCH_DIR_DOWN_ONLY, 1);
        assert_eq!(COMPACT_CHILD_COUNT_THRESHOLD, 9);
        assert!(UNIFORM_PAUSE_FONT_PT.is_finite() && UNIFORM_PAUSE_FONT_PT > 0.0);
        for orig in [12.0, 16.0, 19.0, 24.0, 48.0, 0.0, -5.0, f32::NAN, f32::INFINITY] {
            assert_eq!(recommended_uniform_pause_font_pt(orig), UNIFORM_PAUSE_FONT_PT);
        }
    }
}
