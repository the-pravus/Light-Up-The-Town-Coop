//! Tab 0: Display, framerate caps, upscaling, and graphics presets.

use lutt_qol_schema::{
    AaMethod, FullscreenPref, GraphicsPreset, LumenGiMode, LumenReflMode, QolConfig, TriToggle,
    UltrawideMode, UpscalePreset, VsyncMode,
};

use super::modal::{
    push_cycle_row, push_stepper_row, push_toggle_row, ControlItem, ControlKind, QolAction, Rect,
    BODY_LEFT_CARD, BODY_RIGHT_CARD,
};

pub const COMMON_RESOLUTIONS: &[(u32, u32)] = &[
    (1280, 720),
    (1280, 800),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
];

pub fn vsync_label(v: VsyncMode) -> &'static str {
    match v {
        VsyncMode::Vanilla => "Vanilla",
        VsyncMode::Off => "Off",
        VsyncMode::On => "On",
    }
}

pub fn ultrawide_label(u: UltrawideMode) -> &'static str {
    match u {
        UltrawideMode::Off => "Off",
        UltrawideMode::Auto => "Auto (>1.85)",
        UltrawideMode::Always => "Always Vert+",
    }
}

pub fn upscale_label(u: UpscalePreset) -> &'static str {
    match u {
        UpscalePreset::Vanilla => "Vanilla",
        UpscalePreset::Native100 => "Native 100%",
        UpscalePreset::Quality67 => "Quality 67%",
        UpscalePreset::Balanced58 => "Balanced 58%",
        UpscalePreset::Performance50 => "Perf 50%",
        UpscalePreset::Custom => "Custom",
    }
}

pub fn aa_label(aa: AaMethod) -> &'static str {
    match aa {
        AaMethod::Vanilla => "Vanilla",
        AaMethod::Tsr => "TSR",
        AaMethod::Taa => "TAA",
        AaMethod::Fxaa => "FXAA",
        AaMethod::Off => "Off",
    }
}

pub fn tri_label(t: TriToggle) -> &'static str {
    match t {
        TriToggle::Vanilla => "Vanilla",
        TriToggle::On => "On",
        TriToggle::Off => "Off",
    }
}

pub fn lumen_gi_label(m: LumenGiMode) -> &'static str {
    match m {
        LumenGiMode::Vanilla => "Vanilla (Stock)",
        LumenGiMode::FastLumen => "Lumen (Fast)",
        LumenGiMode::Lumen => "Lumen (Full)",
        LumenGiMode::UltraLowLumen => "Lumen (Ultra-Low)",
        LumenGiMode::Off => "Off (Dark Nights)",
    }
}

pub fn lumen_refl_label(m: LumenReflMode) -> &'static str {
    match m {
        LumenReflMode::Vanilla => "Vanilla",
        LumenReflMode::Lumen => "Lumen",
        LumenReflMode::Ssr => "SSR",
        LumenReflMode::Off => "Off",
    }
}

pub fn next_fullscreen(m: FullscreenPref) -> FullscreenPref {
    match m {
        FullscreenPref::Vanilla => FullscreenPref::Borderless,
        FullscreenPref::Borderless => FullscreenPref::Fullscreen,
        FullscreenPref::Fullscreen => FullscreenPref::Windowed,
        FullscreenPref::Windowed => FullscreenPref::Vanilla,
    }
}

pub fn next_vsync(v: VsyncMode) -> VsyncMode {
    match v {
        VsyncMode::Vanilla => VsyncMode::Off,
        VsyncMode::Off => VsyncMode::On,
        VsyncMode::On => VsyncMode::Vanilla,
    }
}

pub fn next_ultrawide(u: UltrawideMode) -> UltrawideMode {
    match u {
        UltrawideMode::Off => UltrawideMode::Auto,
        UltrawideMode::Auto => UltrawideMode::Always,
        UltrawideMode::Always => UltrawideMode::Off,
    }
}

pub fn next_upscale(u: UpscalePreset) -> UpscalePreset {
    match u {
        UpscalePreset::Vanilla => UpscalePreset::Native100,
        UpscalePreset::Native100 => UpscalePreset::Quality67,
        UpscalePreset::Quality67 => UpscalePreset::Balanced58,
        UpscalePreset::Balanced58 => UpscalePreset::Performance50,
        UpscalePreset::Performance50 => UpscalePreset::Vanilla,
        UpscalePreset::Custom => UpscalePreset::Quality67,
    }
}

pub fn next_aa(a: AaMethod) -> AaMethod {
    match a {
        AaMethod::Vanilla => AaMethod::Tsr,
        AaMethod::Tsr => AaMethod::Taa,
        AaMethod::Taa => AaMethod::Fxaa,
        AaMethod::Fxaa => AaMethod::Off,
        AaMethod::Off => AaMethod::Vanilla,
    }
}

pub fn next_tri(t: TriToggle) -> TriToggle {
    match t {
        TriToggle::Vanilla => TriToggle::On,
        TriToggle::On => TriToggle::Off,
        TriToggle::Off => TriToggle::Vanilla,
    }
}

pub fn build_controls(
    cfg: &QolConfig,
    pending_mode: FullscreenPref,
    pending_res_idx: usize,
    cvar_count: usize,
) -> Vec<ControlItem> {
    let mut out = Vec::with_capacity(48);
    let left = BODY_LEFT_CARD;
    let right = BODY_RIGHT_CARD;
    let (rw, rh) = COMMON_RESOLUTIONS[pending_res_idx % COMMON_RESOLUTIONS.len()];

    // Left card: Display & Framerate
    out.push(ControlItem::header("disp_left_hdr", left, "DISPLAY & FRAMERATE", "icon_display_perf", 0));
    let mut y = left.y + 56.0;
    let step = 42.0;
    let h = 34.0;

    push_cycle_row(&mut out, left, 0, y, h, "disp_mode", "Window Mode", super::modal::fullscreen_label(pending_mode), QolAction::CycleFullscreen, false);
    y += step;
    push_cycle_row(&mut out, left, 0, y, h, "disp_res", "Resolution", &format!("{rw}x{rh}"), QolAction::CycleResolution, false);
    y += step;
    out.push(ControlItem::button(
        "disp_apply_btn",
        Rect::new(left.x + 18.0, y, left.w - 36.0, 36.0),
        "Apply Display Mode (15s Revert Check)",
        QolAction::ApplyDisplayMode,
        0,
        ControlKind::AccentButton,
    ));
    y += 46.0;
    push_toggle_row(&mut out, left, 0, y, h, "disp_persist", "Lock Saved Mode on Launch", cfg.display.persist_resolution, QolAction::TogglePersistResolution, false);
    y += step;
    push_cycle_row(&mut out, left, 0, y, h, "disp_vsync", "VSync", vsync_label(cfg.display.vsync), QolAction::CycleVsync, false);
    y += step;
    let fps_txt = if cfg.display.fps_cap == 0 { "Uncapped".to_string() } else { format!("{} FPS", cfg.display.fps_cap) };
    push_stepper_row(&mut out, left, 0, y, h, "disp_fps", "Gameplay FPS Cap", &fps_txt, QolAction::StepFpsCap(-1), QolAction::StepFpsCap(1), false);
    y += step;
    let menu_txt = if cfg.display.main_menu_fps_cap == 0 { "Uncapped".to_string() } else { format!("{} FPS", cfg.display.main_menu_fps_cap) };
    push_stepper_row(&mut out, left, 0, y, h, "disp_menu_fps", "Main Menu FPS Cap", &menu_txt, QolAction::StepMenuFpsCap(-1), QolAction::StepMenuFpsCap(1), false);
    y += step;
    push_cycle_row(&mut out, left, 0, y, h, "disp_uw", "Ultrawide Aspect", ultrawide_label(cfg.display.ultrawide_vert_plus), QolAction::CycleUltrawide, false);
    y += step;
    let fov_txt = if cfg.display.fov_degrees <= 0.0 { "Vanilla".to_string() } else { format!("{:.0} deg", cfg.display.fov_degrees) };
    push_stepper_row(&mut out, left, 0, y, h, "disp_fov", "Field of View", &fov_txt, QolAction::StepFov(-5), QolAction::StepFov(5), false);
    y += step + 8.0;
    out.push(ControlItem::note(
        "disp_note",
        Rect::new(left.x + 18.0, y, left.w - 36.0, 56.0),
        "Resolution and window changes open a 15-second confirmation prompt and revert automatically if left unanswered.",
        0,
        false,
    ));

    // Right card: Graphics & Laptop Scaling
    out.push(ControlItem::header("gfx_right_hdr", right, "GRAPHICS & LAPTOP SCALING", "icon_laptop_upscale", 1));
    let mut ry = right.y + 56.0;

    let presets: [(&str, GraphicsPreset); 6] = [
        ("Vanilla", GraphicsPreset::Vanilla),
        ("Balanced", GraphicsPreset::Balanced),
        ("Laptop", GraphicsPreset::LaptopSaver),
        ("Low iGPU", GraphicsPreset::LowEndIgpu),
        ("Mac", GraphicsPreset::D3DMetalMac),
        ("Custom", GraphicsPreset::Custom),
    ];
    let pw = (right.w - 36.0 - 5.0 * 6.0) / 6.0;
    for (i, (lbl, preset)) in presets.iter().enumerate() {
        let kind = if cfg.graphics.preset == *preset { ControlKind::AccentButton } else { ControlKind::Button };
        out.push(ControlItem::button(
            "gfx_preset",
            Rect::new(right.x + 18.0 + (i as f64) * (pw + 6.0), ry, pw, 32.0),
            *lbl,
            QolAction::ApplyPreset(*preset),
            1,
            kind,
        ));
    }
    ry += 40.0;

    let rstep = 38.0;
    let rh2 = 31.0;
    push_cycle_row(&mut out, right, 1, ry, rh2, "gfx_upscale", "TSR Upscale Mode", upscale_label(cfg.graphics.upscale_preset), QolAction::CycleUpscale, false);
    ry += rstep;
    let pct_txt = if cfg.graphics.screen_percentage <= 0.0 { "Auto".to_string() } else { format!("{:.0}%", cfg.graphics.screen_percentage) };
    push_stepper_row(&mut out, right, 1, ry, rh2, "gfx_pct", "Render Scale", &pct_txt, QolAction::StepScreenPct(-5), QolAction::StepScreenPct(5), false);
    ry += rstep;
    push_cycle_row(&mut out, right, 1, ry, rh2, "gfx_aa", "Anti-Aliasing", aa_label(cfg.graphics.aa_method), QolAction::CycleAa, false);
    ry += rstep;
    let shp_txt = if cfg.graphics.sharpen < 0.0 { "Vanilla".to_string() } else { format!("{:.1}", cfg.graphics.sharpen) };
    push_stepper_row(&mut out, right, 1, ry, rh2, "gfx_sharpen", "Sharpening", &shp_txt, QolAction::StepSharpen(-1), QolAction::StepSharpen(1), false);
    ry += rstep;
    push_cycle_row(&mut out, right, 1, ry, rh2, "gfx_fog", "Volumetric Fog", tri_label(cfg.graphics.volumetric_fog), QolAction::CycleVolFog, false);
    ry += rstep;
    push_cycle_row(&mut out, right, 1, ry, rh2, "gfx_ssfs", "Fog Scattering (SSFS)", tri_label(cfg.graphics.fog_scattering_ssfs), QolAction::CycleSsfs, false);
    ry += rstep;
    push_cycle_row(&mut out, right, 1, ry, rh2, "gfx_snow", "Snow Particles", tri_label(cfg.graphics.snow_particles), QolAction::CycleSnowParticles, false);
    ry += rstep;
    push_cycle_row(&mut out, right, 1, ry, rh2, "gfx_gi", "Lumen Global Illum", lumen_gi_label(cfg.graphics.lumen_gi), QolAction::CycleLumenGi, false);
    ry += rstep;
    push_cycle_row(&mut out, right, 1, ry, rh2, "gfx_refl", "Reflections", lumen_refl_label(cfg.graphics.lumen_reflections), QolAction::CycleLumenRefl, false);
    ry += rstep;
    let sq = if cfg.graphics.shadow_quality < 0 { "Vanilla".to_string() } else { format!("Tier {}", cfg.graphics.shadow_quality) };
    let vq = if cfg.graphics.view_distance_quality < 0 { "Vanilla".to_string() } else { format!("Tier {}", cfg.graphics.view_distance_quality) };
    let hw = (right.w - 36.0 - 8.0) * 0.5;
    out.push(ControlItem::button("gfx_shadow", Rect::new(right.x + 18.0, ry, hw, rh2), format!("Shadows: {sq}"), QolAction::StepShadowQuality, 1, ControlKind::Button));
    out.push(ControlItem::button("gfx_view", Rect::new(right.x + 18.0 + hw + 8.0, ry, hw, rh2), format!("Distance: {vq}"), QolAction::StepSceneryQuality, 1, ControlKind::Button));
    ry += rstep;
    out.push(ControlItem::button("gfx_vsm", Rect::new(right.x + 18.0, ry, hw, rh2), format!("Virtual Shadows: {}", tri_label(cfg.graphics.virtual_shadow_maps)), QolAction::CycleVsm, 1, ControlKind::Button));
    out.push(ControlItem::button("gfx_mblur", Rect::new(right.x + 18.0 + hw + 8.0, ry, hw, rh2), format!("Motion Blur: {}", tri_label(cfg.graphics.motion_blur)), QolAction::CycleMotionBlur, 1, ControlKind::Button));
    ry += rstep + 6.0;
    let restore_w = 240.0;
    out.push(ControlItem::button("gfx_restore", Rect::new(right.x + 18.0, ry, restore_w, 34.0), "Restore Vanilla Defaults", QolAction::RestoreGraphicsVanilla, 1, ControlKind::Button));
    let cvar_txt = if cvar_count == 0 {
        "CVar check pending world load".to_string()
    } else {
        format!("{cvar_count} engine settings verified")
    };
    out.push(ControlItem::label("gfx_cvars", Rect::new(right.x + 18.0 + restore_w + 12.0, ry, right.w - 36.0 - restore_w - 12.0, 34.0), cvar_txt, 1, 11.5));

    out
}
