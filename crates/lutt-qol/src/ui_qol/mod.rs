//! Night-Sky 5-tab settings modal, display confirm prompt, and decoration picker drawer.

use core::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::{FullscreenPref, SoloProfileCatalog};
use lutt_ue5::{EngineGlobals, FName, FWeakObjectPtr, UObject};

use crate::bugfixes::AchievementRepairStatus;
use crate::config_store::{creative_snapshot, is_active_profile_creative_tainted, qol_snapshot};
use crate::runtime::logger;
use crate::ui_core::modal_stack::{self, ModalId};
use crate::ui_core::registry::ue_ui::{
    flush_player_pressed_keys, get_editable_text_box_text, get_live_gworld,
    get_primary_player_controller, is_input_key_down, mount_night_sky_confirm_dialog,
    play_wwise_sfx, remove_from_parent, resolve_weak, NightSkyConfirmDialog,
};
use crate::ui_core::registry::{
    should_suppress_mod_user_option_save, ClickDeduplicator, SFX_CLICK, SFX_CLOSE, SFX_OPEN,
    SFX_TAB, UI_FNAME_IDS,
};

pub mod actions;
pub mod deco_picker_drawer;
pub mod modal;
pub mod qa_driver;
pub mod tab_creative;
pub mod tab_deco_saves;
pub mod tab_display;
pub mod tab_fixes;
pub mod tab_visuals_audio;
pub mod ue_mount;

pub use modal::{AuditRect, QOL_MODAL_AUDIT_RECTS};

use actions::{execute_action, ActionEffect};
use deco_picker_drawer::{
    all_picker_interactive_rects, mount_picker_drawer, MountedPicker, PickerState,
    PICKER_CATEGORIES, PICKER_PANEL_RECT,
};
use modal::{
    safe_bounds_rect, ControlItem, QolAction, Rect, BODY_LEFT_CARD, BODY_RIGHT_CARD,
    DISPLAY_CONFIRM_BODY, DISPLAY_CONFIRM_CARD, DISPLAY_CONFIRM_HINT, DISPLAY_CONFIRM_KEEP_BTN,
    DISPLAY_CONFIRM_REVERT_BTN, DISPLAY_CONFIRM_TITLE, TAB_LABELS,
};
use tab_visuals_audio::PhotoUiState;
use ue_mount::{
    mount_display_confirm_overlay, mount_qol_modal, try_inject_entry_buttons,
    update_display_confirm_text, InjectedEntryButton, MountedDisplayConfirm, MountedModal,
};

pub struct QolUiState {
    pub active_tab: usize,
    pub modal_open: bool,
    pub pending_open_tab: Option<usize>,
    pub pending_close_modal: bool,
    pub pending_toggle_picker: bool,
    pub status_msg: String,
    pub pending_mode: FullscreenPref,
    pub pending_res_idx: usize,
    pub photo: PhotoUiState,
    pub bp_draft: String,
    pub bp_page: usize,
    pub prof_draft: String,
    pub prof_page: usize,
    pub cached_blueprints: Vec<String>,
    pub cached_profiles: SoloProfileCatalog,
    pub cached_backups: usize,
    pub cached_achievements: Vec<AchievementRepairStatus>,
    pub picker: PickerState,
    esc_was_down: bool,
    click_dedup: ClickDeduplicator,
    tick_counter: u64,
    inject_cooldown: f32,
    mod_row_interaction: bool,
    textures: HashMap<String, FWeakObjectPtr>,
    mounted_modal: Option<MountedModal>,
    mounted_picker: Option<MountedPicker>,
    mounted_display_confirm: Option<MountedDisplayConfirm>,
    mounted_creative_confirm: Option<NightSkyConfirmDialog>,
    injected_owners: Vec<FWeakObjectPtr>,
    injected_buttons: Vec<InjectedEntryButton>,
}

impl Default for QolUiState {
    fn default() -> Self {
        Self {
            active_tab: 0,
            modal_open: false,
            pending_open_tab: None,
            pending_close_modal: false,
            pending_toggle_picker: false,
            status_msg: String::new(),
            pending_mode: FullscreenPref::Borderless,
            pending_res_idx: 3, // 1920x1080
            photo: PhotoUiState::default(),
            bp_draft: String::new(),
            bp_page: 0,
            prof_draft: String::new(),
            prof_page: 0,
            cached_blueprints: Vec::new(),
            cached_profiles: SoloProfileCatalog::default(),
            cached_backups: 0,
            cached_achievements: Vec::new(),
            picker: PickerState::default(),
            esc_was_down: false,
            click_dedup: ClickDeduplicator::default(),
            tick_counter: 0,
            inject_cooldown: 0.0,
            mod_row_interaction: false,
            textures: HashMap::new(),
            mounted_modal: None,
            mounted_picker: None,
            mounted_display_confirm: None,
            mounted_creative_confirm: None,
            injected_owners: Vec::new(),
            injected_buttons: Vec::new(),
        }
    }
}

impl QolUiState {
    pub fn refresh_tab_data(&mut self) {
        self.cached_blueprints = crate::deco_qol::list_blueprints();
        self.cached_profiles = crate::saves::list_profiles();
        self.cached_backups = crate::saves::backup_count();
        self.cached_achievements = crate::bugfixes::achievement_status_snapshot();
    }

    pub fn refresh_picker_data(&mut self) {
        let cat = PICKER_CATEGORIES.get(self.picker.category_idx).copied().unwrap_or("");
        self.picker.cached_items =
            crate::deco_qol::picker_items(&self.picker.query, cat, self.picker.favorites_only);
        self.picker.cached_recent = qol_snapshot().deco_qol.recent;
    }

    pub fn is_mod_button_index(&self, obj_index: i32) -> bool {
        let Some(g) = GLOBALS.get().copied() else { return false };
        let matches_weak = |w: FWeakObjectPtr| unsafe {
            resolve_weak(g, w).is_some_and(|p| (*p).internal_index == obj_index)
        };
        if self.injected_buttons.iter().any(|b| matches_weak(b.btn)) { return true; }
        if let Some(m) = &self.mounted_modal {
            if m.buttons.iter().any(|(w, _)| matches_weak(*w)) { return true; }
        }
        if let Some(p) = &self.mounted_picker {
            if p.buttons.iter().any(|(w, _)| matches_weak(*w)) { return true; }
        }
        if let Some(d) = &self.mounted_display_confirm {
            if matches_weak(d.keep_btn) || matches_weak(d.revert_btn) { return true; }
        }
        if let Some(c) = &self.mounted_creative_confirm {
            if matches_weak(c.yes_btn) || matches_weak(c.no_btn) { return true; }
        }
        false
    }
}

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static UI_STATE: OnceLock<Mutex<QolUiState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<QolUiState> {
    UI_STATE.get_or_init(|| Mutex::new(QolUiState::default()))
}

pub fn init(globals: &'static EngineGlobals, _data_dir: &Path) {
    let _ = GLOBALS.set(globals);
    if let Ok(mut st) = state_lock().lock() {
        let cfg = qol_snapshot();
        st.pending_mode = cfg.display.fullscreen_mode;
        st.refresh_tab_data();
    }
}

pub fn open_modal(tab: usize) {
    if let Ok(mut st) = state_lock().lock() {
        st.pending_open_tab = Some(tab.min(TAB_LABELS.len() - 1));
        st.pending_close_modal = false;
    }
}

pub fn close_modal() {
    if let Ok(mut st) = state_lock().lock() {
        st.pending_close_modal = true;
        st.pending_open_tab = None;
    }
}

pub fn toggle_deco_picker() {
    if let Ok(mut st) = state_lock().lock() {
        st.pending_toggle_picker = true;
    }
}

pub fn is_any_qol_modal_open() -> bool {
    state_lock()
        .lock()
        .map(|st| {
            st.modal_open
                || st.picker.open
                || st.mounted_display_confirm.is_some()
                || st.mounted_creative_confirm.is_some()
        })
        .unwrap_or(false)
}

pub fn on_engine_tick(dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| tick_inner(dt)));
    if let Some(g) = GLOBALS.get().copied() {
        let _ = catch_unwind(AssertUnwindSafe(|| qa_driver::drain_game_thread(g)));
    }
}

fn tick_inner(dt: f32) {
    let Some(g) = GLOBALS.get().copied() else { return };
    let Ok(mut st) = state_lock().lock() else { return };
    st.tick_counter = st.tick_counter.wrapping_add(1);

    if st.tick_counter == 1 || st.tick_counter % 120 == 0 {
        let missing_any = [
            &UI_FNAME_IDS.handle_btn_clicked,
            &UI_FNAME_IDS.bp_on_clicked,
            &UI_FNAME_IDS.on_clicked,
            &UI_FNAME_IDS.update_user_option,
            &UI_FNAME_IDS.apply_and_save,
        ]
        .iter()
        .any(|a| a.load(core::sync::atomic::Ordering::Relaxed) == 0);
        if missing_any {
            unsafe { crate::ui_core::registry::ue_ui::refresh_fname_cache(g) };
            let hc = UI_FNAME_IDS.handle_btn_clicked.load(core::sync::atomic::Ordering::Relaxed);
            let bc = UI_FNAME_IDS.bp_on_clicked.load(core::sync::atomic::Ordering::Relaxed);
            let oc = UI_FNAME_IDS.on_clicked.load(core::sync::atomic::Ordering::Relaxed);
            let uo = UI_FNAME_IDS.update_user_option.load(core::sync::atomic::Ordering::Relaxed);
            let asv = UI_FNAME_IDS.apply_and_save.load(core::sync::atomic::Ordering::Relaxed);
            if hc != 0 && bc != 0 && oc != 0 {
                logger::info(
                    "UI_QOL",
                    &format!("fname_cache_ready handle={hc} bp={bc} on_click={oc} upd_opt={uo} apply_save={asv}"),
                );
            }
        }
    }

    if let Some(tab) = st.pending_open_tab.take() {
        st.active_tab = tab;
        st.refresh_tab_data();
        unsafe { rebuild_modal(g, &mut st, true) };
    }
    if st.pending_close_modal {
        st.pending_close_modal = false;
        unsafe { unmount_modal(g, &mut st) };
    }
    if st.pending_toggle_picker {
        st.pending_toggle_picker = false;
        if st.picker.open {
            unsafe { unmount_picker(g, &mut st) };
        } else {
            st.refresh_picker_data();
            unsafe { rebuild_picker(g, &mut st) };
        }
    }

    // Keep the 15s display confirm countdown synced with graphics.rs.
    match crate::graphics::pending_display_revert_secs() {
        Some(secs) => {
            if let Some(dlg) = &st.mounted_display_confirm {
                unsafe { update_display_confirm_text(g, dlg, secs) };
            } else if st.modal_open {
                unsafe { mount_display_confirm(g, &mut st, secs) };
            }
        }
        None => {
            if st.mounted_display_confirm.is_some() {
                unsafe { unmount_display_confirm(g, &mut st) };
                if st.modal_open {
                    unsafe { rebuild_modal(g, &mut st, false) };
                }
            }
        }
    }

    // Keep picker search filtering responsive even when OnTextChanged stays inside Slate.
    if st.picker.open && st.tick_counter % 15 == 0 {
        let changed = unsafe {
            st.mounted_picker
                .as_ref()
                .and_then(|p| resolve_weak(g, p.search_box))
                .and_then(|tb| get_editable_text_box_text(g, tb))
                .filter(|t| t != &st.picker.query)
        };
        if let Some(new_q) = changed {
            st.picker.query = new_q;
            st.picker.page = 0;
            st.refresh_picker_data();
            unsafe { rebuild_picker(g, &mut st) };
        }
    }

    // Periodically inject `"community patch"` into active Pause / Options menus.
    st.inject_cooldown -= dt.max(0.0);
    if st.inject_cooldown <= 0.0 && !crate::world_state::is_local_loading_screen() {
        st.inject_cooldown = 0.5;
        unsafe {
            if let Some(world) = get_live_gworld(g) {
                if let Some(pc) = get_primary_player_controller(g, world) {
                    let st_mut = &mut *st;
                    try_inject_entry_buttons(
                        g, world, pc,
                        &mut st_mut.injected_owners,
                        &mut st_mut.injected_buttons,
                    );
                }
            }
        }
    }

    // Rising-edge Esc / Gamepad-B dismisses ONLY the topmost overlay.
    let any_open = st.modal_open
        || st.picker.open
        || st.mounted_display_confirm.is_some()
        || st.mounted_creative_confirm.is_some();
    if any_open && !crate::world_state::is_local_loading_screen() {
        let esc_down = unsafe {
            get_live_gworld(g)
                .and_then(|w| get_primary_player_controller(g, w))
                .is_some_and(|pc| {
                    is_input_key_down(g, pc, "Escape")
                        || is_input_key_down(g, pc, "Gamepad_FaceButton_Right")
                })
        };
        if esc_down && !st.esc_was_down {
            st.esc_was_down = true;
            if st.mounted_display_confirm.is_some() && modal_stack::is_topmost(ModalId::ConfirmDialog) {
                crate::graphics::revert_display_change();
                unsafe { unmount_display_confirm(g, &mut st) };
            } else if st.mounted_creative_confirm.is_some() && modal_stack::is_topmost(ModalId::ConfirmDialog) {
                unsafe { unmount_creative_confirm(g, &mut st) };
            } else if st.modal_open && modal_stack::is_topmost(ModalId::CommunityPatch) {
                unsafe { unmount_modal(g, &mut st) };
            } else if st.picker.open && modal_stack::is_topmost(ModalId::DecoPicker) {
                unsafe { unmount_picker(g, &mut st) };
            }
        } else if !esc_down {
            st.esc_was_down = false;
        }
    }
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    catch_unwind(AssertUnwindSafe(|| pe_inner(obj, func, parms))).unwrap_or(false)
}

fn pe_inner(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    if obj.is_null() || func.is_null() { return false; }
    let Some(g) = GLOBALS.get().copied() else { return false };
    let fn_id = unsafe { (*(func as *const UObject)).name_private.comparison_index };
    if fn_id == 0 { return false; }

    // Save-Pollution Guard for mod-owned Options rows.
    let upd_id = UI_FNAME_IDS.update_user_option.load(core::sync::atomic::Ordering::Relaxed);
    let save_id = UI_FNAME_IDS.apply_and_save.load(core::sync::atomic::Ordering::Relaxed);
    if (upd_id != 0 && fn_id == upd_id) || (save_id != 0 && fn_id == save_id) {
        let obj_idx = unsafe { (*(obj as *mut UObject)).internal_index };
        let (is_mod, row_active) = state_lock()
            .try_lock()
            .ok()
            .map(|st| (st.is_mod_button_index(obj_idx), st.mod_row_interaction))
            .unwrap_or((false, false));
        let hint = if !parms.is_null() {
            unsafe {
                let first_fname = *(parms as *const FName);
                lutt_ue5::global_name_pool(g).and_then(|p| p.resolve_name(first_fname))
            }
        } else {
            None
        };
        let fn_name = if fn_id == upd_id { "UpdateUserOptionWithNewValue" } else { "ApplyAndSaveResult" };
        if should_suppress_mod_user_option_save(fn_name, is_mod, row_active, hint.as_deref()) {
            return true;
        }
    }

    let is_click = [
        UI_FNAME_IDS.handle_btn_clicked.load(core::sync::atomic::Ordering::Relaxed),
        UI_FNAME_IDS.bp_on_clicked.load(core::sync::atomic::Ordering::Relaxed),
        UI_FNAME_IDS.on_clicked.load(core::sync::atomic::Ordering::Relaxed),
    ]
    .iter()
    .any(|&id| id != 0 && id == fn_id);
    if !is_click {
        let is_txt = [
            UI_FNAME_IDS.on_text_changed.load(core::sync::atomic::Ordering::Relaxed),
            UI_FNAME_IDS.on_text_committed.load(core::sync::atomic::Ordering::Relaxed),
        ]
        .iter()
        .any(|&id| id != 0 && id == fn_id);
        if is_txt {
            sync_text_inputs(g, obj as *mut UObject);
        }
        return false;
    }

    let obj_idx = unsafe { (*(obj as *mut UObject)).internal_index };
    let Ok(mut st) = state_lock().try_lock() else { return false };
    let matched_action = find_clicked_action(g, &st, obj_idx);
    let Some(action) = matched_action else { return false };

    let now_ms = crate::world_state::now_unix_ms();
    let tick = st.tick_counter;
    if !st.click_dedup.should_accept(obj_idx, tick, now_ms) {
        return true;
    }
    if !st.modal_open {
        if let QolAction::SwitchTab(tab) = action {
            st.pending_open_tab = Some(tab.min(TAB_LABELS.len() - 1));
            st.pending_close_modal = false;
            logger::info("UI_QOL", &format!("entry_button_clicked open_tab={tab} obj_idx={obj_idx}"));
            return true;
        }
    }
    sync_all_drafts_locked(g, &mut st);
    st.mod_row_interaction = true;
    let effect = execute_action(&mut st, action);
    st.mod_row_interaction = false;

    unsafe {
        if let Some(world) = get_live_gworld(g) {
            let sfx = match action {
                QolAction::SwitchTab(_) => SFX_TAB,
                QolAction::CloseModal | QolAction::PickerClose => SFX_CLOSE,
                _ => SFX_CLICK,
            };
            play_wwise_sfx(g, world, sfx);
        }
        apply_effect(g, &mut st, effect);
    }
    true
}

fn find_clicked_action(g: &EngineGlobals, st: &QolUiState, obj_idx: i32) -> Option<QolAction> {
    let matches_weak = |w: FWeakObjectPtr| unsafe {
        resolve_weak(g, w).is_some_and(|p| (*p).internal_index == obj_idx)
    };
    if let Some(d) = &st.mounted_display_confirm {
        if matches_weak(d.keep_btn) { return Some(QolAction::DisplayConfirmKeep); }
        if matches_weak(d.revert_btn) { return Some(QolAction::DisplayConfirmRevert); }
    }
    if let Some(c) = &st.mounted_creative_confirm {
        if matches_weak(c.yes_btn) { return Some(QolAction::ConfirmCreativeOptInEnable); }
        if matches_weak(c.no_btn) { return Some(QolAction::CancelCreativeOptInPrompt); }
    }
    if let Some(m) = &st.mounted_modal {
        if let Some((_, act)) = m.buttons.iter().find(|(w, _)| matches_weak(*w)) {
            return Some(*act);
        }
    }
    if let Some(p) = &st.mounted_picker {
        if let Some((_, act)) = p.buttons.iter().find(|(w, _)| matches_weak(*w)) {
            return Some(*act);
        }
    }
    if st.injected_buttons.iter().any(|b| matches_weak(b.btn)) {
        return Some(QolAction::SwitchTab(0));
    }
    None
}

fn sync_text_inputs(g: &EngineGlobals, obj: *mut UObject) {
    let Ok(mut st) = state_lock().try_lock() else { return };
    let obj_idx = unsafe { (*obj).internal_index };
    let mut picker_changed = false;
    unsafe {
        if let Some(p) = &st.mounted_picker {
            if resolve_weak(g, p.search_box).is_some_and(|tb| (*tb).internal_index == obj_idx) {
                if let Some(text) = get_editable_text_box_text(g, obj) {
                    if text != st.picker.query {
                        st.picker.query = text;
                        st.picker.page = 0;
                        picker_changed = true;
                    }
                }
            }
        }
        sync_all_drafts_locked(g, &mut st);
        if picker_changed {
            st.refresh_picker_data();
            rebuild_picker(g, &mut st);
        }
    }
}

fn sync_all_drafts_locked(g: &EngineGlobals, st: &mut QolUiState) {
    unsafe {
        if let Some(m) = &st.mounted_modal {
            if let Some(tb) = resolve_weak(g, m.bp_input) {
                if let Some(t) = get_editable_text_box_text(g, tb) { st.bp_draft = t; }
            }
            if let Some(tb) = resolve_weak(g, m.prof_input) {
                if let Some(t) = get_editable_text_box_text(g, tb) { st.prof_draft = t; }
            }
        }
    }
}

unsafe fn apply_effect(g: &EngineGlobals, st: &mut QolUiState, effect: ActionEffect) {
    match effect {
        ActionEffect::None => {}
        ActionEffect::RebuildModal => if st.modal_open { rebuild_modal(g, st, false); },
        ActionEffect::CloseModal => unmount_modal(g, st),
        ActionEffect::OpenDisplayConfirm => {
            let secs = crate::graphics::pending_display_revert_secs().unwrap_or(modal::DISPLAY_CONFIRM_DEFAULT_SECS);
            mount_display_confirm(g, st, secs);
        }
        ActionEffect::CloseDisplayConfirm => {
            unmount_display_confirm(g, st);
            if st.modal_open { rebuild_modal(g, st, false); }
        }
        ActionEffect::OpenCreativeConfirm => mount_creative_confirm(g, st),
        ActionEffect::CloseCreativeConfirm => {
            unmount_creative_confirm(g, st);
            if st.modal_open { rebuild_modal(g, st, false); }
        }
        ActionEffect::TogglePicker => {
            if st.picker.open { unmount_picker(g, st); } else { st.refresh_picker_data(); rebuild_picker(g, st); }
        }
        ActionEffect::RebuildPicker => if st.picker.open { rebuild_picker(g, st); },
        ActionEffect::ClosePicker => unmount_picker(g, st),
    }
}

fn build_tab_controls(st: &QolUiState) -> (Vec<ControlItem>, bool) {
    let cfg = qol_snapshot();
    let creative = creative_snapshot();
    let tainted = is_active_profile_creative_tainted();
    let mut bp_rect = None;
    let mut prof_rect = None;
    match st.active_tab {
        0 => {
            let cvars = crate::graphics::cvar_matrix_snapshot().len();
            (tab_display::build_controls(&cfg, st.pending_mode, st.pending_res_idx, cvars), false)
        }
        1 => (
            tab_visuals_audio::build_controls(
                &cfg, st.photo, crate::hud_reticle::is_hud_hidden(), crate::camera_photo::photo_mode_active(),
            ),
            false,
        ),
        2 => (
            tab_deco_saves::build_controls(
                &cfg, &st.cached_blueprints, st.bp_page, &mut bp_rect,
                &st.cached_profiles, st.prof_page, &mut prof_rect,
                st.cached_backups, !crate::world_state::is_in_playable_world(),
            ),
            false,
        ),
        3 => {
            let reason = if tainted {
                Some("creative tools used on this slot")
            } else if crate::flight::was_flight_used_in_current_zone() {
                Some("flight used in this zone")
            } else {
                None
            };
            (tab_fixes::build_controls(&cfg, &st.cached_achievements, reason), false)
        }
        _ => (
            tab_creative::build_controls(
                &creative, crate::time_of_day::current_preset(),
                crate::flight::current_flight_mode(), tainted,
            ),
            !creative.solo_creative_opt_in,
        ),
    }
}

unsafe fn rebuild_modal(g: &EngineGlobals, st: &mut QolUiState, play_open_sfx: bool) {
    let Some(world) = get_live_gworld(g) else { return };
    let Some(pc) = get_primary_player_controller(g, world) else { return };
    if let Some(prev) = st.mounted_modal.take() {
        if let Some(root) = resolve_weak(g, prev.root) { let _ = remove_from_parent(g, root); }
    }
    let (controls, right_dimmed) = build_tab_controls(st);
    let active_slot = qol_snapshot().saves.active_solo_profile;
    let footer = if is_active_profile_creative_tainted() {
        format!("Slot: {active_slot} (Creative)")
    } else {
        format!("Slot: {active_slot} (Vanilla)")
    };
    if let Some(mounted) = mount_qol_modal(
        g, world, pc, &mut st.textures, st.active_tab, &st.status_msg, &footer,
        &controls, &st.bp_draft, &st.prof_draft, right_dimmed,
    ) {
        st.mounted_modal = Some(mounted);
        st.modal_open = true;
        st.esc_was_down = true;
        modal_stack::push_modal(ModalId::CommunityPatch);
        if play_open_sfx { play_wwise_sfx(g, world, SFX_OPEN); }
    }
}

unsafe fn unmount_modal(g: &EngineGlobals, st: &mut QolUiState) {
    if let Some(prev) = st.mounted_modal.take() {
        if let Some(root) = resolve_weak(g, prev.root) { let _ = remove_from_parent(g, root); }
    }
    st.modal_open = false;
    modal_stack::remove_modal(ModalId::CommunityPatch);
    let _ = flush_player_pressed_keys(g);
    if let Some(world) = get_live_gworld(g) { play_wwise_sfx(g, world, SFX_CLOSE); }
}

unsafe fn rebuild_picker(g: &EngineGlobals, st: &mut QolUiState) {
    let Some(world) = get_live_gworld(g) else { return };
    let Some(pc) = get_primary_player_controller(g, world) else { return };
    if let Some(prev) = st.mounted_picker.take() {
        if let Some(root) = resolve_weak(g, prev.root) { let _ = remove_from_parent(g, root); }
    }
    if let Some(mounted) = mount_picker_drawer(g, world, pc, &mut st.textures, &st.picker) {
        st.mounted_picker = Some(mounted);
        st.picker.open = true;
        st.esc_was_down = true;
        modal_stack::push_modal(ModalId::DecoPicker);
    }
}

unsafe fn unmount_picker(g: &EngineGlobals, st: &mut QolUiState) {
    if let Some(prev) = st.mounted_picker.take() {
        if let Some(root) = resolve_weak(g, prev.root) { let _ = remove_from_parent(g, root); }
    }
    st.picker.open = false;
    modal_stack::remove_modal(ModalId::DecoPicker);
    let _ = flush_player_pressed_keys(g);
}

unsafe fn mount_display_confirm(g: &EngineGlobals, st: &mut QolUiState, secs: f32) {
    let Some(world) = get_live_gworld(g) else { return };
    let Some(pc) = get_primary_player_controller(g, world) else { return };
    unmount_display_confirm(g, st);
    if let Some(dlg) = mount_display_confirm_overlay(g, world, pc, secs) {
        st.mounted_display_confirm = Some(dlg);
        st.esc_was_down = true;
        modal_stack::push_modal(ModalId::ConfirmDialog);
    }
}

unsafe fn unmount_display_confirm(g: &EngineGlobals, st: &mut QolUiState) {
    if let Some(prev) = st.mounted_display_confirm.take() {
        if let Some(root) = resolve_weak(g, prev.root) { let _ = remove_from_parent(g, root); }
    }
    if st.mounted_creative_confirm.is_none() {
        modal_stack::remove_modal(ModalId::ConfirmDialog);
    }
}

unsafe fn mount_creative_confirm(g: &EngineGlobals, st: &mut QolUiState) {
    let Some(world) = get_live_gworld(g) else { return };
    let Some(pc) = get_primary_player_controller(g, world) else { return };
    unmount_creative_confirm(g, st);
    if let Some(dlg) = mount_night_sky_confirm_dialog(
        g, world, pc,
        "Enable Creative Tools?",
        "This creates a backup ZIP first and pauses automatic achievement repair on this save slot.",
        "Back Up & Enable",
        "Cancel",
        false,
    ) {
        st.mounted_creative_confirm = Some(dlg);
        st.esc_was_down = true;
        modal_stack::push_modal(ModalId::ConfirmDialog);
    }
}

unsafe fn unmount_creative_confirm(g: &EngineGlobals, st: &mut QolUiState) {
    if let Some(prev) = st.mounted_creative_confirm.take() {
        if let Some(root) = resolve_weak(g, prev.root) { let _ = remove_from_parent(g, root); }
    }
    if st.mounted_display_confirm.is_none() {
        modal_stack::remove_modal(ModalId::ConfirmDialog);
    }
}

pub fn shutdown() {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(mut st) = state_lock().lock() {
            if let Some(g) = GLOBALS.get().copied() {
                unsafe {
                    unmount_creative_confirm(g, &mut st);
                    unmount_display_confirm(g, &mut st);
                    unmount_picker(g, &mut st);
                    unmount_modal(g, &mut st);
                }
            }
            st.textures.clear();
            st.injected_owners.clear();
            st.injected_buttons.clear();
        }
        logger::info("UI_QOL", "shutdown complete");
    }));
}

fn check_no_overlap(label: &str, rects: &[(&str, Rect)]) -> Result<(), String> {
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            if rects[i].1.overlaps(rects[j].1) {
                return Err(format!("{label}: '{}' overlaps '{}'", rects[i].0, rects[j].0));
            }
        }
    }
    Ok(())
}

/// Validates chrome, all 5 tabs, display confirm overlay, and decoration picker drawer bounds.
pub fn audit_qol_modal_layout() -> Result<(), String> {
    let safe = safe_bounds_rect();
    for a in QOL_MODAL_AUDIT_RECTS {
        if !a.rect.is_garland_safe() || !safe.contains_rect(a.rect) {
            return Err(format!("chrome rect '{}' outside garland-safe 166..1632 x 122..890: {:?}", a.name, a.rect));
        }
    }
    let chrome: Vec<(&str, Rect)> = QOL_MODAL_AUDIT_RECTS.iter().map(|a| (a.name, a.rect)).collect();
    check_no_overlap("chrome", &chrome)?;

    // Display confirm overlay
    let confirm_items = [
        ("confirm_title", DISPLAY_CONFIRM_TITLE),
        ("confirm_body", DISPLAY_CONFIRM_BODY),
        ("confirm_keep", DISPLAY_CONFIRM_KEEP_BTN),
        ("confirm_revert", DISPLAY_CONFIRM_REVERT_BTN),
        ("confirm_hint", DISPLAY_CONFIRM_HINT),
    ];
    if !DISPLAY_CONFIRM_CARD.is_garland_safe() {
        return Err("display confirm card outside garland-safe bounds".to_string());
    }
    for (n, r) in confirm_items {
        if !DISPLAY_CONFIRM_CARD.contains_rect(r) || !r.is_garland_safe() {
            return Err(format!("confirm item '{n}' outside card/safe bounds"));
        }
    }
    check_no_overlap("display_confirm", &confirm_items)?;

    // All 5 tabs (populated with worst-case sample rows).
    let cfg = lutt_qol_schema::QolConfig::default();
    let mut creative = lutt_qol_schema::CreativeConfig::default();
    let mut bp_rect = None;
    let mut prof_rect = None;
    let blueprints = vec!["roof_wrap".into(), "garden_arch".into(), "market_trim".into(), "extra".into()];
    let mut catalog = SoloProfileCatalog::default();
    for i in 1..=5 {
        catalog.profiles.push(lutt_qol_schema::SoloProfileEntry {
            id: format!("slot_{i}"), display_name: format!("Slot {i}"), ..Default::default()
        });
    }
    let achs = vec![
        AchievementRepairStatus { id: "10-coins", title: "Big Spender", state: "240 / 300" },
        AchievementRepairStatus { id: "07-finish", title: "Town Complete", state: "In progress" },
        AchievementRepairStatus { id: "03-maze", title: "Maze Visitor", state: "Watching" },
        AchievementRepairStatus { id: "04-garden", title: "Secret Garden", state: "Watching" },
    ];
    for tab in 0..TAB_LABELS.len() {
        let items = match tab {
            0 => tab_display::build_controls(&cfg, FullscreenPref::Borderless, 3, 31),
            1 => tab_visuals_audio::build_controls(&cfg, PhotoUiState::default(), false, true),
            2 => tab_deco_saves::build_controls(&cfg, &blueprints, 0, &mut bp_rect, &catalog, 0, &mut prof_rect, 4, true),
            3 => tab_fixes::build_controls(&cfg, &achs, None),
            _ => {
                creative.solo_creative_opt_in = false;
                tab_creative::build_controls(&creative, lutt_qol_schema::TimeOfDayPreset::Auto, lutt_qol_schema::FlightMode::Off, false)
            }
        };
        let mut left_r = Vec::new();
        let mut right_r = Vec::new();
        for it in &items {
            if !it.rect.is_garland_safe() {
                return Err(format!("tab {tab} control '{}' outside safe bounds: {:?}", it.id, it.rect));
            }
            let owner = if it.card_side == 0 { BODY_LEFT_CARD } else { BODY_RIGHT_CARD };
            if !owner.contains_rect(it.rect) {
                return Err(format!("tab {tab} control '{}' escapes card {:?}", it.id, owner));
            }
            if it.card_side == 0 { left_r.push((it.id, it.rect)); } else { right_r.push((it.id, it.rect)); }
            if it.label.contains('\u{2014}') {
                return Err(format!("tab {tab} control '{}' contains disallowed text: {}", it.id, it.label));
            }
        }
        check_no_overlap(&format!("tab_{tab}_left"), &left_r)?;
        check_no_overlap(&format!("tab_{tab}_right"), &right_r)?;
    }

    // Also verify tab 4 in unlocked creative state.
    creative.solo_creative_opt_in = true;
    let cr_unlocked = tab_creative::build_controls(
        &creative,
        lutt_qol_schema::TimeOfDayPreset::Night,
        lutt_qol_schema::FlightMode::Rgb,
        true,
    );
    let mut cr_l = Vec::new();
    let mut cr_r = Vec::new();
    for it in &cr_unlocked {
        if !it.rect.is_garland_safe() {
            return Err(format!("unlocked creative '{}' outside safe bounds", it.id));
        }
        let owner = if it.card_side == 0 { BODY_LEFT_CARD } else { BODY_RIGHT_CARD };
        if !owner.contains_rect(it.rect) {
            return Err(format!("unlocked creative '{}' escapes card", it.id));
        }
        if it.card_side == 0 { cr_l.push((it.id, it.rect)); } else { cr_r.push((it.id, it.rect)); }
    }
    check_no_overlap("tab_4_unlocked_left", &cr_l)?;
    check_no_overlap("tab_4_unlocked_right", &cr_r)?;

    // Deco picker drawer
    if !PICKER_PANEL_RECT.is_garland_safe() {
        return Err("deco picker panel outside garland-safe bounds".to_string());
    }
    let picker_rects: Vec<(&str, Rect)> = all_picker_interactive_rects().into_iter().map(|a| (a.name, a.rect)).collect();
    for (n, r) in &picker_rects {
        if !PICKER_PANEL_RECT.contains_rect(*r) || !r.is_garland_safe() {
            return Err(format!("picker rect '{n}' outside panel/safe bounds: {:?}", r));
        }
    }
    check_no_overlap("deco_picker", &picker_rects)?;
    let mut empty_recent_rows = Vec::new();
    for (sel, fav) in deco_picker_drawer::item_row_rects_for(false) {
        if !PICKER_PANEL_RECT.contains_rect(sel) || !PICKER_PANEL_RECT.contains_rect(fav) {
            return Err("empty-recent picker row outside panel".to_string());
        }
        empty_recent_rows.push(("sel", sel));
        empty_recent_rows.push(("fav", fav));
    }
    empty_recent_rows.push(("prev", deco_picker_drawer::PICKER_PREV_RECT));
    empty_recent_rows.push(("next", deco_picker_drawer::PICKER_NEXT_RECT));
    check_no_overlap("deco_picker_empty_recent", &empty_recent_rows)?;
    Ok(())
}

#[cfg(test)]
fn label_is_clean(label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    let mp_word = ["multi", "player"].concat();
    let co_word = ["co", "op"].concat();
    !lower.contains(&mp_word) && !lower.contains(&co_word) && !label.contains('\u{2014}')
}

/// Panics if any modal, tab, confirm overlay, or picker rect violates garland bounds or overlaps.
pub fn verify_qol_modal_garland_safety() {
    if let Err(err) = audit_qol_modal_layout() {
        panic!("QoL modal layout audit failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qol_modal_garland_safety() {
        verify_qol_modal_garland_safety();
    }

    #[test]
    fn creative_tab_dims_right_card_until_opt_in() {
        let locked = tab_creative::build_controls(
            &lutt_qol_schema::CreativeConfig::default(),
            lutt_qol_schema::TimeOfDayPreset::Auto,
            lutt_qol_schema::FlightMode::Off,
            false,
        );
        let right_actions: Vec<_> = locked.iter().filter(|i| i.card_side == 1 && i.id.starts_with("cr_") && i.id != "cr_right_hdr" && i.id != "cr_lock_banner").collect();
        assert!(!right_actions.is_empty());
        assert!(right_actions.iter().all(|i| i.action == QolAction::None));

        let mut unlocked_cfg = lutt_qol_schema::CreativeConfig::default();
        unlocked_cfg.solo_creative_opt_in = true;
        let unlocked = tab_creative::build_controls(
            &unlocked_cfg,
            lutt_qol_schema::TimeOfDayPreset::Night,
            lutt_qol_schema::FlightMode::Gold,
            true,
        );
        assert!(unlocked.iter().any(|i| i.action == QolAction::GrantCoins(1000)));
        assert!(unlocked.iter().any(|i| i.action == QolAction::SetFlightMode(lutt_qol_schema::FlightMode::Rgb)));
    }

    #[test]
    fn confirm_countdown_formats_plainly() {
        assert_eq!(modal::format_confirm_countdown(14.2), "Reverting in 15s unless you choose Keep Settings.");
        assert_eq!(modal::format_confirm_countdown(0.0), "Reverting in 0s unless you choose Keep Settings.");
    }

    #[test]
    fn tab_labels_are_clean_and_creative_is_last() {
        assert_eq!(TAB_LABELS.len(), 5);
        assert!(TAB_LABELS[modal::TAB_CREATIVE_INDEX].contains("CREATIVE"));
        for lbl in TAB_LABELS {
            assert!(label_is_clean(lbl));
        }
    }
}
