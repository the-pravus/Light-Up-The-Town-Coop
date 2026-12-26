//! Env-gated (`LUTT_BG_PLAYTEST=1`) live UMG ProcessEvent click/text driver for automated UI tests.
//!
//! Zero cost and inactive in normal play. Calls `g.process_event` directly (without
//! `IN_MOD_CALL`) so button clicks traverse the real `process_event_detour` hook chain.

use core::ffi::c_void;
use std::collections::VecDeque;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use lutt_ue5::{
    is_readable_range, FChunkedFixedUObjectArray, FUObjectArray, FUObjectItem, EngineGlobals,
    UObject,
};

#[inline]
fn is_plausible_user_ptr(p: usize) -> bool {
    p >= 0x1_0000 && p < 0x0000_7FFF_FFFF_0000
}

#[inline]
unsafe fn guobject_array(g: &EngineGlobals) -> Option<&'static FUObjectArray> {
    if g.guobject_array == 0
        || !is_readable_range(g.guobject_array, core::mem::size_of::<FUObjectArray>())
    {
        return None;
    }
    Some(&*(g.guobject_array as *const FUObjectArray))
}
use serde_json::{json, Value};

use crate::runtime::bg_playtest;
use crate::ui_core::registry::ue_ui::{
    find_fn_on_obj, is_widget_active_in_viewport, resolve_weak, set_editable_text_box_text,
};

use super::state_lock;

type FnProcessEvent = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

enum QaReq {
    ListButtons(SyncSender<Value>),
    ClickButton {
        scope: String,
        index: usize,
        reply: SyncSender<Result<Value, String>>,
    },
    SetText {
        target: String,
        text: String,
        reply: SyncSender<Result<Value, String>>,
    },
    ListVanilla {
        class_filter: String,
        reply: SyncSender<Value>,
    },
    ClickVanilla {
        obj_idx: i32,
        fn_hint: String,
        reply: SyncSender<Result<Value, String>>,
    },
}

static QA_QUEUE: OnceLock<Mutex<VecDeque<QaReq>>> = OnceLock::new();

fn queue() -> &'static Mutex<VecDeque<QaReq>> {
    QA_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn ensure_bg() -> Result<(), String> {
    if !bg_playtest::config().enabled {
        return Err("qa_driver requires LUTT_BG_PLAYTEST=1".to_string());
    }
    Ok(())
}

fn roundtrip<T>(make: impl FnOnce(SyncSender<T>) -> QaReq) -> Result<T, String> {
    ensure_bg()?;
    let (tx, rx) = mpsc::sync_channel(1);
    queue()
        .lock()
        .map_err(|_| "qa queue poisoned".to_string())?
        .push_back(make(tx));
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(|_| "timed out waiting for game-thread qa_driver".to_string())
}

pub fn list_ui_buttons() -> Result<Value, String> {
    roundtrip(QaReq::ListButtons)
}

pub fn click_ui_button(scope: &str, index: usize) -> Result<Value, String> {
    roundtrip(|reply| QaReq::ClickButton {
        scope: scope.to_string(),
        index,
        reply,
    })?
}

pub fn set_ui_text(target: &str, text: &str) -> Result<Value, String> {
    roundtrip(|reply| QaReq::SetText {
        target: target.to_string(),
        text: text.to_string(),
        reply,
    })?
}

pub fn list_vanilla_buttons(class_filter: &str) -> Result<Value, String> {
    roundtrip(|reply| QaReq::ListVanilla {
        class_filter: class_filter.to_string(),
        reply,
    })
}

pub fn click_vanilla_button(obj_idx: i32, fn_hint: &str) -> Result<Value, String> {
    roundtrip(|reply| QaReq::ClickVanilla {
        obj_idx,
        fn_hint: fn_hint.to_string(),
        reply,
    })?
}

/// Invokes a UFunction through the live hooked `g.process_event` (no `IN_MOD_CALL` guard).
pub unsafe fn fire_real_process_event<'a>(
    g: &EngineGlobals,
    obj: *mut UObject,
    fn_candidates: &[&'a str],
) -> Result<&'a str, String> {
    if obj.is_null() || g.process_event == 0 {
        return Err("null object or zero ProcessEvent".to_string());
    }
    for &name in fn_candidates {
        if let Some(ufn) = find_fn_on_obj(g, obj, name) {
            let f: FnProcessEvent = core::mem::transmute(g.process_event);
            f(obj as *mut c_void, ufn as *mut c_void, core::ptr::null_mut());
            return Ok(name);
        }
    }
    Err(format!("no clickable UFunction found among {fn_candidates:?}"))
}

/// Must be called on the UE game thread with `ui_qol::state_lock()` NOT held.
pub fn drain_game_thread(g: &EngineGlobals) {
    if !bg_playtest::config().enabled {
        return;
    }
    let reqs: Vec<QaReq> = queue()
        .try_lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default();
    if reqs.is_empty() {
        return;
    }
    for req in reqs {
        match req {
            QaReq::ListButtons(reply) => {
                let _ = reply.send(unsafe { collect_ui_buttons(g) });
            }
            QaReq::ClickButton { scope, index, reply } => {
                let _ = reply.send(unsafe { handle_click_ui(g, &scope, index) });
            }
            QaReq::SetText { target, text, reply } => {
                let _ = reply.send(unsafe { handle_set_text(g, &target, &text) });
            }
            QaReq::ListVanilla { class_filter, reply } => {
                let _ = reply.send(unsafe { collect_vanilla_buttons(g, &class_filter) });
            }
            QaReq::ClickVanilla { obj_idx, fn_hint, reply } => {
                let _ = reply.send(unsafe { handle_click_vanilla(g, obj_idx, &fn_hint) });
            }
        }
    }
}

unsafe fn collect_ui_buttons(g: &EngineGlobals) -> Value {
    let Ok(st) = state_lock().lock() else {
        return json!({"error": "state_lock poisoned"});
    };
    let mut injected = Vec::new();
    for (i, b) in st.injected_buttons.iter().enumerate() {
        let p = resolve_weak(g, b.btn);
        let owner_active = resolve_weak(g, b.owner).is_some_and(|o| is_widget_active_in_viewport(g, o));
        injected.push(json!({
            "index": i,
            "is_options": b.is_options_menu,
            "owner_active": owner_active,
            "alive": p.is_some(),
            "obj_idx": p.map(|x| (*x).internal_index),
        }));
    }
    let mut modal_btns = Vec::new();
    let mut bp_alive = false;
    let mut prof_alive = false;
    if let Some(m) = &st.mounted_modal {
        bp_alive = resolve_weak(g, m.bp_input).is_some();
        prof_alive = resolve_weak(g, m.prof_input).is_some();
        for (i, (w, act)) in m.buttons.iter().enumerate() {
            let p = resolve_weak(g, *w);
            modal_btns.push(json!({
                "index": i,
                "action": format!("{act:?}"),
                "alive": p.is_some(),
                "obj_idx": p.map(|x| (*x).internal_index),
            }));
        }
    }
    let mut picker_btns = Vec::new();
    let mut search_alive = false;
    if let Some(pk) = &st.mounted_picker {
        search_alive = resolve_weak(g, pk.search_box).is_some();
        for (i, (w, act)) in pk.buttons.iter().enumerate() {
            let p = resolve_weak(g, *w);
            picker_btns.push(json!({
                "index": i,
                "action": format!("{act:?}"),
                "alive": p.is_some(),
                "obj_idx": p.map(|x| (*x).internal_index),
            }));
        }
    }
    let disp_confirm = st.mounted_display_confirm.as_ref().map(|d| json!({
        "keep_alive": resolve_weak(g, d.keep_btn).is_some(),
        "revert_alive": resolve_weak(g, d.revert_btn).is_some(),
    }));
    let cr_confirm = st.mounted_creative_confirm.as_ref().map(|c| json!({
        "yes_alive": resolve_weak(g, c.yes_btn).is_some(),
        "no_alive": resolve_weak(g, c.no_btn).is_some(),
    }));
    json!({
        "modal_open": st.modal_open,
        "active_tab": st.active_tab,
        "status_msg": st.status_msg,
        "picker_open": st.picker.open,
        "bp_input_alive": bp_alive,
        "prof_input_alive": prof_alive,
        "picker_search_alive": search_alive,
        "injected": injected,
        "modal_buttons": modal_btns,
        "picker_buttons": picker_btns,
        "display_confirm": disp_confirm,
        "creative_confirm": cr_confirm,
    })
}

unsafe fn handle_click_ui(g: &EngineGlobals, scope: &str, index: usize) -> Result<Value, String> {
    let target: Option<(*mut UObject, String)> = {
        let st = state_lock().lock().map_err(|_| "state_lock poisoned".to_string())?;
        match scope {
            "injected" => st.injected_buttons.get(index).and_then(|b| {
                resolve_weak(g, b.btn).map(|p| (p, format!("injected[{index}] opts={}", b.is_options_menu)))
            }),
            "modal" => st.mounted_modal.as_ref().and_then(|m| {
                m.buttons.get(index).and_then(|(w, a)| resolve_weak(g, *w).map(|p| (p, format!("{a:?}"))))
            }),
            "picker" => st.mounted_picker.as_ref().and_then(|pk| {
                pk.buttons.get(index).and_then(|(w, a)| resolve_weak(g, *w).map(|p| (p, format!("{a:?}"))))
            }),
            "display_confirm" => st.mounted_display_confirm.as_ref().and_then(|d| {
                let w = if index == 0 { d.keep_btn } else { d.revert_btn };
                resolve_weak(g, w).map(|p| (p, if index == 0 { "Keep" } else { "Revert" }.to_string()))
            }),
            "creative_confirm" => st.mounted_creative_confirm.as_ref().and_then(|c| {
                let w = if index == 0 { c.yes_btn } else { c.no_btn };
                resolve_weak(g, w).map(|p| (p, if index == 0 { "Yes" } else { "No" }.to_string()))
            }),
            other => return Err(format!("unknown scope '{other}'")),
        }
    };
    let Some((btn, desc)) = target else {
        return Err(format!("button not live for scope='{scope}' index={index}"));
    };
    let fn_used = fire_real_process_event(g, btn, &["HandleButtonClicked", "BP_OnClicked", "OnClicked"])?;
    Ok(json!({ "scope": scope, "index": index, "desc": desc, "fn_used": fn_used }))
}

unsafe fn handle_set_text(g: &EngineGlobals, target: &str, text: &str) -> Result<Value, String> {
    let tb: Option<*mut UObject> = {
        let st = state_lock().lock().map_err(|_| "state_lock poisoned".to_string())?;
        match target {
            "bp" => st.mounted_modal.as_ref().and_then(|m| resolve_weak(g, m.bp_input)),
            "prof" => st.mounted_modal.as_ref().and_then(|m| resolve_weak(g, m.prof_input)),
            "picker" => st.mounted_picker.as_ref().and_then(|p| resolve_weak(g, p.search_box)),
            other => return Err(format!("unknown text target '{other}'")),
        }
    };
    let Some(tb_ptr) = tb else {
        return Err(format!("text input '{target}' is not live"));
    };
    if !set_editable_text_box_text(g, tb_ptr, text) {
        return Err(format!("SetText failed on '{target}'"));
    }
    let fn_used = fire_real_process_event(g, tb_ptr, &["OnTextChanged", "OnTextCommitted"]).unwrap_or("none");
    Ok(json!({ "target": target, "text": text, "fn_used": fn_used }))
}

unsafe fn collect_vanilla_buttons(g: &EngineGlobals, class_filter: &str) -> Value {
    let Some(pool) = lutt_ue5::global_name_pool(g) else {
        return json!({"error": "no name pool"});
    };
    let Some(arr) = guobject_array(g) else {
        return json!({"error": "no guobject_array"});
    };
    let total = arr.num_elements().max(0) as usize;
    let objects = arr.obj_objects.objects;
    let num_chunks = arr.obj_objects.num_chunks.max(0) as usize;
    if objects.is_null() || num_chunks == 0 {
        return json!({"buttons": []});
    }
    let flt = class_filter.to_ascii_lowercase();
    let chunk_cap = FChunkedFixedUObjectArray::ELEMENTS_PER_CHUNK;
    let item_sz = core::mem::size_of::<FUObjectItem>();
    let mut remaining = total;
    let mut items = Vec::new();
    for ci in 0..num_chunks {
        if remaining == 0 { break; }
        let count = remaining.min(chunk_cap);
        remaining -= count;
        let chunk = *objects.add(ci);
        if !is_plausible_user_ptr(chunk as usize) || !is_readable_range(chunk as usize, count * item_sz) {
            continue;
        }
        let slice = core::slice::from_raw_parts(chunk, count);
        for it in slice {
            if it.is_unreachable_or_garbage() { continue; }
            let obj = it.object;
            if !is_plausible_user_ptr(obj as usize) || (*obj).class_private.is_null() { continue; }
            let cls = pool.resolve_name((*(*obj).class_private).base.base.base.name_private).unwrap_or_default();
            let obj_name = pool.resolve_name((*obj).name_private).unwrap_or_default();
            let low_cls = cls.to_ascii_lowercase();
            let low_name = obj_name.to_ascii_lowercase();
            let is_btn_like = low_cls.contains("button") || low_cls.contains("slot") || low_cls.contains("tab");
            if !is_btn_like { continue; }
            if !flt.is_empty() && !low_cls.contains(&flt) && !low_name.contains(&flt) {
                let outer_match = !(*obj).outer_private.is_null()
                    && is_plausible_user_ptr((*obj).outer_private as usize)
                    && pool.resolve_name((*(*obj).outer_private).name_private)
                        .is_some_and(|n| n.to_ascii_lowercase().contains(&flt));
                if !outer_match { continue; }
            }
            if low_name.starts_with("default__") { continue; }
            let active = is_widget_active_in_viewport(g, obj);
            if !active && flt.is_empty() { continue; }
            let has_hc = find_fn_on_obj(g, obj, "HandleButtonClicked").is_some();
            let has_bp = find_fn_on_obj(g, obj, "BP_OnClicked").is_some();
            if !has_hc && !has_bp && !active { continue; }
            let outer_name = if !(*obj).outer_private.is_null() && is_plausible_user_ptr((*obj).outer_private as usize) {
                pool.resolve_name((*(*obj).outer_private).name_private).unwrap_or_default()
            } else {
                String::new()
            };
            items.push(json!({
                "obj_idx": (*obj).internal_index,
                "class": cls,
                "name": obj_name,
                "outer": outer_name,
                "active": active,
                "has_hc": has_hc,
                "has_bp": has_bp,
            }));
            if items.len() >= 120 { break; }
        }
        if items.len() >= 120 { break; }
    }
    json!({ "count": items.len(), "buttons": items })
}

unsafe fn find_obj_by_index(g: &EngineGlobals, target_idx: i32) -> Option<*mut UObject> {
    if target_idx < 0 { return None; }
    let arr = guobject_array(g)?;
    let chunk_cap = FChunkedFixedUObjectArray::ELEMENTS_PER_CHUNK;
    let idx = target_idx as usize;
    if idx >= arr.num_elements().max(0) as usize { return None; }
    let ci = idx / chunk_cap;
    let si = idx % chunk_cap;
    if ci >= arr.obj_objects.num_chunks.max(0) as usize { return None; }
    let chunk = *arr.obj_objects.objects.add(ci);
    if !is_plausible_user_ptr(chunk as usize) { return None; }
    let item = &*chunk.add(si);
    if item.is_unreachable_or_garbage() || !is_plausible_user_ptr(item.object as usize) {
        return None;
    }
    if (*item.object).internal_index == target_idx {
        Some(item.object)
    } else {
        None
    }
}

unsafe fn handle_click_vanilla(g: &EngineGlobals, obj_idx: i32, fn_hint: &str) -> Result<Value, String> {
    let Some(obj) = find_obj_by_index(g, obj_idx) else {
        return Err(format!("object index {obj_idx} not live"));
    };
    let cands: Vec<&str> = if !fn_hint.is_empty() {
        vec![fn_hint, "HandleButtonClicked", "BP_OnClicked", "OnClicked"]
    } else {
        vec!["HandleButtonClicked", "BP_OnClicked", "OnClicked"]
    };
    let fn_used = fire_real_process_event(g, obj, &cands)?;
    Ok(json!({ "obj_idx": obj_idx, "fn_used": fn_used }))
}
