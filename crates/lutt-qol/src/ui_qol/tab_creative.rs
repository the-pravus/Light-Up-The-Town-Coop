//! Tab 4: Warm-Gold opt-in creative tools, time of day, and starlight flight.

use lutt_qol_schema::{CreativeConfig, FlightMode, TimeOfDayPreset};

use super::modal::{
    push_stepper_row, push_toggle_row, ControlItem, ControlKind, QolAction, Rect,
    BODY_LEFT_CARD, BODY_RIGHT_CARD,
};

pub fn build_controls(
    creative: &CreativeConfig,
    current_tod: TimeOfDayPreset,
    current_flight: FlightMode,
    profile_tainted: bool,
) -> Vec<ControlItem> {
    let mut out = Vec::with_capacity(42);
    let left = BODY_LEFT_CARD;
    let right = BODY_RIGHT_CARD;
    let unlocked = creative.solo_creative_opt_in;

    // Left card: Safety Gate & Time of Day
    out.push(ControlItem::header("cr_left_hdr", left, "CREATIVE SAFETY & TIME OF DAY", "icon_creative_star", 0));
    let mut y = left.y + 54.0;
    out.push(ControlItem::note(
        "cr_warn",
        Rect::new(left.x + 18.0, y, left.w - 36.0, 62.0),
        "Creative tools are off by default to keep normal saves untouched. Turning them on creates a backup ZIP first and pauses automatic achievement repair on this slot.",
        0,
        false,
    ));
    y += 72.0;

    let (opt_lbl, opt_kind) = if unlocked {
        ("Disable Creative Tools on This Slot", ControlKind::Button)
    } else {
        ("Enable Creative Tools (Backs Up Save First)", ControlKind::GoldButton)
    };
    out.push(ControlItem::button(
        "cr_opt_in",
        Rect::new(left.x + 18.0, y, left.w - 36.0, 38.0),
        opt_lbl,
        QolAction::RequestCreativeOptInToggle,
        0,
        opt_kind,
    ));
    y += 48.0;

    let taint_lbl = if profile_tainted {
        "Slot Status: Creative Used (Achievement Repair Paused)"
    } else {
        "Slot Status: Vanilla Clean"
    };
    out.push(ControlItem::button(
        "cr_taint",
        Rect::new(left.x + 18.0, y, left.w - 36.0, 32.0),
        taint_lbl,
        QolAction::None,
        0,
        ControlKind::Badge,
    ));
    y += 50.0;

    out.push(ControlItem::label("tod_hdr", Rect::new(left.x + 18.0, y, left.w - 36.0, 24.0), "Neighborhood Time of Day", 0, 13.5));
    y += 30.0;
    let tw = (left.w - 36.0 - 4.0 * 6.0) / 5.0;
    for (i, preset) in TimeOfDayPreset::ALL.iter().enumerate() {
        let kind = if current_tod == *preset { ControlKind::GoldButton } else { ControlKind::Button };
        out.push(ControlItem::button(
            "cr_tod",
            Rect::new(left.x + 18.0 + (i as f64) * (tw + 6.0), y, tw, 36.0),
            preset.label(),
            QolAction::SetTimeOfDay(*preset),
            0,
            kind,
        ));
    }
    y += 48.0;
    out.push(ControlItem::note(
        "tod_note",
        Rect::new(left.x + 18.0, y, left.w - 36.0, 56.0),
        "Switches lighting sublevels safely outside cutscenes and loading screens. Choose Auto to return to the zone default.",
        0,
        false,
    ));

    // Right card: Locked/Dimmed until solo_creative_opt_in == true
    let dimmed = !unlocked;
    let hdr_icon = if unlocked { "icon_creative_star" } else { "icon_lock_safe" };
    out.push(ControlItem::header("cr_right_hdr", right, "FLIGHT & SANDBOX UTILITIES", hdr_icon, 1));
    let mut ry = right.y + 54.0;
    if !unlocked {
        out.push(ControlItem::button(
            "cr_lock_banner",
            Rect::new(right.x + 18.0, ry, right.w - 36.0, 32.0),
            "Locked - enable Creative Tools on the left to unlock",
            QolAction::None,
            1,
            ControlKind::DimmedButton,
        ));
        ry += 42.0;
    } else {
        out.push(ControlItem::button(
            "cr_unlock_banner",
            Rect::new(right.x + 18.0, ry, right.w - 36.0, 32.0),
            "Creative Tools Enabled for This Slot",
            QolAction::None,
            1,
            ControlKind::Badge,
        ));
        ry += 42.0;
    }

    out.push(ControlItem {
        dimmed,
        ..ControlItem::label("flt_hdr", Rect::new(right.x + 18.0, ry, right.w - 36.0, 22.0), "Starlight Flight Trail", 1, 13.0)
    });
    ry += 28.0;
    let flight_labels = ["Off", "Gold", "Silver", "RGB", "Plain"];
    let fw = (right.w - 36.0 - 4.0 * 6.0) / 5.0;
    for (i, mode) in FlightMode::ALL.iter().enumerate() {
        let kind = if dimmed {
            ControlKind::DimmedButton
        } else if current_flight == *mode {
            ControlKind::GoldButton
        } else {
            ControlKind::Button
        };
        let act = if dimmed { QolAction::None } else { QolAction::SetFlightMode(*mode) };
        out.push(ControlItem::button(
            "cr_flight",
            Rect::new(right.x + 18.0 + (i as f64) * (fw + 6.0), ry, fw, 32.0),
            flight_labels[i],
            act,
            1,
            kind,
        ));
    }
    ry += 42.0;

    let act_free = if dimmed { QolAction::None } else { QolAction::ToggleFreeShopping };
    push_toggle_row(&mut out, right, 1, ry, 30.0, "cr_free_shop", "Free Shopping", creative.solo_free_shopping, act_free, dimmed);
    ry += 38.0;
    let act_unlim = if dimmed { QolAction::None } else { QolAction::ToggleUnlimitedLights };
    push_toggle_row(&mut out, right, 1, ry, 30.0, "cr_unlim_lights", "Unlimited Lights", creative.solo_unlimited_lights, act_unlim, dimmed);
    ry += 38.0;
    let (ws_d, ws_i) = if dimmed { (QolAction::None, QolAction::None) } else { (QolAction::StepWalkSpeed(-10), QolAction::StepWalkSpeed(10)) };
    push_stepper_row(&mut out, right, 1, ry, 30.0, "cr_walk", "Walk Speed (on foot)", &format!("{}%", creative.solo_walk_speed_pct), ws_d, ws_i, dimmed);
    ry += 38.0;
    let (jb_d, jb_i) = if dimmed { (QolAction::None, QolAction::None) } else { (QolAction::StepJumpBoost(-10), QolAction::StepJumpBoost(10)) };
    push_stepper_row(&mut out, right, 1, ry, 30.0, "cr_jump", "Jump Boost (on foot)", &format!("{}%", creative.solo_jump_boost_pct), jb_d, jb_i, dimmed);
    ry += 46.0;

    let btn_kind = if dimmed { ControlKind::DimmedButton } else { ControlKind::GoldButton };
    let hw = (right.w - 36.0 - 8.0) * 0.5;
    out.push(ControlItem::button("cr_coins", Rect::new(right.x + 18.0, ry, hw, 34.0), "+1,000 Coins", if dimmed { QolAction::None } else { QolAction::GrantCoins(1000) }, 1, btn_kind));
    out.push(ControlItem::button("cr_cheer", Rect::new(right.x + 18.0 + hw + 8.0, ry, hw, 34.0), "Fill Cheer Meter", if dimmed { QolAction::None } else { QolAction::FillCheer }, 1, btn_kind));
    ry += 42.0;

    let t3w = (right.w - 36.0 - 12.0) / 3.0;
    let sub_kind = if dimmed { ControlKind::DimmedButton } else { ControlKind::Button };
    out.push(ControlItem::button("cr_u_deco", Rect::new(right.x + 18.0, ry, t3w, 34.0), "Unlock All Decor", if dimmed { QolAction::None } else { QolAction::UnlockAllDecorations }, 1, sub_kind));
    out.push(ControlItem::button("cr_u_outfits", Rect::new(right.x + 18.0 + t3w + 6.0, ry, t3w, 34.0), "Unlock All Outfits", if dimmed { QolAction::None } else { QolAction::UnlockAllOutfits }, 1, sub_kind));
    out.push(ControlItem::button("cr_u_towns", Rect::new(right.x + 18.0 + (t3w + 6.0) * 2.0, ry, t3w, 34.0), "Unlock All Towns", if dimmed { QolAction::None } else { QolAction::UnlockAllTowns }, 1, sub_kind));
    ry += 46.0;

    out.push(ControlItem::note(
        "cr_note",
        Rect::new(right.x + 18.0, ry, right.w - 36.0, 48.0),
        "Walk speed and jump boost only apply on foot (disabled while biking or flying). Using flight in a zone also pauses organic achievement checks there.",
        1,
        dimmed,
    ));

    out
}
