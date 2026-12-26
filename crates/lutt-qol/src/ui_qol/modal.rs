//! Shared Night-Sky modal geometry, control specs, layout auditing, and 15s display confirm.

use lutt_qol_schema::{FullscreenPref, GraphicsPreset, ReticleColor};
use lutt_ue5::FLinearColor;

use crate::ui_core::registry::{
    is_within_garland_safe_bounds, COLOR_CARD_ELEVATED, COLOR_PILL_ACTIVE_DARK,
    COLOR_PILL_INACTIVE, COLOR_SKY_BLUE, COLOR_TEXT_CREAM, COLOR_TEXT_ESPRESSO,
    COLOR_TEXT_STARLIGHT, COLOR_TEXT_SUBTITLE, COLOR_TEXT_WARM_GOLD, COLOR_TWILIGHT_CARD,
    SAFE_BOTTOM, SAFE_LEFT, SAFE_RIGHT, SAFE_TOP,
};

pub const MODAL_Z_ORDER: i32 = 100;
pub const PICKER_Z_ORDER: i32 = 115;
pub const CONFIRM_Z_ORDER: i32 = 135;

pub const TAB_COUNT: usize = 5;
pub const TAB_CREATIVE_INDEX: usize = 4;
pub const DISPLAY_CONFIRM_DEFAULT_SECS: f32 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(self) -> f64 {
        self.x + self.w
    }

    pub const fn bottom(self) -> f64 {
        self.y + self.h
    }

    pub fn contains_rect(self, inner: Rect) -> bool {
        inner.x >= self.x - 0.01
            && inner.y >= self.y - 0.01
            && inner.right() <= self.right() + 0.01
            && inner.bottom() <= self.bottom() + 0.01
    }

    pub fn overlaps(self, other: Rect) -> bool {
        let eps = 0.01;
        self.x < other.right() - eps
            && self.right() > other.x + eps
            && self.y < other.bottom() - eps
            && self.bottom() > other.y + eps
    }

    pub const fn is_garland_safe(self) -> bool {
        is_within_garland_safe_bounds(self.x, self.y, self.w, self.h)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AuditRect {
    pub name: &'static str,
    pub rect: Rect,
}

// Chrome layout strictly inside 166..1632 x 122..890.
pub const HEADER_TITLE_RECT: Rect = Rect::new(178.0, 128.0, 720.0, 50.0);
pub const HEADER_STATUS_RECT: Rect = Rect::new(916.0, 134.0, 452.0, 38.0);
pub const VERSION_BADGE_RECT: Rect = Rect::new(1382.0, 136.0, 96.0, 34.0);
pub const CLOSE_BTN_RECT: Rect = Rect::new(1490.0, 134.0, 130.0, 38.0);

pub const TAB_RECTS: [Rect; TAB_COUNT] = [
    Rect::new(178.0, 190.0, 268.0, 46.0),
    Rect::new(456.0, 190.0, 268.0, 46.0),
    Rect::new(734.0, 190.0, 268.0, 46.0),
    Rect::new(1012.0, 190.0, 220.0, 46.0),
    Rect::new(1276.0, 190.0, 344.0, 46.0),
];
pub const TAB_DIVIDER_RECT: Rect = Rect::new(1252.0, 196.0, 4.0, 34.0);

pub const BODY_LEFT_CARD: Rect = Rect::new(178.0, 250.0, 710.0, 586.0);
pub const BODY_RIGHT_CARD: Rect = Rect::new(910.0, 250.0, 710.0, 586.0);

pub const FOOTER_HINT_RECT: Rect = Rect::new(320.0, 846.0, 780.0, 34.0);
pub const FOOTER_STATE_RECT: Rect = Rect::new(1120.0, 846.0, 390.0, 34.0);

// 15-second display confirmation overlay (centered in 1920x1080 and inside garland-safe box).
pub const DISPLAY_CONFIRM_CARD: Rect = Rect::new(600.0, 388.0, 720.0, 304.0);
pub const DISPLAY_CONFIRM_TITLE: Rect = Rect::new(636.0, 418.0, 648.0, 48.0);
pub const DISPLAY_CONFIRM_BODY: Rect = Rect::new(642.0, 480.0, 636.0, 66.0);
pub const DISPLAY_CONFIRM_KEEP_BTN: Rect = Rect::new(668.0, 574.0, 274.0, 50.0);
pub const DISPLAY_CONFIRM_REVERT_BTN: Rect = Rect::new(978.0, 574.0, 274.0, 50.0);
pub const DISPLAY_CONFIRM_HINT: Rect = Rect::new(636.0, 644.0, 648.0, 26.0);

pub const QOL_MODAL_AUDIT_RECTS: &[AuditRect] = &[
    AuditRect { name: "header_title", rect: HEADER_TITLE_RECT },
    AuditRect { name: "header_status", rect: HEADER_STATUS_RECT },
    AuditRect { name: "version_badge", rect: VERSION_BADGE_RECT },
    AuditRect { name: "close_btn", rect: CLOSE_BTN_RECT },
    AuditRect { name: "tab_display", rect: TAB_RECTS[0] },
    AuditRect { name: "tab_visuals_audio", rect: TAB_RECTS[1] },
    AuditRect { name: "tab_deco_saves", rect: TAB_RECTS[2] },
    AuditRect { name: "tab_fixes", rect: TAB_RECTS[3] },
    AuditRect { name: "tab_divider", rect: TAB_DIVIDER_RECT },
    AuditRect { name: "tab_creative", rect: TAB_RECTS[4] },
    AuditRect { name: "body_left_card", rect: BODY_LEFT_CARD },
    AuditRect { name: "body_right_card", rect: BODY_RIGHT_CARD },
    AuditRect { name: "footer_hint", rect: FOOTER_HINT_RECT },
    AuditRect { name: "footer_state", rect: FOOTER_STATE_RECT },
];

pub const TAB_LABELS: [&str; TAB_COUNT] = [
    "DISPLAY & PERF",
    "VISUALS & AUDIO",
    "DECO & SAVES",
    "FIXES",
    "\u{2605} CREATIVE & FLIGHT",
];

pub const TAB_ICONS: [&str; TAB_COUNT] = [
    "icon_display_perf",
    "icon_visuals_audio",
    "icon_deco_saves",
    "icon_fixes_shield",
    "icon_creative_star",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    SectionHeader,
    Label,
    WrappedNote,
    Button,
    Toggle { on: bool },
    AccentButton,
    GoldButton,
    DimmedButton,
    Badge,
    Divider,
    TextInput,
    ReticlePreview { color: ReticleColor },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QolAction {
    None,
    SwitchTab(usize),
    CloseModal,
    DisplayConfirmKeep,
    DisplayConfirmRevert,
    // Display & Perf
    CycleFullscreen,
    CycleResolution,
    ApplyDisplayMode,
    TogglePersistResolution,
    CycleVsync,
    StepFpsCap(i32),
    StepMenuFpsCap(i32),
    CycleUltrawide,
    StepFov(i32),
    ApplyPreset(GraphicsPreset),
    CycleUpscale,
    StepScreenPct(i32),
    CycleAa,
    StepSharpen(i32),
    CycleVolFog,
    CycleSsfs,
    CycleSnowParticles,
    CycleLumenGi,
    CycleLumenRefl,
    StepShadowQuality,
    CycleVsm,
    CycleMotionBlur,
    StepSceneryQuality,
    RestoreGraphicsVanilla,
    // Visuals & Audio
    ToggleRememberViewMode,
    CycleViewMode,
    ResetCamera,
    ToggleHideHud,
    StepHudScale(i32),
    StepSubtitleScale(i32),
    CycleReticleStyle,
    SetReticleColor(ReticleColor),
    StepReticleScale(i32),
    StepPhotoSpeed(i32),
    TogglePhotoHideHud,
    StepPhotoDof(i32),
    StepPhotoExposure(i32),
    StepPhotoVignette(i32),
    StepPhotoBloom(i32),
    StepPhotoRoll(i32),
    StepAudioMaster(i32),
    StepAudioMusic(i32),
    StepAudioSfx(i32),
    StepAudioDialogue(i32),
    ToggleMuteUnfocused,
    ToggleIntroMute,
    ToggleFixFootsteps,
    ReapplyAudio,
    // Deco & Saves
    OpenDecoPicker,
    ToggleDecoDrawerEnabled,
    ToggleScrollCableTension,
    ToggleFlushWallAlign,
    ToggleQuickRotate90,
    StepBulbDensity(i32),
    DecoRedo,
    DecoRotate90(u8),
    DecoTension(i32),
    SaveBlueprint,
    ImportBlueprint(usize),
    PageBlueprints(i32),
    ToggleRollingBackups,
    StepBackupInterval(i32),
    StepBackupKeep(i32),
    BackupNow,
    CreateSoloProfile,
    SwitchSoloProfile(usize),
    PageProfiles(i32),
    // Fixes
    ToggleGuardVKey,
    ToggleFixPauseStick,
    ToggleSoloPauseWorld,
    ToggleClipCursor,
    ToggleAutoDismissTips,
    ToggleFixCableSlack,
    ToggleRepairUnlitBulbs,
    ToggleSoloCutsceneSkip,
    ToggleRepairAchievements,
    DismissTipsNow,
    TriggerUnstuck,
    SkipCutsceneNow,
    // Creative & Flight
    RequestCreativeOptInToggle,
    ConfirmCreativeOptInEnable,
    CancelCreativeOptInPrompt,
    SetTimeOfDay(lutt_qol_schema::TimeOfDayPreset),
    SetFlightMode(lutt_qol_schema::FlightMode),
    ToggleFreeShopping,
    ToggleUnlimitedLights,
    StepWalkSpeed(i32),
    StepJumpBoost(i32),
    GrantCoins(u32),
    FillCheer,
    UnlockAllDecorations,
    UnlockAllOutfits,
    UnlockAllTowns,
    // Deco Picker Drawer
    PickerClose,
    PickerClearSearch,
    PickerSetCategory(u8),
    PickerToggleFavorites,
    PickerSelectRecent(usize),
    PickerSelectItem(usize),
    PickerToggleFavItem(usize),
    PickerPage(i32),
}

#[derive(Debug, Clone)]
pub struct ControlItem {
    pub id: &'static str,
    pub rect: Rect,
    pub kind: ControlKind,
    pub label: String,
    pub action: QolAction,
    pub icon_id: Option<&'static str>,
    pub font_size: f32,
    pub card_side: u8, // 0 = left, 1 = right
    pub dimmed: bool,
}

impl ControlItem {
    pub fn button(
        id: &'static str,
        rect: Rect,
        label: impl Into<String>,
        action: QolAction,
        card_side: u8,
        kind: ControlKind,
    ) -> Self {
        Self {
            id,
            rect,
            kind,
            label: label.into(),
            action,
            icon_id: None,
            font_size: 13.0,
            card_side,
            dimmed: matches!(kind, ControlKind::DimmedButton),
        }
    }

    pub fn label(
        id: &'static str,
        rect: Rect,
        text: impl Into<String>,
        card_side: u8,
        font_size: f32,
    ) -> Self {
        Self {
            id,
            rect,
            kind: ControlKind::Label,
            label: text.into(),
            action: QolAction::None,
            icon_id: None,
            font_size,
            card_side,
            dimmed: false,
        }
    }

    pub fn header(
        id: &'static str,
        card: Rect,
        title: &str,
        icon_id: &'static str,
        card_side: u8,
    ) -> Self {
        Self {
            id,
            rect: Rect::new(card.x + 18.0, card.y + 14.0, card.w - 36.0, 32.0),
            kind: ControlKind::SectionHeader,
            label: title.to_string(),
            action: QolAction::None,
            icon_id: if icon_id.is_empty() { None } else { Some(icon_id) },
            font_size: 16.5,
            card_side,
            dimmed: false,
        }
    }

    pub fn note(
        id: &'static str,
        rect: Rect,
        text: impl Into<String>,
        card_side: u8,
        dimmed: bool,
    ) -> Self {
        Self {
            id,
            rect,
            kind: ControlKind::WrappedNote,
            label: text.into(),
            action: QolAction::None,
            icon_id: None,
            font_size: 11.5,
            card_side,
            dimmed,
        }
    }
}

pub fn push_stepper_row(
    out: &mut Vec<ControlItem>,
    card: Rect,
    card_side: u8,
    row_y: f64,
    row_h: f64,
    id: &'static str,
    title: &str,
    value_text: &str,
    dec_action: QolAction,
    inc_action: QolAction,
    dimmed: bool,
) {
    let inner_x = card.x + 18.0;
    let inner_w = card.w - 36.0;
    let label_w = inner_w - 224.0;
    out.push(ControlItem {
        dimmed,
        ..ControlItem::label(id, Rect::new(inner_x, row_y, label_w, row_h), title, card_side, 13.0)
    });
    let btn_kind = if dimmed { ControlKind::DimmedButton } else { ControlKind::Button };
    out.push(ControlItem::button(id, Rect::new(inner_x + label_w + 8.0, row_y, 44.0, row_h), "-", dec_action, card_side, btn_kind));
    out.push(ControlItem {
        dimmed,
        ..ControlItem::button(id, Rect::new(inner_x + label_w + 58.0, row_y, 114.0, row_h), value_text, QolAction::None, card_side, ControlKind::Badge)
    });
    out.push(ControlItem::button(id, Rect::new(inner_x + label_w + 178.0, row_y, 44.0, row_h), "+", inc_action, card_side, btn_kind));
}

pub fn push_toggle_row(
    out: &mut Vec<ControlItem>,
    card: Rect,
    card_side: u8,
    row_y: f64,
    row_h: f64,
    id: &'static str,
    title: &str,
    on: bool,
    action: QolAction,
    dimmed: bool,
) {
    let inner_x = card.x + 18.0;
    let inner_w = card.w - 36.0;
    let label_w = inner_w - 146.0;
    out.push(ControlItem {
        dimmed,
        ..ControlItem::label(id, Rect::new(inner_x, row_y, label_w, row_h), title, card_side, 13.0)
    });
    let kind = if dimmed { ControlKind::DimmedButton } else { ControlKind::Toggle { on } };
    let txt = if on { "ON" } else { "OFF" };
    out.push(ControlItem::button(id, Rect::new(inner_x + label_w + 8.0, row_y, 138.0, row_h), txt, action, card_side, kind));
}

pub fn push_cycle_row(
    out: &mut Vec<ControlItem>,
    card: Rect,
    card_side: u8,
    row_y: f64,
    row_h: f64,
    id: &'static str,
    title: &str,
    value_text: &str,
    action: QolAction,
    dimmed: bool,
) {
    let inner_x = card.x + 18.0;
    let inner_w = card.w - 36.0;
    let label_w = inner_w - 224.0;
    out.push(ControlItem {
        dimmed,
        ..ControlItem::label(id, Rect::new(inner_x, row_y, label_w, row_h), title, card_side, 13.0)
    });
    let kind = if dimmed { ControlKind::DimmedButton } else { ControlKind::Button };
    out.push(ControlItem::button(id, Rect::new(inner_x + label_w + 8.0, row_y, 214.0, row_h), value_text, action, card_side, kind));
}

pub fn control_colors(kind: ControlKind) -> (FLinearColor, FLinearColor) {
    match kind {
        ControlKind::Toggle { on: true } => (COLOR_SKY_BLUE, COLOR_TEXT_CREAM),
        ControlKind::Toggle { on: false } => (COLOR_PILL_INACTIVE, COLOR_TEXT_STARLIGHT),
        ControlKind::AccentButton => (COLOR_SKY_BLUE, COLOR_TEXT_CREAM),
        ControlKind::GoldButton => (COLOR_TEXT_WARM_GOLD, COLOR_TEXT_ESPRESSO),
        ControlKind::DimmedButton => (COLOR_TWILIGHT_CARD, COLOR_TEXT_SUBTITLE),
        ControlKind::Badge => (COLOR_PILL_ACTIVE_DARK, COLOR_TEXT_WARM_GOLD),
        _ => (COLOR_CARD_ELEVATED, COLOR_TEXT_STARLIGHT),
    }
}

pub fn fullscreen_label(mode: FullscreenPref) -> &'static str {
    match mode {
        FullscreenPref::Vanilla => "Vanilla",
        FullscreenPref::Fullscreen => "Fullscreen",
        FullscreenPref::Borderless => "Borderless",
        FullscreenPref::Windowed => "Windowed",
    }
}

pub fn format_confirm_countdown(secs_left: f32) -> String {
    let clamped = secs_left.max(0.0).ceil() as u32;
    format!("Reverting in {clamped}s unless you choose Keep Settings.")
}

pub fn tab_accent_color(tab: usize) -> FLinearColor {
    if tab == TAB_CREATIVE_INDEX {
        COLOR_TEXT_WARM_GOLD
    } else {
        COLOR_SKY_BLUE
    }
}

pub const fn safe_bounds_rect() -> Rect {
    Rect::new(SAFE_LEFT, SAFE_TOP, SAFE_RIGHT - SAFE_LEFT, SAFE_BOTTOM - SAFE_TOP)
}
