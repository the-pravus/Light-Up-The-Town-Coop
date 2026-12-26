//! Tab 2: Decoration helpers, blueprints, rolling save backups, and solo save slots.

use lutt_qol_schema::{QolConfig, SoloProfileCatalog};

use super::modal::{
    push_stepper_row, push_toggle_row, ControlItem, ControlKind, QolAction, Rect,
    BODY_LEFT_CARD, BODY_RIGHT_CARD,
};

pub const BLUEPRINTS_PER_PAGE: usize = 3;
pub const PROFILES_PER_PAGE: usize = 4;

pub fn build_controls(
    cfg: &QolConfig,
    blueprints: &[String],
    bp_page: usize,
    bp_input_rect_out: &mut Option<Rect>,
    catalog: &SoloProfileCatalog,
    prof_page: usize,
    prof_input_rect_out: &mut Option<Rect>,
    backup_count: usize,
    in_main_menu: bool,
) -> Vec<ControlItem> {
    let mut out = Vec::with_capacity(54);
    let left = BODY_LEFT_CARD;
    let right = BODY_RIGHT_CARD;

    // Left card: Decorating Tools & Blueprints
    out.push(ControlItem::header("deco_left_hdr", left, "DECORATING TOOLS & BLUEPRINTS", "icon_deco_saves", 0));
    let mut y = left.y + 54.0;
    out.push(ControlItem::button(
        "deco_open_picker",
        Rect::new(left.x + 18.0, y, left.w - 36.0, 36.0),
        "Open Decoration Picker Drawer",
        QolAction::OpenDecoPicker,
        0,
        ControlKind::AccentButton,
    ));
    y += 44.0;
    let step = 36.0;
    let h = 30.0;
    push_toggle_row(&mut out, left, 0, y, h, "deco_drawer_on", "Allow Picker Drawer", cfg.deco_qol.picker_drawer_enabled, QolAction::ToggleDecoDrawerEnabled, false);
    y += step;
    push_toggle_row(&mut out, left, 0, y, h, "deco_scroll_t", "Scroll Cable Tension", cfg.deco_qol.scroll_cable_tension, QolAction::ToggleScrollCableTension, false);
    y += step;
    push_toggle_row(&mut out, left, 0, y, h, "deco_flush", "Flush Wall Align", cfg.deco_qol.flush_wall_align, QolAction::ToggleFlushWallAlign, false);
    y += step;
    push_toggle_row(&mut out, left, 0, y, h, "deco_rot90", "Quick 90-Degree Rotate", cfg.deco_qol.quick_rotate_90_enabled, QolAction::ToggleQuickRotate90, false);
    y += step;
    push_stepper_row(&mut out, left, 0, y, h, "deco_bulb", "Bulb Density", &format!("{:.1}x", cfg.deco_qol.bulb_density_multiplier), QolAction::StepBulbDensity(-1), QolAction::StepBulbDensity(1), false);
    y += step + 4.0;

    let q4w = (left.w - 36.0 - 18.0) / 4.0;
    out.push(ControlItem::button("deco_redo", Rect::new(left.x + 18.0, y, q4w, 30.0), "Redo", QolAction::DecoRedo, 0, ControlKind::Button));
    out.push(ControlItem::button("deco_rp", Rect::new(left.x + 18.0 + q4w + 6.0, y, q4w, 30.0), "Pitch 90", QolAction::DecoRotate90(0), 0, ControlKind::Button));
    out.push(ControlItem::button("deco_ry", Rect::new(left.x + 18.0 + (q4w + 6.0) * 2.0, y, q4w, 30.0), "Yaw 90", QolAction::DecoRotate90(1), 0, ControlKind::Button));
    out.push(ControlItem::button("deco_rr", Rect::new(left.x + 18.0 + (q4w + 6.0) * 3.0, y, q4w, 30.0), "Roll 90", QolAction::DecoRotate90(2), 0, ControlKind::Button));
    y += 36.0;
    let hw = (left.w - 36.0 - 8.0) * 0.5;
    out.push(ControlItem::button("deco_tight", Rect::new(left.x + 18.0, y, hw, 28.0), "Tighter Cable (-)", QolAction::DecoTension(-10), 0, ControlKind::Button));
    out.push(ControlItem::button("deco_loose", Rect::new(left.x + 18.0 + hw + 8.0, y, hw, 28.0), "Looser Cable (+)", QolAction::DecoTension(10), 0, ControlKind::Button));
    y += 38.0;

    out.push(ControlItem::label("bp_hdr", Rect::new(left.x + 18.0, y, left.w - 36.0, 22.0), "Saved Blueprints", 0, 13.0));
    y += 26.0;
    let bp_input = Rect::new(left.x + 18.0, y, left.w - 36.0 - 168.0, 32.0);
    *bp_input_rect_out = Some(bp_input);
    out.push(ControlItem {
        id: "bp_input",
        rect: bp_input,
        kind: ControlKind::TextInput,
        label: "Blueprint name...".to_string(),
        action: QolAction::None,
        icon_id: None,
        font_size: 12.5,
        card_side: 0,
        dimmed: false,
    });
    out.push(ControlItem::button("bp_save", Rect::new(bp_input.right() + 8.0, y, 160.0, 32.0), "Save Blueprint", QolAction::SaveBlueprint, 0, ControlKind::AccentButton));
    y += 38.0;

    let bp_pages = blueprints.len().div_ceil(BLUEPRINTS_PER_PAGE).max(1);
    let bp_cur = bp_page.min(bp_pages - 1);
    let bp_start = bp_cur * BLUEPRINTS_PER_PAGE;
    for slot in 0..BLUEPRINTS_PER_PAGE {
        let idx = bp_start + slot;
        if let Some(slug) = blueprints.get(idx) {
            out.push(ControlItem::label("bp_row", Rect::new(left.x + 18.0, y, left.w - 36.0 - 108.0, 28.0), slug.clone(), 0, 12.5));
            out.push(ControlItem::button("bp_place", Rect::new(left.x + left.w - 18.0 - 100.0, y, 100.0, 28.0), "Place", QolAction::ImportBlueprint(idx), 0, ControlKind::Button));
        } else if slot == 0 && blueprints.is_empty() {
            out.push(ControlItem::note("bp_empty", Rect::new(left.x + 18.0, y, left.w - 36.0, 28.0), "No blueprints saved yet.", 0, false));
        }
        y += 32.0;
    }
    if bp_pages > 1 {
        let py = y + 4.0;
        out.push(ControlItem::button("bp_prev", Rect::new(left.x + 18.0, py, 90.0, 28.0), "Prev", QolAction::PageBlueprints(-1), 0, ControlKind::Button));
        out.push(ControlItem::label("bp_pg", Rect::new(left.x + 116.0, py, 160.0, 28.0), format!("Page {}/{bp_pages}", bp_cur + 1), 0, 12.0));
        out.push(ControlItem::button("bp_next", Rect::new(left.x + 284.0, py, 90.0, 28.0), "Next", QolAction::PageBlueprints(1), 0, ControlKind::Button));
    }

    // Right card: Rolling Backups & Solo Save Slots
    out.push(ControlItem::header("sav_right_hdr", right, "ROLLING BACKUPS & SAVE SLOTS", "icon_backup_clock", 1));
    let mut ry = right.y + 54.0;
    push_toggle_row(&mut out, right, 1, ry, 30.0, "bak_on", "Rolling Save Backups", cfg.saves.rolling_backup_enabled, QolAction::ToggleRollingBackups, false);
    ry += 38.0;
    push_stepper_row(&mut out, right, 1, ry, 30.0, "bak_int", "Backup Interval", &format!("{} min", cfg.saves.rolling_backup_interval_mins), QolAction::StepBackupInterval(-1), QolAction::StepBackupInterval(1), false);
    ry += 38.0;
    push_stepper_row(&mut out, right, 1, ry, 30.0, "bak_keep", "Keep Recent Backups", &format!("{}", cfg.saves.rolling_backup_keep_count), QolAction::StepBackupKeep(-1), QolAction::StepBackupKeep(1), false);
    ry += 40.0;
    out.push(ControlItem::button("bak_now", Rect::new(right.x + 18.0, ry, 230.0, 34.0), "Back Up Saves Now", QolAction::BackupNow, 1, ControlKind::AccentButton));
    out.push(ControlItem::label("bak_cnt", Rect::new(right.x + 260.0, ry, right.w - 278.0, 34.0), format!("{backup_count} backup archive(s) stored"), 1, 12.5));
    ry += 46.0;

    let slot_hdr = if in_main_menu {
        "Save Slots (switchable now)"
    } else {
        "Save Slots (return to Main Menu to switch)"
    };
    out.push(ControlItem::label("prof_hdr", Rect::new(right.x + 18.0, ry, right.w - 36.0, 22.0), slot_hdr, 1, 13.0));
    ry += 26.0;
    let p_input = Rect::new(right.x + 18.0, ry, right.w - 36.0 - 150.0, 32.0);
    *prof_input_rect_out = Some(p_input);
    out.push(ControlItem {
        id: "prof_input",
        rect: p_input,
        kind: ControlKind::TextInput,
        label: "New save slot name...".to_string(),
        action: QolAction::None,
        icon_id: None,
        font_size: 12.5,
        card_side: 1,
        dimmed: false,
    });
    out.push(ControlItem::button("prof_create", Rect::new(p_input.right() + 8.0, ry, 142.0, 32.0), "Create Slot", QolAction::CreateSoloProfile, 1, ControlKind::Button));
    ry += 40.0;

    let prof_pages = catalog.profiles.len().div_ceil(PROFILES_PER_PAGE).max(1);
    let prof_cur = prof_page.min(prof_pages - 1);
    let prof_start = prof_cur * PROFILES_PER_PAGE;
    for slot in 0..PROFILES_PER_PAGE {
        let idx = prof_start + slot;
        if let Some(entry) = catalog.profiles.get(idx) {
            let is_active = entry.id == catalog.active_profile_id;
            let tag = if entry.creative_tainted { " [Creative]" } else { "" };
            let name = format!("{}{tag}", entry.display_name);
            out.push(ControlItem::label("prof_row", Rect::new(right.x + 18.0, ry, right.w - 36.0 - 140.0, 32.0), name, 1, 12.5));
            let (lbl, kind) = if is_active {
                ("Active", ControlKind::Badge)
            } else if in_main_menu {
                ("Switch", ControlKind::Button)
            } else {
                ("Menu Only", ControlKind::DimmedButton)
            };
            let act = if is_active || !in_main_menu { QolAction::None } else { QolAction::SwitchSoloProfile(idx) };
            out.push(ControlItem::button("prof_sw", Rect::new(right.x + right.w - 18.0 - 132.0, ry, 132.0, 32.0), lbl, act, 1, kind));
        }
        ry += 38.0;
    }
    if prof_pages > 1 {
        out.push(ControlItem::button("prof_prev", Rect::new(right.x + 18.0, ry + 4.0, 90.0, 28.0), "Prev", QolAction::PageProfiles(-1), 1, ControlKind::Button));
        out.push(ControlItem::label("prof_pg", Rect::new(right.x + 116.0, ry + 4.0, 160.0, 28.0), format!("Page {}/{prof_pages}", prof_cur + 1), 1, 12.0));
        out.push(ControlItem::button("prof_next", Rect::new(right.x + 284.0, ry + 4.0, 90.0, 28.0), "Next", QolAction::PageProfiles(1), 1, ControlKind::Button));
    }

    out
}
