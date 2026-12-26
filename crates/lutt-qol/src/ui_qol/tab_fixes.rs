//! Tab 3: Gameplay bugfixes, unstuck/tip rescue, and organic achievement progress check.

use lutt_qol_schema::QolConfig;

use crate::bugfixes::AchievementRepairStatus;

use super::modal::{
    push_toggle_row, ControlItem, ControlKind, QolAction, Rect, BODY_LEFT_CARD, BODY_RIGHT_CARD,
};

pub fn build_controls(
    cfg: &QolConfig,
    achievements: &[AchievementRepairStatus],
    repair_paused_reason: Option<&str>,
) -> Vec<ControlItem> {
    let mut out = Vec::with_capacity(44);
    let left = BODY_LEFT_CARD;
    let right = BODY_RIGHT_CARD;

    // Left card: Gameplay & Input Fixes
    out.push(ControlItem::header("fix_left_hdr", left, "GAMEPLAY & INPUT FIXES", "icon_fixes_shield", 0));
    let mut y = left.y + 54.0;
    let step = 36.0;
    let h = 30.0;

    let toggles: [(&'static str, &str, bool, QolAction); 9] = [
        ("fix_vkey", "Block V-Key Fullscreen Toggle", cfg.bugfixes.guard_v_key_fullscreen, QolAction::ToggleGuardVKey),
        ("fix_stick", "Fix Pause Menu Stick Drift", cfg.bugfixes.fix_cursor_and_pause_stick, QolAction::ToggleFixPauseStick),
        ("fix_pause_w", "Pause World When Paused (Solo)", cfg.bugfixes.solo_pause_world, QolAction::ToggleSoloPauseWorld),
        ("fix_clip", "Keep Cursor Inside Window", cfg.bugfixes.clip_cursor_in_gameplay, QolAction::ToggleClipCursor),
        ("fix_tips", "Auto-Clear Stuck Help Tips", cfg.bugfixes.auto_dismiss_stuck_tips, QolAction::ToggleAutoDismissTips),
        ("fix_slack", "Fix Cable Slack Lock", cfg.bugfixes.fix_cable_slack_lock, QolAction::ToggleFixCableSlack),
        ("fix_bulbs", "Repair Unlit Bulbs After Load", cfg.bugfixes.repair_unlit_bulbs, QolAction::ToggleRepairUnlitBulbs),
        ("fix_skip", "Allow Solo Cutscene Skip", cfg.bugfixes.solo_cutscene_skip, QolAction::ToggleSoloCutsceneSkip),
        ("fix_ach", "Check Missed Achievement Progress", cfg.bugfixes.repair_achievements, QolAction::ToggleRepairAchievements),
    ];
    for (id, label, on, act) in toggles {
        push_toggle_row(&mut out, left, 0, y, h, id, label, on, act, false);
        y += step;
    }

    y += 10.0;
    out.push(ControlItem::note(
        "fix_note",
        Rect::new(left.x + 18.0, y, left.w - 36.0, 52.0),
        "Unstuck moves you to the active zone start or your last safe grounded spot. Tips rescue clears stuck tutorial overlays without reloading your save.",
        0,
        false,
    ));
    y += 62.0;

    let bw = (left.w - 36.0 - 16.0) / 3.0;
    out.push(ControlItem::button("fix_dismiss_tips", Rect::new(left.x + 18.0, y, bw, 36.0), "Dismiss Tips", QolAction::DismissTipsNow, 0, ControlKind::Button));
    out.push(ControlItem::button("fix_unstuck", Rect::new(left.x + 18.0 + bw + 8.0, y, bw, 36.0), "Unstuck", QolAction::TriggerUnstuck, 0, ControlKind::AccentButton));
    out.push(ControlItem::button("fix_skip_now", Rect::new(left.x + 18.0 + (bw + 8.0) * 2.0, y, bw, 36.0), "Skip Cutscene", QolAction::SkipCutsceneNow, 0, ControlKind::Button));

    // Right card: Achievement Progress Check (no unlock buttons)
    out.push(ControlItem::header("ach_right_hdr", right, "ACHIEVEMENT PROGRESS CHECK", "icon_fixes_shield", 1));
    let mut ry = right.y + 54.0;
    out.push(ControlItem::note(
        "ach_note",
        Rect::new(right.x + 18.0, ry, right.w - 36.0, 52.0),
        "Repairs missed progress only after you genuinely meet each requirement in play. It pauses automatically on creative slots or zones where flight was used.",
        1,
        false,
    ));
    ry += 58.0;

    let (state_text, badge_kind) = if let Some(reason) = repair_paused_reason {
        (format!("Paused: {reason}"), ControlKind::DimmedButton)
    } else if cfg.bugfixes.repair_achievements {
        ("Active (watching organic progress)".to_string(), ControlKind::Badge)
    } else {
        ("Turned Off in Settings".to_string(), ControlKind::DimmedButton)
    };
    out.push(ControlItem::button(
        "ach_state",
        Rect::new(right.x + 18.0, ry, right.w - 36.0, 32.0),
        state_text,
        QolAction::None,
        1,
        badge_kind,
    ));
    ry += 44.0;

    if achievements.is_empty() {
        out.push(ControlItem::note(
            "ach_wait",
            Rect::new(right.x + 18.0, ry, right.w - 36.0, 48.0),
            "Achievement status will appear after loading into a neighborhood.",
            1,
            false,
        ));
    } else {
        for status in achievements.iter().take(8) {
            out.push(ControlItem::label(
                "ach_title",
                Rect::new(right.x + 18.0, ry, right.w - 36.0 - 196.0, 34.0),
                format!("{} ({})", status.title, status.id),
                1,
                12.5,
            ));
            out.push(ControlItem::button(
                "ach_val",
                Rect::new(right.x + right.w - 18.0 - 188.0, ry, 188.0, 34.0),
                status.state,
                QolAction::None,
                1,
                ControlKind::Badge,
            ));
            ry += 42.0;
        }
    }

    out
}
