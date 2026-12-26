//! Tab 1: Camera, HUD scaling, custom snow reticles, photo mode, and 4-channel audio mixer.

use lutt_qol_schema::{QolConfig, ReticleColor, ReticleStyle, ViewModePref};

use super::modal::{
    push_cycle_row, push_stepper_row, push_toggle_row, ControlItem, ControlKind, QolAction, Rect,
    BODY_LEFT_CARD, BODY_RIGHT_CARD,
};

pub const ALL_RETICLE_COLORS: [ReticleColor; 6] = [
    ReticleColor::White,
    ReticleColor::WarmGold,
    ReticleColor::SkyBlue,
    ReticleColor::Mint,
    ReticleColor::Coral,
    ReticleColor::Lilac,
];

pub fn view_mode_label(v: ViewModePref) -> &'static str {
    match v {
        ViewModePref::Vanilla => "Vanilla",
        ViewModePref::Cinematic => "Cinematic",
        ViewModePref::ThirdPerson => "3rd Person",
        ViewModePref::FirstPerson => "1st Person",
        ViewModePref::Isometric25D => "2.5D Iso",
    }
}

pub fn next_view_mode(v: ViewModePref) -> ViewModePref {
    match v {
        ViewModePref::Vanilla => ViewModePref::ThirdPerson,
        ViewModePref::ThirdPerson => ViewModePref::FirstPerson,
        ViewModePref::FirstPerson => ViewModePref::Cinematic,
        ViewModePref::Cinematic => ViewModePref::Isometric25D,
        ViewModePref::Isometric25D => ViewModePref::Vanilla,
    }
}

pub fn reticle_style_label(r: ReticleStyle) -> &'static str {
    match r {
        ReticleStyle::Vanilla => "Vanilla",
        ReticleStyle::RingOutline => "Ring Outline",
        ReticleStyle::DotHalo => "Dot Halo",
        ReticleStyle::CrosshairCozy => "Crosshair",
        ReticleStyle::Diamond => "Diamond",
        ReticleStyle::StarPip => "Star Pip",
        ReticleStyle::Bracket => "Bracket",
        ReticleStyle::Hidden => "Hidden",
    }
}

pub fn next_reticle_style(r: ReticleStyle) -> ReticleStyle {
    match r {
        ReticleStyle::Vanilla => ReticleStyle::RingOutline,
        ReticleStyle::RingOutline => ReticleStyle::DotHalo,
        ReticleStyle::DotHalo => ReticleStyle::CrosshairCozy,
        ReticleStyle::CrosshairCozy => ReticleStyle::Diamond,
        ReticleStyle::Diamond => ReticleStyle::StarPip,
        ReticleStyle::StarPip => ReticleStyle::Bracket,
        ReticleStyle::Bracket => ReticleStyle::Hidden,
        ReticleStyle::Hidden => ReticleStyle::Vanilla,
    }
}

pub fn reticle_color_label(c: ReticleColor) -> &'static str {
    match c {
        ReticleColor::White => "White",
        ReticleColor::WarmGold => "Gold",
        ReticleColor::SkyBlue => "Sky",
        ReticleColor::Mint => "Mint",
        ReticleColor::Coral => "Coral",
        ReticleColor::Lilac => "Lilac",
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PhotoUiState {
    pub dof_fstop: f32,
    pub exposure_bias: f32,
    pub vignette: f32,
    pub bloom: f32,
    pub roll_deg: f32,
}

impl Default for PhotoUiState {
    fn default() -> Self {
        Self {
            dof_fstop: 4.0,
            exposure_bias: 0.0,
            vignette: 0.4,
            bloom: 0.5,
            roll_deg: 0.0,
        }
    }
}

pub fn build_controls(
    cfg: &QolConfig,
    photo: PhotoUiState,
    hud_hidden: bool,
    photo_active: bool,
) -> Vec<ControlItem> {
    let mut out = Vec::with_capacity(48);
    let left = BODY_LEFT_CARD;
    let right = BODY_RIGHT_CARD;

    // Left card: Camera, HUD & Reticle
    out.push(ControlItem::header("vis_left_hdr", left, "CAMERA, HUD & SNOW RETICLE", "icon_visuals_audio", 0));
    let mut y = left.y + 54.0;
    let step = 38.0;
    let h = 31.0;

    push_toggle_row(&mut out, left, 0, y, h, "cam_remember", "Remember Camera View", cfg.camera.remember_view_mode, QolAction::ToggleRememberViewMode, false);
    y += step;
    push_cycle_row(&mut out, left, 0, y, h, "cam_view", "Preferred View Mode", view_mode_label(cfg.camera.last_view_mode), QolAction::CycleViewMode, false);
    y += step;
    let hw = (left.w - 36.0 - 8.0) * 0.5;
    out.push(ControlItem::button("cam_reset", Rect::new(left.x + 18.0, y, hw, h), "Reset Camera View", QolAction::ResetCamera, 0, ControlKind::Button));
    let hud_lbl = if hud_hidden { "Show HUD Now" } else { "Hide HUD Now" };
    out.push(ControlItem::button("hud_hide", Rect::new(left.x + 18.0 + hw + 8.0, y, hw, h), hud_lbl, QolAction::ToggleHideHud, 0, ControlKind::Toggle { on: hud_hidden }));
    y += step;
    push_stepper_row(&mut out, left, 0, y, h, "hud_scale", "HUD Scale", &format!("{:.0}%", cfg.reticle_hud.hud_scale * 100.0), QolAction::StepHudScale(-5), QolAction::StepHudScale(5), false);
    y += step;
    push_stepper_row(&mut out, left, 0, y, h, "sub_scale", "Subtitle Scale", &format!("{:.0}%", cfg.reticle_hud.subtitle_scale * 100.0), QolAction::StepSubtitleScale(-5), QolAction::StepSubtitleScale(5), false);
    y += step;
    push_cycle_row(&mut out, left, 0, y, h, "ret_style", "Snow Reticle Style", reticle_style_label(cfg.reticle_hud.reticle_style), QolAction::CycleReticleStyle, false);
    y += step;
    let cw = (left.w - 36.0 - 5.0 * 6.0 - 44.0) / 6.0;
    for (i, col) in ALL_RETICLE_COLORS.iter().enumerate() {
        let kind = if cfg.reticle_hud.reticle_color == *col { ControlKind::AccentButton } else { ControlKind::Button };
        out.push(ControlItem::button("ret_color", Rect::new(left.x + 18.0 + (i as f64) * (cw + 6.0), y, cw, h), reticle_color_label(*col), QolAction::SetReticleColor(*col), 0, kind));
    }
    out.push(ControlItem {
        id: "ret_preview",
        rect: Rect::new(left.x + left.w - 18.0 - 34.0, y, 34.0, h),
        kind: ControlKind::ReticlePreview { color: cfg.reticle_hud.reticle_color },
        label: String::new(),
        action: QolAction::None,
        icon_id: cfg.reticle_hud.reticle_style.asset_id(),
        font_size: 10.0,
        card_side: 0,
        dimmed: false,
    });
    y += step;
    push_stepper_row(&mut out, left, 0, y, h, "ret_scale", "Reticle Scale", &format!("{:.0}%", cfg.reticle_hud.reticle_scale * 100.0), QolAction::StepReticleScale(-10), QolAction::StepReticleScale(10), false);
    y += step + 4.0;
    let photo_hdr = if photo_active { "Photo Mode Controls (Active)" } else { "Photo Mode Controls (Ready)" };
    out.push(ControlItem::label("photo_hdr", Rect::new(left.x + 18.0, y, left.w - 36.0, 22.0), photo_hdr, 0, 12.5));
    y += 26.0;
    push_stepper_row(&mut out, left, 0, y, 28.0, "photo_spd", "Free-Cam Speed", &format!("{:.2}x", cfg.camera.photo_freecam_speed), QolAction::StepPhotoSpeed(-25), QolAction::StepPhotoSpeed(25), false);
    y += 33.0;
    let ptw = (left.w - 36.0 - 8.0) * 0.5;
    out.push(ControlItem::button("photo_dof", Rect::new(left.x + 18.0, y, ptw, 28.0), format!("Aperture f/{:.1}", photo.dof_fstop), QolAction::StepPhotoDof(1), 0, ControlKind::Button));
    out.push(ControlItem::button("photo_exp", Rect::new(left.x + 18.0 + ptw + 8.0, y, ptw, 28.0), format!("Exposure {:+.1}", photo.exposure_bias), QolAction::StepPhotoExposure(1), 0, ControlKind::Button));
    y += 33.0;
    let p3w = (left.w - 36.0 - 12.0) / 3.0;
    out.push(ControlItem::button("photo_vig", Rect::new(left.x + 18.0, y, p3w, 28.0), format!("Vignette {:.1}", photo.vignette), QolAction::StepPhotoVignette(1), 0, ControlKind::Button));
    out.push(ControlItem::button("photo_bloom", Rect::new(left.x + 18.0 + p3w + 6.0, y, p3w, 28.0), format!("Bloom {:.1}", photo.bloom), QolAction::StepPhotoBloom(1), 0, ControlKind::Button));
    out.push(ControlItem::button("photo_roll", Rect::new(left.x + 18.0 + (p3w + 6.0) * 2.0, y, p3w, 28.0), format!("Roll {:.0}d", photo.roll_deg), QolAction::StepPhotoRoll(5), 0, ControlKind::Button));
    y += 34.0;
    push_toggle_row(&mut out, left, 0, y, 28.0, "photo_hud", "Hide HUD in Photo Mode", cfg.camera.photo_hide_hud, QolAction::TogglePhotoHideHud, false);

    // Right card: 4-Channel Audio & Focus Mixer
    out.push(ControlItem::header("aud_right_hdr", right, "AUDIO & FOCUS MIXER", "", 1));
    let mut ry = right.y + 56.0;
    let astep = 46.0;
    let ah = 36.0;

    push_stepper_row(&mut out, right, 1, ry, ah, "aud_master", "Master Volume", &format!("{}%", cfg.audio.master_pct), QolAction::StepAudioMaster(-5), QolAction::StepAudioMaster(5), false);
    ry += astep;
    push_stepper_row(&mut out, right, 1, ry, ah, "aud_music", "Music Volume", &format!("{}%", cfg.audio.music_pct), QolAction::StepAudioMusic(-5), QolAction::StepAudioMusic(5), false);
    ry += astep;
    push_stepper_row(&mut out, right, 1, ry, ah, "aud_sfx", "Sound Effects", &format!("{}%", cfg.audio.sfx_pct), QolAction::StepAudioSfx(-5), QolAction::StepAudioSfx(5), false);
    ry += astep;
    push_stepper_row(&mut out, right, 1, ry, ah, "aud_dlg", "Dialogue Volume", &format!("{}%", cfg.audio.dialogue_pct), QolAction::StepAudioDialogue(-5), QolAction::StepAudioDialogue(5), false);
    ry += astep + 8.0;

    push_toggle_row(&mut out, right, 1, ry, ah, "aud_unfocused", "Mute When Window Unfocused", cfg.audio.mute_unfocused, QolAction::ToggleMuteUnfocused, false);
    ry += astep;
    push_toggle_row(&mut out, right, 1, ry, ah, "aud_intro", "Sync Intro Video Volume", cfg.audio.enforce_intro_mute, QolAction::ToggleIntroMute, false);
    ry += astep;
    push_toggle_row(&mut out, right, 1, ry, ah, "aud_steps", "Stop Looping Footsteps", cfg.audio.fix_looping_footsteps, QolAction::ToggleFixFootsteps, false);
    ry += astep + 10.0;

    out.push(ControlItem::button(
        "aud_reapply",
        Rect::new(right.x + 18.0, ry, 250.0, 38.0),
        "Reapply Audio Levels Now",
        QolAction::ReapplyAudio,
        1,
        ControlKind::AccentButton,
    ));
    ry += 50.0;
    out.push(ControlItem::note(
        "aud_note",
        Rect::new(right.x + 18.0, ry, right.w - 36.0, 96.0),
        "Master, Music, SFX, and Dialogue apply directly to Wwise buses and the intro video player. Muting when unfocused keeps audio silent whenever you Alt-Tab out.",
        1,
        false,
    ));

    out
}
