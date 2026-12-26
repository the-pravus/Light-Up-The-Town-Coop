//! UE 5.4.4 UMG mounting helpers for the 5-tab modal, 15s confirm dialog, and menu buttons.

use std::collections::HashMap;

use lutt_ue5::{slate_visibility, text_justify, EngineGlobals, FLinearColor, FWeakObjectPtr, UObject};

use crate::runtime::logger;
use crate::ui_core::pause_coordinator;
use crate::ui_core::registry::ue_ui::{
    add_active_tab_accent, add_child_to_canvas, add_child_to_panel, add_label,
    add_night_sky_button, add_night_sky_card, add_to_viewport, add_version_badge,
    add_wrapped_label, construct_widget_in_tree, create_user_widget, ensure_rooted_texture,
    ensure_widget_tree, find_fn_on_obj, find_live_objects_by_classes, find_or_load_class,
    get_viewport_size, is_widget_active_in_viewport, make_weak, mount_night_sky_shell,
    read_obj_prop, resolve_weak, set_border_color, set_button_colors, set_button_label,
    set_canvas_slot_full_stretch, set_editable_text_box_text, set_image_color, set_image_texture,
    set_modal_button_opacity, set_text_block, set_widget_render_opacity, set_widget_visibility,
    style_editable_text_box, wrap_design_canvas_scale_to_fit, write_obj_prop, DynParams,
};
use crate::ui_core::registry::{
    color_coral, color_mint, darken_linear, linear_from_rgba, ButtonStyleCache,
    COLOR_CARD_ELEVATED, COLOR_DIVIDER, COLOR_INPUT_BG, COLOR_PILL_ACTIVE_DARK,
    COLOR_PILL_INACTIVE, COLOR_SKY_BLUE, COLOR_TEXT_CREAM, COLOR_TEXT_ESPRESSO,
    COLOR_TEXT_STARLIGHT, COLOR_TEXT_SUBTITLE, COLOR_TEXT_WARM_GOLD, COLOR_TWILIGHT_CARD,
};

use super::modal::{
    control_colors, format_confirm_countdown, tab_accent_color, ControlItem, ControlKind,
    QolAction, BODY_LEFT_CARD, BODY_RIGHT_CARD, CLOSE_BTN_RECT, CONFIRM_Z_ORDER,
    DISPLAY_CONFIRM_BODY, DISPLAY_CONFIRM_CARD, DISPLAY_CONFIRM_HINT, DISPLAY_CONFIRM_KEEP_BTN,
    DISPLAY_CONFIRM_REVERT_BTN, DISPLAY_CONFIRM_TITLE, FOOTER_HINT_RECT, FOOTER_STATE_RECT,
    HEADER_STATUS_RECT, HEADER_TITLE_RECT, MODAL_Z_ORDER, TAB_CREATIVE_INDEX, TAB_DIVIDER_RECT,
    TAB_LABELS, TAB_RECTS, VERSION_BADGE_RECT,
};

pub struct MountedModal {
    pub root: FWeakObjectPtr,
    pub buttons: Vec<(FWeakObjectPtr, QolAction)>,
    pub bp_input: FWeakObjectPtr,
    pub prof_input: FWeakObjectPtr,
}

pub struct MountedDisplayConfirm {
    pub root: FWeakObjectPtr,
    pub body_label: FWeakObjectPtr,
    pub keep_btn: FWeakObjectPtr,
    pub revert_btn: FWeakObjectPtr,
}

pub struct InjectedEntryButton {
    pub btn: FWeakObjectPtr,
    pub owner: FWeakObjectPtr,
    pub style_cache: ButtonStyleCache,
    pub is_options_menu: bool,
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn mount_qol_modal(
    g: &EngineGlobals,
    world: *mut UObject,
    pc: *mut UObject,
    textures: &mut HashMap<String, FWeakObjectPtr>,
    active_tab: usize,
    status_text: &str,
    footer_state: &str,
    controls: &[ControlItem],
    bp_draft: &str,
    prof_draft: &str,
    right_card_dimmed: bool,
) -> Option<MountedModal> {
    let (modal, wt, inner) = mount_night_sky_shell(g, world, pc, textures, MODAL_Z_ORDER)?;
    let mut buttons = Vec::with_capacity(controls.len() + 8);
    let mut bp_input = FWeakObjectPtr::INVALID;
    let mut prof_input = FWeakObjectPtr::INVALID;

    // Header
    let _ = add_label(
        g, wt, inner, "COMMUNITY PATCH SETTINGS",
        HEADER_TITLE_RECT.x, HEADER_TITLE_RECT.y, HEADER_TITLE_RECT.w, 30.0,
        COLOR_TEXT_WARM_GOLD, 21.0, true, text_justify::LEFT,
    );
    let edition = crate::bridge::host_bridge().edition();
    let data_dir = crate::bridge::host_bridge().data_dir_name();
    let _ = add_label(
        g, wt, inner, modal_subtitle_for_edition(edition),
        HEADER_TITLE_RECT.x, HEADER_TITLE_RECT.y + 30.0, HEADER_TITLE_RECT.w, 20.0,
        COLOR_TEXT_SUBTITLE, 12.0, false, text_justify::LEFT,
    );
    if !status_text.is_empty() {
        let _ = add_label(
            g, wt, inner, status_text,
            HEADER_STATUS_RECT.x, HEADER_STATUS_RECT.y, HEADER_STATUS_RECT.w, HEADER_STATUS_RECT.h,
            COLOR_TEXT_STARLIGHT, 12.5, false, text_justify::RIGHT,
        );
    }
    let ver = format!("v{}", crate::bridge::host_bridge().mod_version());
    add_version_badge(
        g, wt, inner,
        VERSION_BADGE_RECT.x, VERSION_BADGE_RECT.y, VERSION_BADGE_RECT.w, VERSION_BADGE_RECT.h,
        &ver,
    );
    if let Some(b) = add_night_sky_button(
        g, world, pc, wt, inner, "X  CLOSE",
        CLOSE_BTN_RECT.x, CLOSE_BTN_RECT.y, CLOSE_BTN_RECT.w, CLOSE_BTN_RECT.h,
        COLOR_PILL_INACTIVE, COLOR_TEXT_STARLIGHT, 12.5,
    ) {
        buttons.push((b.btn, QolAction::CloseModal));
    }

    // Tabs 0..3 Sky-Blue, divider, Tab 4 Warm-Gold
    for (idx, r) in TAB_RECTS.iter().enumerate() {
        let active = idx == active_tab;
        let is_creative = idx == TAB_CREATIVE_INDEX;
        let (bg, fg) = if active {
            if is_creative {
                (COLOR_TEXT_WARM_GOLD, COLOR_TEXT_ESPRESSO)
            } else {
                (COLOR_SKY_BLUE, COLOR_TEXT_CREAM)
            }
        } else if is_creative {
            (COLOR_PILL_ACTIVE_DARK, COLOR_TEXT_WARM_GOLD)
        } else {
            (COLOR_PILL_INACTIVE, COLOR_TEXT_STARLIGHT)
        };
        if let Some(b) = add_night_sky_button(g, world, pc, wt, inner, TAB_LABELS[idx], r.x, r.y, r.w, r.h, bg, fg, 12.5) {
            buttons.push((b.btn, QolAction::SwitchTab(idx)));
        }
        if active {
            add_active_tab_accent(g, wt, inner, r.x, r.y, r.w, r.h);
        }
    }
    if let Some(div) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
        set_border_color(g, div, COLOR_DIVIDER);
        set_widget_visibility(g, div, slate_visibility::HIT_TEST_INVISIBLE);
        let _ = add_child_to_canvas(g, inner, div, TAB_DIVIDER_RECT.x, TAB_DIVIDER_RECT.y, TAB_DIVIDER_RECT.w, TAB_DIVIDER_RECT.h);
    }

    // Left and right cards
    add_night_sky_card(
        g, wt, inner,
        BODY_LEFT_CARD.x, BODY_LEFT_CARD.y, BODY_LEFT_CARD.w, BODY_LEFT_CARD.h,
        COLOR_TWILIGHT_CARD, true,
    );
    let right_fill = if right_card_dimmed {
        FLinearColor { a: 0.62, ..COLOR_TWILIGHT_CARD }
    } else {
        COLOR_TWILIGHT_CARD
    };
    add_night_sky_card(
        g, wt, inner,
        BODY_RIGHT_CARD.x, BODY_RIGHT_CARD.y, BODY_RIGHT_CARD.w, BODY_RIGHT_CARD.h,
        right_fill, true,
    );

    // Controls
    let tab_tint = tab_accent_color(active_tab);
    for item in controls {
        let r = item.rect;
        let opacity = if item.dimmed { 0.42 } else { 1.0 };
        match item.kind {
            ControlKind::SectionHeader => {
                let mut tx = r.x;
                if let Some(icon_id) = item.icon_id {
                    if let Some(png) = lutt_assets::icon_png(icon_id) {
                        let key = format!("ui_icon:{icon_id}");
                        if let Some(tex) = ensure_rooted_texture(g, world, textures, &key, png) {
                            if let Some(img) = construct_widget_in_tree(g, wt, "/Script/UMG.Image") {
                                set_image_texture(g, img, tex);
                                set_image_color(g, img, tab_tint);
                                set_widget_visibility(g, img, slate_visibility::HIT_TEST_INVISIBLE);
                                let _ = add_child_to_canvas(g, inner, img, r.x, r.y + 4.0, 24.0, 24.0);
                                tx += 32.0;
                            }
                        }
                    }
                }
                let _ = add_label(g, wt, inner, &item.label, tx, r.y, (r.right() - tx).max(40.0), r.h, tab_tint, item.font_size, true, text_justify::LEFT);
            }
            ControlKind::Label => {
                if let Some(tb) = add_label(g, wt, inner, &item.label, r.x, r.y, r.w, r.h, COLOR_TEXT_STARLIGHT, item.font_size, false, text_justify::LEFT) {
                    if item.dimmed { set_widget_render_opacity(g, tb, opacity); }
                }
            }
            ControlKind::WrappedNote => {
                if let Some(tb) = add_wrapped_label(g, wt, inner, &item.label, r.x, r.y, r.w, r.h, COLOR_TEXT_SUBTITLE, item.font_size, false, text_justify::LEFT) {
                    if item.dimmed { set_widget_render_opacity(g, tb, opacity); }
                }
            }
            ControlKind::Divider => {
                if let Some(d) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
                    set_border_color(g, d, COLOR_DIVIDER);
                    set_widget_visibility(g, d, slate_visibility::HIT_TEST_INVISIBLE);
                    let _ = add_child_to_canvas(g, inner, d, r.x, r.y, r.w, r.h);
                }
            }
            ControlKind::Badge => {
                let (bg, fg) = control_colors(item.kind);
                if let Some(b) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
                    set_border_color(g, b, bg);
                    set_widget_visibility(g, b, slate_visibility::HIT_TEST_INVISIBLE);
                    let _ = add_child_to_canvas(g, inner, b, r.x, r.y, r.w, r.h);
                    if item.dimmed { set_widget_render_opacity(g, b, opacity); }
                }
                if let Some(tb) = add_label(g, wt, inner, &item.label, r.x + 4.0, r.y, (r.w - 8.0).max(8.0), r.h, fg, 12.0, true, text_justify::CENTER) {
                    if item.dimmed { set_widget_render_opacity(g, tb, opacity); }
                }
            }
            ControlKind::TextInput => {
                if let Some(tb) = construct_widget_in_tree(g, wt, "/Script/UMG.EditableTextBox") {
                    let seed = if item.id == "bp_input" { bp_draft } else { prof_draft };
                    style_editable_text_box(g, tb, COLOR_INPUT_BG, COLOR_TEXT_CREAM, &item.label);
                    if !seed.is_empty() {
                        let _ = set_editable_text_box_text(g, tb, seed);
                    }
                    let _ = add_child_to_canvas(g, inner, tb, r.x, r.y, r.w, r.h);
                    let w = make_weak(g, tb);
                    if item.id == "bp_input" { bp_input = w; } else if item.id == "prof_input" { prof_input = w; }
                }
            }
            ControlKind::ReticlePreview { color } => {
                if let Some(bg) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
                    set_border_color(g, bg, COLOR_CARD_ELEVATED);
                    set_widget_visibility(g, bg, slate_visibility::HIT_TEST_INVISIBLE);
                    let _ = add_child_to_canvas(g, inner, bg, r.x, r.y, r.w, r.h);
                }
                let tint = linear_from_rgba(color.linear_rgba(), Some(1.0));
                if let Some(asset_id) = item.icon_id {
                    if let Some(png) = lutt_assets::reticle_png(asset_id) {
                        let key = format!("reticle:{asset_id}");
                        if let Some(tex) = ensure_rooted_texture(g, world, textures, &key, png) {
                            if let Some(img) = construct_widget_in_tree(g, wt, "/Script/UMG.Image") {
                                set_image_texture(g, img, tex);
                                set_image_color(g, img, tint);
                                set_widget_visibility(g, img, slate_visibility::HIT_TEST_INVISIBLE);
                                let _ = add_child_to_canvas(g, inner, img, r.x + 3.0, r.y + 3.0, (r.w - 6.0).max(8.0), (r.h - 6.0).max(8.0));
                            }
                        }
                    }
                } else {
                    // Vanilla reticle uses the game dot; draw a matching tinted dot indicator so the swatch never appears empty.
                    let _ = add_label(g, wt, inner, "\u{2022}", r.x, r.y, r.w, r.h, tint, 20.0, true, text_justify::CENTER);
                }
            }
            ControlKind::Button | ControlKind::Toggle { .. } | ControlKind::AccentButton | ControlKind::GoldButton | ControlKind::DimmedButton => {
                let (bg, fg) = control_colors(item.kind);
                if let Some(btn) = add_night_sky_button(g, world, pc, wt, inner, &item.label, r.x, r.y, r.w, r.h, bg, fg, item.font_size) {
                    if item.dimmed { set_modal_button_opacity(g, &btn, opacity); }
                    if item.action != QolAction::None {
                        buttons.push((btn.btn, item.action));
                    }
                }
            }
        }
    }

    // Footer
    let footer_hint = modal_footer_hint_for_dir(data_dir);
    let _ = add_label(
        g, wt, inner, &footer_hint,
        FOOTER_HINT_RECT.x, FOOTER_HINT_RECT.y, FOOTER_HINT_RECT.w, FOOTER_HINT_RECT.h,
        COLOR_TEXT_SUBTITLE, 12.0, false, text_justify::LEFT,
    );
    let _ = add_label(
        g, wt, inner, footer_state,
        FOOTER_STATE_RECT.x, FOOTER_STATE_RECT.y, FOOTER_STATE_RECT.w, FOOTER_STATE_RECT.h,
        COLOR_TEXT_WARM_GOLD, 12.0, true, text_justify::RIGHT,
    );

    Some(MountedModal { root: make_weak(g, modal), buttons, bp_input, prof_input })
}

/// Returns the edition-appropriate subtitle for the Night-Sky Settings modal.
pub fn modal_subtitle_for_edition(edition: crate::bridge::ModEdition) -> &'static str {
    match edition {
        crate::bridge::ModEdition::CommunityPatch => {
            "Standalone display, audio, decorating, fix, and creative options"
        }
        crate::bridge::ModEdition::Coop => {
            "Co-op & solo display, audio, decorating, fix, and creative options"
        }
    }
}

/// Returns the edition-appropriate footer hint path for the Night-Sky Settings modal.
pub fn modal_footer_hint_for_dir(data_dir: &str) -> String {
    format!("Changes save to {data_dir}/qol.toml. Press Esc or B to close.")
}

pub unsafe fn mount_display_confirm_overlay(
    g: &EngineGlobals,
    world: *mut UObject,
    pc: *mut UObject,
    secs_left: f32,
) -> Option<MountedDisplayConfirm> {
    let plain_cls = find_or_load_class(g, "/Script/UMG.UserWidget");
    let modal = create_user_widget(g, world, plain_cls, pc)?;
    let wt = ensure_widget_tree(g, modal)?;
    let root_canvas = construct_widget_in_tree(g, wt, "/Script/UMG.CanvasPanel")?;
    if let Some(existing) = read_obj_prop(g, wt, "RootWidget") {
        if add_child_to_panel(g, existing, root_canvas).is_none() {
            let _ = write_obj_prop(g, wt, "RootWidget", root_canvas);
        }
    } else {
        let _ = write_obj_prop(g, wt, "RootWidget", root_canvas);
    }
    if let Some(scrim) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
        set_border_color(g, scrim, FLinearColor { r: 0.012, g: 0.018, b: 0.048, a: 0.72 });
        set_widget_visibility(g, scrim, slate_visibility::VISIBLE);
        if let Some(slot) = add_child_to_canvas(g, root_canvas, scrim, 0.0, 0.0, 1920.0, 1080.0) {
            let _ = set_canvas_slot_full_stretch(g, slot);
        }
    }
    let design = wrap_design_canvas_scale_to_fit(g, wt, root_canvas);
    let c = DISPLAY_CONFIRM_CARD;
    if let Some(rim) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
        set_border_color(g, rim, COLOR_DIVIDER);
        set_widget_visibility(g, rim, slate_visibility::HIT_TEST_INVISIBLE);
        let _ = add_child_to_canvas(g, design, rim, c.x - 2.0, c.y - 2.0, c.w + 4.0, c.h + 4.0);
    }
    add_night_sky_card(g, wt, design, c.x, c.y, c.w, c.h, FLinearColor { r: 0.032, g: 0.055, b: 0.135, a: 0.96 }, true);
    let _ = add_wrapped_label(g, wt, design, "Keep display settings?", DISPLAY_CONFIRM_TITLE.x, DISPLAY_CONFIRM_TITLE.y, DISPLAY_CONFIRM_TITLE.w, DISPLAY_CONFIRM_TITLE.h, COLOR_TEXT_WARM_GOLD, 21.0, true, text_justify::CENTER);
    let body_msg = format_confirm_countdown(secs_left);
    let body_tb = add_wrapped_label(g, wt, design, &body_msg, DISPLAY_CONFIRM_BODY.x, DISPLAY_CONFIRM_BODY.y, DISPLAY_CONFIRM_BODY.w, DISPLAY_CONFIRM_BODY.h, COLOR_TEXT_STARLIGHT, 14.5, false, text_justify::CENTER);
    let keep = add_night_sky_button(g, world, pc, wt, design, "Keep Settings", DISPLAY_CONFIRM_KEEP_BTN.x, DISPLAY_CONFIRM_KEEP_BTN.y, DISPLAY_CONFIRM_KEEP_BTN.w, DISPLAY_CONFIRM_KEEP_BTN.h, color_mint(0.92), COLOR_TEXT_ESPRESSO, 15.0)?;
    let revert = add_night_sky_button(g, world, pc, wt, design, "Revert Now", DISPLAY_CONFIRM_REVERT_BTN.x, DISPLAY_CONFIRM_REVERT_BTN.y, DISPLAY_CONFIRM_REVERT_BTN.w, DISPLAY_CONFIRM_REVERT_BTN.h, color_coral(0.92), COLOR_TEXT_CREAM, 15.0)?;
    let _ = add_label(g, wt, design, "Press Esc or B to revert immediately", DISPLAY_CONFIRM_HINT.x, DISPLAY_CONFIRM_HINT.y, DISPLAY_CONFIRM_HINT.w, DISPLAY_CONFIRM_HINT.h, COLOR_TEXT_SUBTITLE, 12.0, false, text_justify::CENTER);
    if !add_to_viewport(g, modal, CONFIRM_Z_ORDER) {
        return None;
    }
    Some(MountedDisplayConfirm {
        root: make_weak(g, modal),
        body_label: body_tb.map(|p| make_weak(g, p)).unwrap_or(FWeakObjectPtr::INVALID),
        keep_btn: keep.btn,
        revert_btn: revert.btn,
    })
}

pub unsafe fn update_display_confirm_text(g: &EngineGlobals, dlg: &MountedDisplayConfirm, secs_left: f32) {
    if let Some(tb) = resolve_weak(g, dlg.body_label) {
        let _ = set_text_block(g, tb, &format_confirm_countdown(secs_left));
    }
}

/// Inject `"community patch"` into live `Widget_Pause_C` and `UI_Options_C` widgets.
/// Leaves `W_MainMenu_C` untouched.
unsafe fn try_set_canvas_slot_zorder(g: &EngineGlobals, widget: *mut UObject, z_order: i32) {
    if let Some(slot) = read_obj_prop(g, widget, "Slot") {
        if let Some(set_z) = find_fn_on_obj(g, slot, "SetZOrder") {
            let mut p = DynParams::new();
            if p.write_prop(g, set_z, "InZOrder", z_order) {
                let _ = p.call(g, slot, set_z);
            }
        }
    }
}

unsafe fn find_child_canvas_in_panel(g: &EngineGlobals, panel: *mut UObject) -> Option<*mut UObject> {
    let pool = lutt_ue5::global_name_pool(g)?;
    let get_count = find_fn_on_obj(g, panel, "GetChildrenCount")?;
    let get_at = find_fn_on_obj(g, panel, "GetChildAt")?;
    let mut pc = DynParams::new();
    if pc.call(g, panel, get_count).is_err() {
        return None;
    }
    let count = pc.read_prop::<i32>(g, get_count, "ReturnValue").unwrap_or(0).clamp(0, 16);
    for i in 0..count {
        let mut pa = DynParams::new();
        if pa.write_prop(g, get_at, "Index", i) && pa.call(g, panel, get_at).is_ok() {
            if let Some(child) = pa.read_prop::<*mut UObject>(g, get_at, "ReturnValue") {
                if !child.is_null() && !(*child).class_private.is_null() {
                    let cls = pool.resolve_name((*(*child).class_private).base.base.base.name_private).unwrap_or_default();
                    if cls == "CanvasPanel" {
                        return Some(child);
                    }
                    if cls == "Overlay" {
                        return Some(child);
                    }
                }
            }
        }
    }
    None
}

unsafe fn set_overlay_slot_fill(g: &EngineGlobals, slot: *mut UObject) -> (bool, bool, String) {
    let slot_cls = if !slot.is_null() && !(*slot).class_private.is_null() {
        lutt_ue5::global_name_pool(g)
            .and_then(|pool| pool.resolve_name((*(*slot).class_private).base.base.base.name_private))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let h_ok = if let Some(fh) = find_fn_on_obj(g, slot, "SetHorizontalAlignment") {
        let mut p = DynParams::new();
        p.write_prop::<u8>(g, fh, "InHorizontalAlignment", 0u8) && p.call(g, slot, fh).is_ok()
    } else {
        false
    };
    let v_ok = if let Some(fv) = find_fn_on_obj(g, slot, "SetVerticalAlignment") {
        let mut p = DynParams::new();
        p.write_prop::<u8>(g, fv, "InVerticalAlignment", 0u8) && p.call(g, slot, fv).is_ok()
    } else {
        false
    };
    (h_ok, v_ok, slot_cls)
}

unsafe fn mount_options_launcher(
    g: &EngineGlobals,
    world: *mut UObject,
    pc: *mut UObject,
    owner: *mut UObject,
) -> Option<(FWeakObjectPtr, String, String)> {
    let pool = lutt_ue5::global_name_pool(g)?;
    let wt = read_obj_prop(g, owner, "WidgetTree")?;
    let root = read_obj_prop(g, wt, "RootWidget")?;
    if root.is_null() || (*root).class_private.is_null() {
        return None;
    }
    let root_cls = pool.resolve_name((*(*root).class_private).base.base.base.name_private).unwrap_or_default();

    let (host_canvas, mode): (*mut UObject, String) = if root_cls == "CanvasPanel" {
        let ov = construct_widget_in_tree(g, wt, "/Script/UMG.CanvasPanel")?;
        set_widget_visibility(g, ov, slate_visibility::SELF_HIT_TEST_INVISIBLE);
        if let Some(slot) = add_child_to_canvas(g, root, ov, 0.0, 0.0, 1920.0, 1080.0) {
            let _ = set_canvas_slot_full_stretch(g, slot);
        }
        try_set_canvas_slot_zorder(g, ov, 50);
        (ov, "root_canvas".to_string())
    } else if root_cls == "Overlay" {
        let ov = construct_widget_in_tree(g, wt, "/Script/UMG.CanvasPanel")?;
        set_widget_visibility(g, ov, slate_visibility::SELF_HIT_TEST_INVISIBLE);
        let slot = add_child_to_panel(g, root, ov)?;
        let (h_ok, v_ok, slot_cls) = set_overlay_slot_fill(g, slot);
        (ov, format!("root_overlay(slot={slot_cls},h={h_ok},v={v_ok})"))
    } else if let Some(inner_panel) = find_child_canvas_in_panel(g, root) {
        let inner_cls = pool.resolve_name((*(*inner_panel).class_private).base.base.base.name_private).unwrap_or_default();
        let ov = construct_widget_in_tree(g, wt, "/Script/UMG.CanvasPanel")?;
        set_widget_visibility(g, ov, slate_visibility::SELF_HIT_TEST_INVISIBLE);
        if inner_cls == "CanvasPanel" {
            if let Some(slot) = add_child_to_canvas(g, inner_panel, ov, 0.0, 0.0, 1920.0, 1080.0) {
                let _ = set_canvas_slot_full_stretch(g, slot);
            }
            try_set_canvas_slot_zorder(g, ov, 50);
            (ov, "child_canvas".to_string())
        } else {
            let slot = add_child_to_panel(g, inner_panel, ov)?;
            let (h_ok, v_ok, slot_cls) = set_overlay_slot_fill(g, slot);
            (ov, format!("child_overlay(slot={slot_cls},h={h_ok},v={v_ok})"))
        }
    } else {
        logger::info("UI_QOL", &format!("options_launcher_skipped root_cls={root_cls}"));
        return None;
    };

    let design = wrap_design_canvas_scale_to_fit(g, wt, host_canvas);
    // Lower open area of the right description card on UI_Options_C across Graphics/Sound/Controls tabs.
    let bx = 1548.0;
    let by = 824.0;
    let bw = 286.0;
    let bh = 52.0;
    if let Some(rim) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
        set_border_color(g, rim, COLOR_PILL_ACTIVE_DARK);
        set_widget_visibility(g, rim, slate_visibility::HIT_TEST_INVISIBLE);
        let _ = add_child_to_canvas(g, design, rim, bx - 2.0, by - 2.0, bw + 4.0, bh + 4.0);
    }
    let btn = add_night_sky_button(
        g, world, pc, wt, design, "community patch",
        bx, by, bw, bh,
        COLOR_SKY_BLUE, COLOR_TEXT_CREAM, 14.5,
    )?;
    if let Some(btn_ptr) = resolve_weak(g, btn.btn) {
        set_widget_visibility(g, btn_ptr, slate_visibility::VISIBLE);
    }
    Some((btn.btn, mode, root_cls))
}

pub unsafe fn try_inject_entry_buttons(
    g: &EngineGlobals,
    world: *mut UObject,
    pc: *mut UObject,
    injected_owners: &mut Vec<FWeakObjectPtr>,
    injected_buttons: &mut Vec<InjectedEntryButton>,
) {
    // Prune destroyed buttons and re-apply label/colors if Blueprint reset Pause buttons.
    injected_buttons.retain_mut(|entry| {
        let Some(btn) = resolve_weak(g, entry.btn) else { return false };
        let Some(owner) = resolve_weak(g, entry.owner) else { return false };
        if entry.is_options_menu || !is_widget_active_in_viewport(g, owner) { return true; }
        let base = COLOR_SKY_BLUE;
        let shadow = darken_linear(base, 0.55);
        if entry.style_cache.mark_if_dirty(btn as usize, "community patch", base, shadow, Some(COLOR_TEXT_ESPRESSO)) {
            let _ = set_button_label(g, btn, "community patch", Some(COLOR_TEXT_ESPRESSO));
            set_button_colors(g, btn, base, shadow);
        }
        true
    });

    let Some(pool) = lutt_ue5::global_name_pool(g) else { return };
    let vp_h = get_viewport_size(g, pc).map(|s| s[1] as i32).unwrap_or(1080);

    for owner in find_live_objects_by_classes(g, &["Widget_Pause_C", "UI_Options_C"]) {
        if !is_widget_active_in_viewport(g, owner) { continue; }
        let class_name = pool
            .resolve_name((*(*owner).class_private).base.base.base.name_private)
            .unwrap_or_default();
        let is_options = class_name == "UI_Options_C";
        let owner_weak = make_weak(g, owner);
        if owner_weak.is_explicitly_null() || injected_owners.contains(&owner_weak) { continue; }

        if is_options {
            let Some((btn_weak, mode, root_cls)) = mount_options_launcher(g, world, pc, owner) else {
                continue;
            };
            let base = COLOR_SKY_BLUE;
            let shadow = darken_linear(base, 0.55);
            injected_owners.push(owner_weak);
            injected_buttons.push(InjectedEntryButton {
                btn: btn_weak,
                owner: owner_weak,
                style_cache: ButtonStyleCache::recorded(0, "community patch", base, shadow, Some(COLOR_TEXT_CREAM)),
                is_options_menu: true,
            });
            logger::info(
                "UI_QOL",
                &format!("entry_button_injected class=UI_Options_C mode={mode} root_cls={root_cls}"),
            );
            continue;
        }

        pause_coordinator::set_active_pause_widget(owner as usize);
        if !pause_coordinator::is_pause_community_patch_ready(owner as usize) {
            continue;
        }
        let ref_btn = read_obj_prop(g, owner, "button_options")
            .or_else(|| read_obj_prop(g, owner, "button_save"));
        let Some(ref_btn) = ref_btn else { continue };
        let Some(get_parent) = find_fn_on_obj(g, ref_btn, "GetParent") else { continue };
        let mut gp = DynParams::new();
        if gp.call(g, ref_btn, get_parent).is_err() { continue; }
        let Some(parent_panel) = gp.read_prop::<*mut UObject>(g, get_parent, "ReturnValue") else { continue };
        if parent_panel.is_null() { continue; }
        let Some(new_btn) = create_user_widget(g, world, (*ref_btn).class_private, pc) else { continue };
        let Some(slot) = add_child_to_panel(g, parent_panel, new_btn) else { continue };

        let (applied_sz, ref_sz, slot_pad) =
            pause_coordinator::configure_pause_button_slot(g, ref_btn, slot, vp_h);
        logger::info(
            "UI_QOL",
            &format!(
                "pause_slot_configured btn=community_patch vp_h={vp_h} pad_top={slot_pad} size=({:.2},rule={}) ref_size={ref_sz:?}",
                applied_sz.value, applied_sz.size_rule
            ),
        );
        pause_coordinator::mark_community_patch_injected(owner as usize);

        let base = COLOR_SKY_BLUE;
        let shadow = darken_linear(base, 0.55);
        let _ = set_button_label(g, new_btn, "community patch", Some(COLOR_TEXT_ESPRESSO));
        set_button_colors(g, new_btn, base, shadow);
        pause_coordinator::compact_pause_menu_layout(g, owner, parent_panel, ref_btn, vp_h);
        let has_set_colors = find_fn_on_obj(g, new_btn, "SetButtonColors").is_some();
        let has_text_widget = read_obj_prop(g, new_btn, "TextWidget").is_some();
        let btn_cls_name = pool
            .resolve_name((*(*new_btn).class_private).base.base.base.name_private)
            .unwrap_or_default();
        let btn_weak = make_weak(g, new_btn);
        injected_owners.push(owner_weak);
        injected_buttons.push(InjectedEntryButton {
            btn: btn_weak,
            owner: owner_weak,
            style_cache: ButtonStyleCache::recorded(new_btn as usize, "community patch", base, shadow, Some(COLOR_TEXT_ESPRESSO)),
            is_options_menu: false,
        });
        logger::info(
            "UI_QOL",
            &format!("entry_button_injected class={class_name} btn_cls={btn_cls_name} has_set_colors={has_set_colors} has_text_widget={has_text_widget}"),
        );
        crate::input::remap_ui::try_inject_pause_menu_now(g);
    }
}
