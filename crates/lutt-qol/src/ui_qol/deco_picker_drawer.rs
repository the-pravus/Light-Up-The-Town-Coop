//! Right-docked mouse and scroll decoration picker drawer (`X=1220..1580, Y=140..780`).

use std::collections::HashMap;

use lutt_ue5::{EngineGlobals, FLinearColor, FWeakObjectPtr, UObject};

use crate::deco_qol::PickerEntry;
use crate::ui_core::registry::ue_ui::{
    add_child_to_canvas, add_child_to_panel, add_label, add_night_sky_button, add_night_sky_card,
    add_to_viewport, construct_widget_in_tree, create_user_widget, ensure_rooted_texture,
    ensure_widget_tree, find_or_load_class, make_weak, read_obj_prop, set_border_color,
    set_button_transparent, set_canvas_slot_full_stretch, set_editable_text_box_text,
    set_image_color, set_image_texture, set_widget_render_opacity, set_widget_visibility,
    style_editable_text_box, suppress_generic_button_internal_text,
    wrap_design_canvas_scale_to_fit, write_obj_prop,
};
use crate::ui_core::registry::{
    COLOR_CARD_ELEVATED, COLOR_DIVIDER, COLOR_INPUT_BG, COLOR_PILL_INACTIVE, COLOR_SKY_BLUE,
    COLOR_TEXT_CREAM, COLOR_TEXT_ESPRESSO, COLOR_TEXT_STARLIGHT, COLOR_TEXT_SUBTITLE,
    COLOR_TEXT_WARM_GOLD, PATH_BUTTON_GENERIC,
};
use lutt_ue5::{slate_visibility, text_justify};

use super::modal::{AuditRect, QolAction, Rect, PICKER_Z_ORDER};

pub const PICKER_PANEL_RECT: Rect = Rect::new(1220.0, 140.0, 360.0, 640.0);
pub const PICKER_TITLE_RECT: Rect = Rect::new(1264.0, 154.0, 218.0, 32.0);
pub const PICKER_CLOSE_RECT: Rect = Rect::new(1494.0, 154.0, 70.0, 32.0);
pub const PICKER_SEARCH_RECT: Rect = Rect::new(1236.0, 194.0, 264.0, 34.0);
pub const PICKER_CLEAR_RECT: Rect = Rect::new(1508.0, 194.0, 56.0, 34.0);
pub const PICKER_RECENT_HDR_RECT: Rect = Rect::new(1236.0, 274.0, 328.0, 18.0);
pub const PICKER_PREV_RECT: Rect = Rect::new(1236.0, 732.0, 74.0, 34.0);
pub const PICKER_PAGE_RECT: Rect = Rect::new(1316.0, 732.0, 168.0, 34.0);
pub const PICKER_NEXT_RECT: Rect = Rect::new(1490.0, 732.0, 74.0, 34.0);

pub const PICKER_CATEGORIES: &[&str] = &["", "String", "Wall", "Roof", "Tree"];
pub const PICKER_CATEGORY_LABELS: &[&str] = &["All", "String", "Wall", "Roof", "Tree"];
pub const PICKER_ROWS_PER_PAGE: usize = 8;
pub const PICKER_MAX_RECENT: usize = 8;

pub const DECO_PICKER_AUDIT_RECTS: &[AuditRect] = &[
    AuditRect { name: "picker_title", rect: PICKER_TITLE_RECT },
    AuditRect { name: "picker_close", rect: PICKER_CLOSE_RECT },
    AuditRect { name: "picker_search", rect: PICKER_SEARCH_RECT },
    AuditRect { name: "picker_clear", rect: PICKER_CLEAR_RECT },
    AuditRect { name: "picker_recent_hdr", rect: PICKER_RECENT_HDR_RECT },
    AuditRect { name: "picker_prev", rect: PICKER_PREV_RECT },
    AuditRect { name: "picker_page", rect: PICKER_PAGE_RECT },
    AuditRect { name: "picker_next", rect: PICKER_NEXT_RECT },
];

pub fn category_pill_rects() -> [Rect; 6] {
    let widths = [52.0, 62.0, 52.0, 52.0, 52.0, 42.0];
    let mut out = [Rect::new(0.0, 0.0, 0.0, 0.0); 6];
    let mut x = 1236.0;
    for (i, w) in widths.iter().enumerate() {
        out[i] = Rect::new(x, 236.0, *w, 30.0);
        x += *w + 3.0;
    }
    out
}

pub fn recent_chip_rects() -> [Rect; PICKER_MAX_RECENT] {
    let mut out = [Rect::new(0.0, 0.0, 0.0, 0.0); PICKER_MAX_RECENT];
    for i in 0..PICKER_MAX_RECENT {
        let col = (i % 4) as f64;
        let row = (i / 4) as f64;
        out[i] = Rect::new(1236.0 + col * 83.0, 294.0 + row * 26.0, 78.0, 22.0);
    }
    out
}

pub fn item_row_rects_for(has_recent: bool) -> [(Rect, Rect); PICKER_ROWS_PER_PAGE] {
    let mut out = [(Rect::new(0.0, 0.0, 0.0, 0.0), Rect::new(0.0, 0.0, 0.0, 0.0)); PICKER_ROWS_PER_PAGE];
    let (base_y, step_y) = if has_recent { (354.0, 46.0) } else { (284.0, 52.0) };
    for i in 0..PICKER_ROWS_PER_PAGE {
        let y = base_y + (i as f64) * step_y;
        out[i] = (Rect::new(1236.0, y, 280.0, 42.0), Rect::new(1522.0, y, 42.0, 42.0));
    }
    out
}

pub fn item_row_rects() -> [(Rect, Rect); PICKER_ROWS_PER_PAGE] {
    item_row_rects_for(true)
}

pub fn all_picker_interactive_rects() -> Vec<AuditRect> {
    let mut v = DECO_PICKER_AUDIT_RECTS.to_vec();
    for (i, r) in category_pill_rects().iter().enumerate() {
        v.push(AuditRect {
            name: if i == 5 { "picker_fav_pill" } else { "picker_cat_pill" },
            rect: *r,
        });
    }
    for r in recent_chip_rects() {
        v.push(AuditRect { name: "picker_recent_chip", rect: r });
    }
    for (sel, fav) in item_row_rects() {
        v.push(AuditRect { name: "picker_item_sel", rect: sel });
        v.push(AuditRect { name: "picker_item_fav", rect: fav });
    }
    v
}

#[derive(Debug, Clone)]
pub struct PickerState {
    pub open: bool,
    pub query: String,
    pub category_idx: usize,
    pub favorites_only: bool,
    pub page: usize,
    pub cached_items: Vec<PickerEntry>,
    pub cached_recent: Vec<String>,
}

impl Default for PickerState {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            category_idx: 0,
            favorites_only: false,
            page: 0,
            cached_items: Vec::new(),
            cached_recent: Vec::new(),
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize, suffix: &str) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(suffix.chars().count());
    let mut out: String = s.chars().take(keep).collect();
    out.push_str(suffix);
    out
}

pub struct MountedPicker {
    pub root: FWeakObjectPtr,
    pub scrim_btn: FWeakObjectPtr,
    pub search_box: FWeakObjectPtr,
    pub buttons: Vec<(FWeakObjectPtr, QolAction)>,
}

/// Builds the right-docked decoration picker at Z=115 with a full-screen hit-testable scrim
/// that blocks clicks from leaking through to the world.
pub unsafe fn mount_picker_drawer(
    g: &EngineGlobals,
    world: *mut UObject,
    pc: *mut UObject,
    textures: &mut HashMap<String, FWeakObjectPtr>,
    state: &PickerState,
) -> Option<MountedPicker> {
    let plain_cls = crate::ui_core::registry::ue_ui::find_or_load_class(g, "/Script/UMG.UserWidget");
    let modal = create_user_widget(g, world, plain_cls, pc)?;
    let wt = ensure_widget_tree(g, modal)?;
    let root_canvas = construct_widget_in_tree(g, wt, "/Script/UMG.CanvasPanel")?;
    if let Some(existing_root) = read_obj_prop(g, wt, "RootWidget") {
        if add_child_to_panel(g, existing_root, root_canvas).is_none() {
            let _ = write_obj_prop(g, wt, "RootWidget", root_canvas);
        }
    } else {
        let _ = write_obj_prop(g, wt, "RootWidget", root_canvas);
    }

    let mut buttons = Vec::with_capacity(32);

    // Hit-testable translucent scrim catches stray clicks outside the drawer and closes it.
    // Must use UI_LUTT_Button_Generic_C so clicks route through ProcessEvent (HandleButtonClicked);
    // raw UMG.Button uses a native C++ multicast delegate that does not enter ProcessEvent.
    let mut scrim_btn = FWeakObjectPtr::INVALID;
    if let Some(scrim) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
        set_border_color(g, scrim, FLinearColor { r: 0.008, g: 0.014, b: 0.036, a: 0.28 });
        set_widget_visibility(g, scrim, slate_visibility::VISIBLE);
        if let Some(slot) = add_child_to_canvas(g, root_canvas, scrim, 0.0, 0.0, 1920.0, 1080.0) {
            let _ = set_canvas_slot_full_stretch(g, slot);
        }
    }
    let generic_cls = find_or_load_class(g, PATH_BUTTON_GENERIC);
    let scrim_widget = if !generic_cls.is_null() {
        create_user_widget(g, world, generic_cls, pc)
            .map(|b| {
                suppress_generic_button_internal_text(g, b);
                set_widget_render_opacity(g, b, 0.0);
                b
            })
            .or_else(|| {
                construct_widget_in_tree(g, wt, "/Script/UMG.Button").map(|b| {
                    set_button_transparent(g, b);
                    b
                })
            })
    } else {
        construct_widget_in_tree(g, wt, "/Script/UMG.Button").map(|b| {
            set_button_transparent(g, b);
            b
        })
    };
    if let Some(bg_btn) = scrim_widget {
        set_widget_visibility(g, bg_btn, slate_visibility::VISIBLE);
        if let Some(slot) = add_child_to_canvas(g, root_canvas, bg_btn, 0.0, 0.0, 1920.0, 1080.0) {
            let _ = set_canvas_slot_full_stretch(g, slot);
        }
        let w = make_weak(g, bg_btn);
        scrim_btn = w;
        buttons.push((w, QolAction::PickerClose));
    }

    let design = wrap_design_canvas_scale_to_fit(g, wt, root_canvas);
    let p = PICKER_PANEL_RECT;
    if let Some(rim) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
        set_border_color(g, rim, COLOR_DIVIDER);
        set_widget_visibility(g, rim, slate_visibility::HIT_TEST_INVISIBLE);
        let _ = add_child_to_canvas(g, design, rim, p.x - 2.0, p.y - 2.0, p.w + 4.0, p.h + 4.0);
    }
    // Click-sink border keeps empty panel margins from falling through to the scrim close button.
    if let Some(sink) = construct_widget_in_tree(g, wt, "/Script/UMG.Border") {
        set_border_color(g, sink, FLinearColor { r: 0.0, g: 0.0, b: 0.0, a: 0.0 });
        set_widget_visibility(g, sink, slate_visibility::VISIBLE);
        let _ = add_child_to_canvas(g, design, sink, p.x, p.y, p.w, p.h);
    }
    add_night_sky_card(
        g, wt, design, p.x, p.y, p.w, p.h,
        FLinearColor { r: 0.014, g: 0.026, b: 0.062, a: 0.94 },
        true,
    );

    let _ = add_label(
        g, wt, design, "DECORATION PICKER",
        PICKER_TITLE_RECT.x, PICKER_TITLE_RECT.y, PICKER_TITLE_RECT.w, PICKER_TITLE_RECT.h,
        COLOR_TEXT_WARM_GOLD, 15.0, true, text_justify::LEFT,
    );
    if let Some(b) = add_night_sky_button(
        g, world, pc, wt, design, "Close",
        PICKER_CLOSE_RECT.x, PICKER_CLOSE_RECT.y, PICKER_CLOSE_RECT.w, PICKER_CLOSE_RECT.h,
        COLOR_PILL_INACTIVE, COLOR_TEXT_STARLIGHT, 12.0,
    ) {
        buttons.push((b.btn, QolAction::PickerClose));
    }

    // Search input with icon hint.
    let mut search_box = FWeakObjectPtr::INVALID;
    if let Some(tb) = construct_widget_in_tree(g, wt, "/Script/UMG.EditableTextBox") {
        style_editable_text_box(g, tb, COLOR_INPUT_BG, COLOR_TEXT_CREAM, "Search decorations...");
        if !state.query.is_empty() {
            let _ = set_editable_text_box_text(g, tb, &state.query);
        }
        let _ = add_child_to_canvas(
            g, design, tb,
            PICKER_SEARCH_RECT.x, PICKER_SEARCH_RECT.y, PICKER_SEARCH_RECT.w, PICKER_SEARCH_RECT.h,
        );
        search_box = make_weak(g, tb);
    }
    if let Some(b) = add_night_sky_button(
        g, world, pc, wt, design, "Clear",
        PICKER_CLEAR_RECT.x, PICKER_CLEAR_RECT.y, PICKER_CLEAR_RECT.w, PICKER_CLEAR_RECT.h,
        COLOR_CARD_ELEVATED, COLOR_TEXT_SUBTITLE, 11.5,
    ) {
        buttons.push((b.btn, QolAction::PickerClearSearch));
    }

    let pills = category_pill_rects();
    for (i, r) in pills.iter().enumerate() {
        if i < PICKER_CATEGORY_LABELS.len() {
            let active = state.category_idx == i;
            let (bg, fg) = if active { (COLOR_SKY_BLUE, COLOR_TEXT_CREAM) } else { (COLOR_PILL_INACTIVE, COLOR_TEXT_STARLIGHT) };
            if let Some(b) = add_night_sky_button(g, world, pc, wt, design, PICKER_CATEGORY_LABELS[i], r.x, r.y, r.w, r.h, bg, fg, 11.0) {
                buttons.push((b.btn, QolAction::PickerSetCategory(i as u8)));
            }
        } else {
            let (bg, fg) = if state.favorites_only { (COLOR_TEXT_WARM_GOLD, COLOR_TEXT_ESPRESSO) } else { (COLOR_PILL_INACTIVE, COLOR_TEXT_WARM_GOLD) };
            if let Some(b) = add_night_sky_button(g, world, pc, wt, design, "\u{2605}", r.x, r.y, r.w, r.h, bg, fg, 13.0) {
                buttons.push((b.btn, QolAction::PickerToggleFavorites));
            }
        }
    }

    let has_recent = !state.cached_recent.is_empty();
    if has_recent {
        let _ = add_label(
            g, wt, design, "RECENT",
            PICKER_RECENT_HDR_RECT.x, PICKER_RECENT_HDR_RECT.y, PICKER_RECENT_HDR_RECT.w, PICKER_RECENT_HDR_RECT.h,
            COLOR_TEXT_SUBTITLE, 10.5, true, text_justify::LEFT,
        );
        let chips = recent_chip_rects();
        for (i, r) in chips.iter().enumerate() {
            if let Some(style_id) = state.cached_recent.get(i) {
                let short = crate::catalog::decoration_pretty_name(style_id);
                let label = truncate_chars(&short, 10, "..");
                if let Some(b) = add_night_sky_button(g, world, pc, wt, design, &label, r.x, r.y, r.w, r.h, COLOR_CARD_ELEVATED, COLOR_TEXT_STARLIGHT, 9.5) {
                    buttons.push((b.btn, QolAction::PickerSelectRecent(i)));
                }
            }
        }
    }

    let total = state.cached_items.len();
    let pages = total.div_ceil(PICKER_ROWS_PER_PAGE).max(1);
    let cur = state.page.min(pages - 1);
    let start = cur * PICKER_ROWS_PER_PAGE;
    let rows = item_row_rects_for(has_recent);
    for (slot, (sel_r, fav_r)) in rows.iter().enumerate() {
        let idx = start + slot;
        if let Some(entry) = state.cached_items.get(idx) {
            let (bg, fg) = if entry.owned {
                (COLOR_CARD_ELEVATED, COLOR_TEXT_CREAM)
            } else {
                (COLOR_PILL_INACTIVE, COLOR_TEXT_SUBTITLE)
            };
            let title = truncate_chars(&entry.display_name, 26, "...");
            if let Some(b) = add_night_sky_button(g, world, pc, wt, design, &title, sel_r.x, sel_r.y, sel_r.w, sel_r.h, bg, fg, 11.5) {
                buttons.push((b.btn, QolAction::PickerSelectItem(idx)));
            }
            let (fbg, ffg) = if entry.favorite {
                (COLOR_TEXT_WARM_GOLD, COLOR_TEXT_ESPRESSO)
            } else {
                (COLOR_PILL_INACTIVE, COLOR_TEXT_SUBTITLE)
            };
            if let Some(b) = add_night_sky_button(g, world, pc, wt, design, "\u{2605}", fav_r.x, fav_r.y, fav_r.w, fav_r.h, fbg, ffg, 13.0) {
                buttons.push((b.btn, QolAction::PickerToggleFavItem(idx)));
            }
        } else if slot == 0 && total == 0 {
            let _ = add_label(
                g, wt, design, "No matching decorations found.",
                sel_r.x, sel_r.y, sel_r.w + 48.0, sel_r.h,
                COLOR_TEXT_SUBTITLE, 12.0, false, text_justify::CENTER,
            );
        }
    }

    // Optional small star icon on the left side of the header when texture upload succeeds.
    if let Some(png) = lutt_assets::icon_png("icon_star_fav") {
        if let Some(tex) = ensure_rooted_texture(g, world, textures, "ui_icon:icon_star_fav", png) {
            if let Some(img) = construct_widget_in_tree(g, wt, "/Script/UMG.Image") {
                set_image_texture(g, img, tex);
                set_image_color(g, img, COLOR_TEXT_WARM_GOLD);
                set_widget_visibility(g, img, slate_visibility::HIT_TEST_INVISIBLE);
                let _ = add_child_to_canvas(g, design, img, 1236.0, 159.0, 22.0, 22.0);
            }
        }
    }

    if let Some(b) = add_night_sky_button(
        g, world, pc, wt, design, "Prev",
        PICKER_PREV_RECT.x, PICKER_PREV_RECT.y, PICKER_PREV_RECT.w, PICKER_PREV_RECT.h,
        COLOR_PILL_INACTIVE, COLOR_TEXT_STARLIGHT, 11.5,
    ) {
        buttons.push((b.btn, QolAction::PickerPage(-1)));
    }
    let _ = add_label(
        g, wt, design, &format!("Page {}/{pages} ({total})", cur + 1),
        PICKER_PAGE_RECT.x, PICKER_PAGE_RECT.y, PICKER_PAGE_RECT.w, PICKER_PAGE_RECT.h,
        COLOR_TEXT_SUBTITLE, 11.5, false, text_justify::CENTER,
    );
    if let Some(b) = add_night_sky_button(
        g, world, pc, wt, design, "Next",
        PICKER_NEXT_RECT.x, PICKER_NEXT_RECT.y, PICKER_NEXT_RECT.w, PICKER_NEXT_RECT.h,
        COLOR_PILL_INACTIVE, COLOR_TEXT_STARLIGHT, 11.5,
    ) {
        buttons.push((b.btn, QolAction::PickerPage(1)));
    }

    if !add_to_viewport(g, modal, PICKER_Z_ORDER) {
        return None;
    }
    Some(MountedPicker {
        root: make_weak(g, modal),
        scrim_btn,
        search_box,
        buttons,
    })
}
