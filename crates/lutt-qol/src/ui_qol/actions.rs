//! Action execution connecting modal controls to shared config and feature subsystems.

use lutt_qol_schema::{GraphicsPreset, QolConfig};

use crate::config_store::{creative_snapshot, qol_snapshot, update_creative, update_qol};
use crate::ui_core::toast::{self, ToastKind};

use super::deco_picker_drawer::{PICKER_CATEGORIES, PICKER_ROWS_PER_PAGE};
use super::modal::QolAction;
use super::tab_deco_saves::{BLUEPRINTS_PER_PAGE, PROFILES_PER_PAGE};
use super::tab_display::{
    next_aa, next_fullscreen, next_tri, next_ultrawide, next_upscale, next_vsync,
    COMMON_RESOLUTIONS,
};
use super::tab_visuals_audio::{next_reticle_style, next_view_mode};
use super::QolUiState;

const FPS_STEPS: &[u32] = &[0, 30, 40, 60, 90, 120, 144, 165, 240];
const MENU_FPS_STEPS: &[u32] = &[0, 24, 30, 60];

fn step_cycle(steps: &[u32], cur: u32, delta: i32) -> u32 {
    let idx = steps.iter().position(|&v| v == cur).unwrap_or(0) as i32;
    let next = (idx + delta).clamp(0, (steps.len() as i32) - 1) as usize;
    steps[next]
}

fn mark_custom_gfx(c: &mut QolConfig) {
    c.graphics.preset = GraphicsPreset::Custom;
}

pub enum ActionEffect {
    None,
    RebuildModal,
    CloseModal,
    OpenDisplayConfirm,
    CloseDisplayConfirm,
    OpenCreativeConfirm,
    CloseCreativeConfirm,
    TogglePicker,
    RebuildPicker,
    ClosePicker,
}

pub fn execute_action(st: &mut QolUiState, action: QolAction) -> ActionEffect {
    let mut effect = ActionEffect::RebuildModal;
    match action {
        QolAction::None => return ActionEffect::None,
        QolAction::SwitchTab(tab) => {
            st.active_tab = tab.min(4);
            st.refresh_tab_data();
        }
        QolAction::CloseModal => return ActionEffect::CloseModal,
        QolAction::DisplayConfirmKeep => {
            crate::graphics::confirm_display_change();
            st.status_msg = "Display settings saved.".to_string();
            return ActionEffect::CloseDisplayConfirm;
        }
        QolAction::DisplayConfirmRevert => {
            crate::graphics::revert_display_change();
            st.status_msg = "Display settings reverted.".to_string();
            return ActionEffect::CloseDisplayConfirm;
        }
        // Display & Perf
        QolAction::CycleFullscreen => st.pending_mode = next_fullscreen(st.pending_mode),
        QolAction::CycleResolution => {
            st.pending_res_idx = (st.pending_res_idx + 1) % COMMON_RESOLUTIONS.len();
        }
        QolAction::ApplyDisplayMode => {
            let (w, h) = COMMON_RESOLUTIONS[st.pending_res_idx % COMMON_RESOLUTIONS.len()];
            match crate::graphics::request_display_mode_change(st.pending_mode, w, h) {
                Ok(()) => {
                    st.status_msg = "Confirm display change within 15s.".to_string();
                    effect = ActionEffect::OpenDisplayConfirm;
                }
                Err(e) => st.status_msg = e,
            }
        }
        QolAction::TogglePersistResolution => {
            let _ = update_qol(|c| c.display.persist_resolution = !c.display.persist_resolution);
        }
        QolAction::CycleVsync => {
            let _ = update_qol(|c| c.display.vsync = next_vsync(c.display.vsync));
        }
        QolAction::StepFpsCap(d) => {
            let _ = update_qol(|c| c.display.fps_cap = step_cycle(FPS_STEPS, c.display.fps_cap, d));
        }
        QolAction::StepMenuFpsCap(d) => {
            let _ = update_qol(|c| c.display.main_menu_fps_cap = step_cycle(MENU_FPS_STEPS, c.display.main_menu_fps_cap, d));
        }
        QolAction::CycleUltrawide => {
            let _ = update_qol(|c| c.display.ultrawide_vert_plus = next_ultrawide(c.display.ultrawide_vert_plus));
        }
        QolAction::StepFov(d) => {
            let _ = update_qol(|c| {
                let next = if c.display.fov_degrees <= 0.0 { 90.0 } else { c.display.fov_degrees + d as f32 };
                c.display.fov_degrees = if next < 60.0 { 0.0 } else { next.clamp(60.0, 110.0) };
            });
        }
        QolAction::ApplyPreset(preset) => {
            match crate::graphics::apply_preset(preset) {
                Ok(()) => st.status_msg = format!("Applied {preset:?} preset."),
                Err(e) => st.status_msg = e,
            }
        }
        QolAction::CycleUpscale => {
            let _ = update_qol(|c| {
                let next = next_upscale(c.graphics.upscale_preset);
                c.graphics.apply_upscale_preset(next);
                mark_custom_gfx(c);
            });
        }
        QolAction::StepScreenPct(d) => {
            let _ = update_qol(|c| {
                let base = if c.graphics.screen_percentage <= 0.0 { 100.0 } else { c.graphics.screen_percentage };
                c.graphics.screen_percentage = (base + d as f32).clamp(50.0, 100.0);
                c.graphics.upscale_preset = lutt_qol_schema::UpscalePreset::Custom;
                mark_custom_gfx(c);
            });
        }
        QolAction::CycleAa => {
            let _ = update_qol(|c| { c.graphics.aa_method = next_aa(c.graphics.aa_method); mark_custom_gfx(c); });
        }
        QolAction::StepSharpen(d) => {
            let _ = update_qol(|c| {
                let cur = if c.graphics.sharpen < 0.0 { 0.0 } else { c.graphics.sharpen };
                let next = cur + (d as f32) * 0.1;
                c.graphics.sharpen = if next < 0.0 { -1.0 } else { next.clamp(0.0, 1.0) };
                mark_custom_gfx(c);
            });
        }
        QolAction::CycleVolFog => {
            let _ = update_qol(|c| { c.graphics.volumetric_fog = next_tri(c.graphics.volumetric_fog); mark_custom_gfx(c); });
        }
        QolAction::CycleSsfs => {
            let _ = update_qol(|c| { c.graphics.fog_scattering_ssfs = next_tri(c.graphics.fog_scattering_ssfs); mark_custom_gfx(c); });
        }
        QolAction::CycleSnowParticles => {
            let _ = update_qol(|c| { c.graphics.snow_particles = next_tri(c.graphics.snow_particles); mark_custom_gfx(c); });
        }
        QolAction::CycleLumenGi => {
            use lutt_qol_schema::LumenGiMode::*;
            let _ = update_qol(|c| {
                c.graphics.lumen_gi = match c.graphics.lumen_gi {
                    Vanilla => FastLumen,
                    FastLumen => Lumen,
                    Lumen => UltraLowLumen,
                    UltraLowLumen => Off,
                    Off => Vanilla,
                };
                mark_custom_gfx(c);
            });
        }
        QolAction::CycleLumenRefl => {
            use lutt_qol_schema::LumenReflMode::*;
            let _ = update_qol(|c| { c.graphics.lumen_reflections = match c.graphics.lumen_reflections { Vanilla => Lumen, Lumen => Ssr, Ssr => Off, Off => Vanilla }; mark_custom_gfx(c); });
        }
        QolAction::StepShadowQuality => {
            let _ = update_qol(|c| { c.graphics.shadow_quality = if c.graphics.shadow_quality >= 3 { -1 } else { c.graphics.shadow_quality + 1 }; mark_custom_gfx(c); });
        }
        QolAction::StepSceneryQuality => {
            let _ = update_qol(|c| {
                let next = if c.graphics.view_distance_quality >= 3 { -1 } else { c.graphics.view_distance_quality + 1 };
                c.graphics.view_distance_quality = next;
                c.graphics.effects_quality = next;
                c.graphics.foliage_quality = next;
                c.graphics.post_process_quality = next;
                mark_custom_gfx(c);
            });
        }
        QolAction::CycleVsm => {
            let _ = update_qol(|c| { c.graphics.virtual_shadow_maps = next_tri(c.graphics.virtual_shadow_maps); mark_custom_gfx(c); });
        }
        QolAction::CycleMotionBlur => {
            let _ = update_qol(|c| { c.graphics.motion_blur = next_tri(c.graphics.motion_blur); mark_custom_gfx(c); });
        }
        QolAction::RestoreGraphicsVanilla => {
            match crate::graphics::restore_vanilla_defaults() {
                Ok(()) => st.status_msg = "Restored vanilla graphics defaults.".to_string(),
                Err(e) => st.status_msg = e,
            }
        }
        // Visuals & Audio
        QolAction::ToggleRememberViewMode => {
            let _ = update_qol(|c| c.camera.remember_view_mode = !c.camera.remember_view_mode);
        }
        QolAction::CycleViewMode => {
            let _ = update_qol(|c| c.camera.last_view_mode = next_view_mode(c.camera.last_view_mode));
        }
        QolAction::ResetCamera => {
            st.status_msg = if crate::camera_photo::trigger_camera_reset() { "Camera reset." } else { "Load a neighborhood to reset camera." }.to_string();
        }
        QolAction::ToggleHideHud => {
            let hidden = crate::hud_reticle::toggle_hide_hud();
            st.status_msg = if hidden { "HUD hidden." } else { "HUD visible." }.to_string();
        }
        QolAction::StepHudScale(d) => {
            let _ = update_qol(|c| c.reticle_hud.hud_scale = (c.reticle_hud.hud_scale + (d as f32) * 0.01).clamp(0.85, 1.50));
        }
        QolAction::StepSubtitleScale(d) => {
            let _ = update_qol(|c| c.reticle_hud.subtitle_scale = (c.reticle_hud.subtitle_scale + (d as f32) * 0.01).clamp(0.85, 1.50));
        }
        QolAction::CycleReticleStyle => {
            let _ = update_qol(|c| c.reticle_hud.reticle_style = next_reticle_style(c.reticle_hud.reticle_style));
        }
        QolAction::SetReticleColor(col) => {
            let _ = update_qol(|c| c.reticle_hud.reticle_color = col);
        }
        QolAction::StepReticleScale(d) => {
            let _ = update_qol(|c| c.reticle_hud.reticle_scale = (c.reticle_hud.reticle_scale + (d as f32) * 0.01).clamp(0.75, 2.0));
        }
        QolAction::StepPhotoSpeed(d) => {
            let _ = update_qol(|c| c.camera.photo_freecam_speed = (c.camera.photo_freecam_speed + (d as f32) * 0.01).clamp(0.25, 4.0));
        }
        QolAction::TogglePhotoHideHud => {
            let _ = update_qol(|c| c.camera.photo_hide_hud = !c.camera.photo_hide_hud);
        }
        QolAction::StepPhotoDof(d) => {
            st.photo.dof_fstop = if st.photo.dof_fstop >= 16.0 { 1.4 } else { (st.photo.dof_fstop + d as f32 * 1.4).clamp(1.4, 16.0) };
            push_photo_pp(st);
        }
        QolAction::StepPhotoExposure(d) => {
            st.photo.exposure_bias = if st.photo.exposure_bias >= 3.0 { -3.0 } else { (st.photo.exposure_bias + d as f32 * 0.5).clamp(-3.0, 3.0) };
            push_photo_pp(st);
        }
        QolAction::StepPhotoVignette(d) => {
            st.photo.vignette = if st.photo.vignette >= 1.0 { 0.0 } else { (st.photo.vignette + d as f32 * 0.2).clamp(0.0, 1.0) };
            push_photo_pp(st);
        }
        QolAction::StepPhotoBloom(d) => {
            st.photo.bloom = if st.photo.bloom >= 2.0 { 0.0 } else { (st.photo.bloom + d as f32 * 0.5).clamp(0.0, 2.0) };
            push_photo_pp(st);
        }
        QolAction::StepPhotoRoll(d) => {
            st.photo.roll_deg = if st.photo.roll_deg >= 25.0 { -25.0 } else { (st.photo.roll_deg + d as f32).clamp(-25.0, 25.0) };
            push_photo_pp(st);
        }
        QolAction::StepAudioMaster(d) => {
            let _ = update_qol(|c| c.audio.master_pct = (c.audio.master_pct as i32 + d).clamp(0, 100) as u8);
            crate::audio_mixer::force_reapply_audio();
        }
        QolAction::StepAudioMusic(d) => {
            let _ = update_qol(|c| c.audio.music_pct = (c.audio.music_pct as i32 + d).clamp(0, 100) as u8);
            crate::audio_mixer::force_reapply_audio();
        }
        QolAction::StepAudioSfx(d) => {
            let _ = update_qol(|c| c.audio.sfx_pct = (c.audio.sfx_pct as i32 + d).clamp(0, 100) as u8);
            crate::audio_mixer::force_reapply_audio();
        }
        QolAction::StepAudioDialogue(d) => {
            let _ = update_qol(|c| c.audio.dialogue_pct = (c.audio.dialogue_pct as i32 + d).clamp(0, 100) as u8);
            crate::audio_mixer::force_reapply_audio();
        }
        QolAction::ToggleMuteUnfocused => { let _ = update_qol(|c| c.audio.mute_unfocused = !c.audio.mute_unfocused); crate::audio_mixer::force_reapply_audio(); }
        QolAction::ToggleIntroMute => { let _ = update_qol(|c| c.audio.enforce_intro_mute = !c.audio.enforce_intro_mute); }
        QolAction::ToggleFixFootsteps => { let _ = update_qol(|c| c.audio.fix_looping_footsteps = !c.audio.fix_looping_footsteps); }
        QolAction::ReapplyAudio => { crate::audio_mixer::force_reapply_audio(); st.status_msg = "Reapplied audio levels.".to_string(); }
        // Deco & Saves
        QolAction::OpenDecoPicker => return ActionEffect::TogglePicker,
        QolAction::ToggleDecoDrawerEnabled => { let _ = update_qol(|c| c.deco_qol.picker_drawer_enabled = !c.deco_qol.picker_drawer_enabled); }
        QolAction::ToggleScrollCableTension => { let _ = update_qol(|c| c.deco_qol.scroll_cable_tension = !c.deco_qol.scroll_cable_tension); }
        QolAction::ToggleFlushWallAlign => { let _ = update_qol(|c| c.deco_qol.flush_wall_align = !c.deco_qol.flush_wall_align); }
        QolAction::ToggleQuickRotate90 => { let _ = update_qol(|c| c.deco_qol.quick_rotate_90_enabled = !c.deco_qol.quick_rotate_90_enabled); }
        QolAction::StepBulbDensity(d) => {
            let _ = update_qol(|c| c.deco_qol.bulb_density_multiplier = (c.deco_qol.bulb_density_multiplier + d as f32 * 0.1).clamp(0.5, 2.0));
        }
        QolAction::DecoRedo => set_res(st, crate::deco_qol::trigger_redo().map(|_| "Redid last decoration change.".to_string())),
        QolAction::DecoRotate90(axis) => set_res(st, crate::deco_qol::trigger_rotate_90(axis).map(|_| "Rotated 90 degrees.".to_string())),
        QolAction::DecoTension(d) => set_res(st, crate::deco_qol::adjust_cable_tension(d as f32).map(|_| "Updated cable tension.".to_string())),
        QolAction::SaveBlueprint => {
            let name = st.bp_draft.trim().to_string();
            if name.is_empty() {
                st.status_msg = "Type a blueprint name first.".to_string();
            } else {
                let res = crate::deco_qol::export_blueprint(&name);
                if res.is_ok() {
                    st.bp_draft.clear();
                }
                set_res(st, res.map(|s| format!("Saved blueprint: {s}")));
                st.refresh_tab_data();
            }
        }
        QolAction::ImportBlueprint(idx) => {
            if let Some(slug) = st.cached_blueprints.get(idx).cloned() {
                set_res(st, crate::deco_qol::import_blueprint(&slug).map(|n| format!("Queued {n} items from {slug}.")));
            }
        }
        QolAction::PageBlueprints(d) => {
            let pages = st.cached_blueprints.len().div_ceil(BLUEPRINTS_PER_PAGE).max(1) as i32;
            st.bp_page = (st.bp_page as i32 + d).clamp(0, pages - 1) as usize;
        }
        QolAction::ToggleRollingBackups => { let _ = update_qol(|c| c.saves.rolling_backup_enabled = !c.saves.rolling_backup_enabled); }
        QolAction::StepBackupInterval(d) => {
            let _ = update_qol(|c| c.saves.rolling_backup_interval_mins = (c.saves.rolling_backup_interval_mins as i32 + d * 5).clamp(1, 120) as u32);
        }
        QolAction::StepBackupKeep(d) => {
            let _ = update_qol(|c| c.saves.rolling_backup_keep_count = (c.saves.rolling_backup_keep_count as i32 + d).clamp(1, 15) as u32);
        }
        QolAction::BackupNow => {
            set_res(st, crate::saves::trigger_backup_now("manual").map(|_| "Save backup created.".to_string()));
            st.refresh_tab_data();
        }
        QolAction::CreateSoloProfile => {
            let name = st.prof_draft.trim().to_string();
            if name.is_empty() {
                st.status_msg = "Type a save slot name first.".to_string();
            } else {
                let res = crate::saves::create_solo_profile(&name);
                if res.is_ok() {
                    st.prof_draft.clear();
                }
                set_res(st, res.map(|id| format!("Created slot: {id}")));
                st.refresh_tab_data();
            }
        }
        QolAction::SwitchSoloProfile(idx) => {
            if let Some(id) = st.cached_profiles.profiles.get(idx).map(|p| p.id.clone()) {
                set_res(st, crate::saves::switch_solo_profile(&id).map(|_| format!("Switched to slot: {id}")));
                st.refresh_tab_data();
            }
        }
        QolAction::PageProfiles(d) => {
            let pages = st.cached_profiles.profiles.len().div_ceil(PROFILES_PER_PAGE).max(1) as i32;
            st.prof_page = (st.prof_page as i32 + d).clamp(0, pages - 1) as usize;
        }
        // Fixes
        QolAction::ToggleGuardVKey => { let _ = update_qol(|c| c.bugfixes.guard_v_key_fullscreen = !c.bugfixes.guard_v_key_fullscreen); }
        QolAction::ToggleFixPauseStick => { let _ = update_qol(|c| c.bugfixes.fix_cursor_and_pause_stick = !c.bugfixes.fix_cursor_and_pause_stick); }
        QolAction::ToggleSoloPauseWorld => { let _ = update_qol(|c| c.bugfixes.solo_pause_world = !c.bugfixes.solo_pause_world); }
        QolAction::ToggleClipCursor => { let _ = update_qol(|c| c.bugfixes.clip_cursor_in_gameplay = !c.bugfixes.clip_cursor_in_gameplay); }
        QolAction::ToggleAutoDismissTips => { let _ = update_qol(|c| c.bugfixes.auto_dismiss_stuck_tips = !c.bugfixes.auto_dismiss_stuck_tips); }
        QolAction::ToggleFixCableSlack => { let _ = update_qol(|c| c.bugfixes.fix_cable_slack_lock = !c.bugfixes.fix_cable_slack_lock); }
        QolAction::ToggleRepairUnlitBulbs => { let _ = update_qol(|c| c.bugfixes.repair_unlit_bulbs = !c.bugfixes.repair_unlit_bulbs); }
        QolAction::ToggleSoloCutsceneSkip => { let _ = update_qol(|c| c.bugfixes.solo_cutscene_skip = !c.bugfixes.solo_cutscene_skip); }
        QolAction::ToggleRepairAchievements => { let _ = update_qol(|c| c.bugfixes.repair_achievements = !c.bugfixes.repair_achievements); }
        QolAction::DismissTipsNow => {
            st.status_msg = if crate::bugfixes::dismiss_stuck_tips() { "Cleared help overlay." } else { "No stuck help overlay found." }.to_string();
        }
        QolAction::TriggerUnstuck => set_res(st, crate::bugfixes::trigger_unstuck().map(|_| "Moved back to a safe spot.".to_string())),
        QolAction::SkipCutsceneNow => {
            st.status_msg = if crate::cutscene_skip::request_skip_now() { "Skipped active cutscene." } else { "No skippable cutscene playing." }.to_string();
        }
        // Creative & Flight
        QolAction::RequestCreativeOptInToggle => {
            if creative_snapshot().solo_creative_opt_in {
                set_res(st, crate::creative_tools::set_creative_opt_in(false).map(|_| "Creative tools turned off.".to_string()));
            } else {
                effect = ActionEffect::OpenCreativeConfirm;
            }
        }
        QolAction::ConfirmCreativeOptInEnable => {
            set_res(st, crate::creative_tools::set_creative_opt_in(true).map(|_| "Backup saved. Creative tools enabled.".to_string()));
            effect = ActionEffect::CloseCreativeConfirm;
        }
        QolAction::CancelCreativeOptInPrompt => return ActionEffect::CloseCreativeConfirm,
        QolAction::SetTimeOfDay(preset) => set_res(st, crate::time_of_day::set_preset(preset).map(|_| format!("Time of day: {}", preset.label()))),
        QolAction::SetFlightMode(mode) => set_res(st, crate::flight::set_flight_mode(mode).map(|_| format!("Flight mode: {mode:?}"))),
        QolAction::ToggleFreeShopping => { let _ = update_creative(|c| c.solo_free_shopping = !c.solo_free_shopping); }
        QolAction::ToggleUnlimitedLights => { let _ = update_creative(|c| c.solo_unlimited_lights = !c.solo_unlimited_lights); }
        QolAction::StepWalkSpeed(d) => { let _ = update_creative(|c| c.solo_walk_speed_pct = (c.solo_walk_speed_pct as i32 + d).clamp(100, 200) as u16); }
        QolAction::StepJumpBoost(d) => { let _ = update_creative(|c| c.solo_jump_boost_pct = (c.solo_jump_boost_pct as i32 + d).clamp(100, 150) as u16); }
        QolAction::GrantCoins(amt) => set_res(st, crate::creative_tools::grant_coins(amt).map(|_| format!("Added {amt} coins."))),
        QolAction::FillCheer => set_res(st, crate::creative_tools::fill_cheer().map(|_| "Cheer meter filled.".to_string())),
        QolAction::UnlockAllDecorations => set_res(st, crate::creative_tools::unlock_all_decorations().map(|_| "All decorations unlocked.".to_string())),
        QolAction::UnlockAllOutfits => set_res(st, crate::creative_tools::unlock_all_outfits().map(|_| "All outfits unlocked.".to_string())),
        QolAction::UnlockAllTowns => set_res(st, crate::creative_tools::unlock_all_towns().map(|_| "All neighborhoods unlocked.".to_string())),
        // Deco Picker Drawer
        QolAction::PickerClose => return ActionEffect::ClosePicker,
        QolAction::PickerClearSearch => { st.picker.query.clear(); st.picker.page = 0; st.refresh_picker_data(); return ActionEffect::RebuildPicker; }
        QolAction::PickerSetCategory(idx) => {
            st.picker.category_idx = (idx as usize).min(PICKER_CATEGORIES.len() - 1);
            st.picker.page = 0;
            st.refresh_picker_data();
            return ActionEffect::RebuildPicker;
        }
        QolAction::PickerToggleFavorites => {
            st.picker.favorites_only = !st.picker.favorites_only;
            st.picker.page = 0;
            st.refresh_picker_data();
            return ActionEffect::RebuildPicker;
        }
        QolAction::PickerSelectRecent(idx) => {
            if let Some(style_id) = st.picker.cached_recent.get(idx).cloned() {
                let _ = crate::deco_qol::select_decoration(&style_id);
                let _ = push_recent(&style_id);
                st.refresh_picker_data();
                return ActionEffect::RebuildPicker;
            }
            return ActionEffect::None;
        }
        QolAction::PickerSelectItem(idx) => {
            if let Some(style_id) = st.picker.cached_items.get(idx).map(|e| e.style_id.clone()) {
                let _ = crate::deco_qol::select_decoration(&style_id);
                let _ = push_recent(&style_id);
                st.refresh_picker_data();
                return ActionEffect::RebuildPicker;
            }
            return ActionEffect::None;
        }
        QolAction::PickerToggleFavItem(idx) => {
            if let Some(style_id) = st.picker.cached_items.get(idx).map(|e| e.style_id.clone()) {
                let _ = crate::deco_qol::toggle_favorite(&style_id);
                st.refresh_picker_data();
                return ActionEffect::RebuildPicker;
            }
            return ActionEffect::None;
        }
        QolAction::PickerPage(d) => {
            let pages = st.picker.cached_items.len().div_ceil(PICKER_ROWS_PER_PAGE).max(1) as i32;
            st.picker.page = (st.picker.page as i32 + d).clamp(0, pages - 1) as usize;
            return ActionEffect::RebuildPicker;
        }
    }
    let _ = qol_snapshot();
    effect
}

fn push_photo_pp(st: &QolUiState) {
    crate::camera_photo::set_photo_pp_overrides(st.photo.dof_fstop, st.photo.exposure_bias, st.photo.vignette, st.photo.bloom, st.photo.roll_deg);
}

fn push_recent(style_id: &str) -> Result<(), String> {
    update_qol(|c| {
        c.deco_qol.recent.retain(|s| s != style_id);
        c.deco_qol.recent.insert(0, style_id.to_string());
        c.deco_qol.recent.truncate(lutt_qol_schema::MAX_RECENT_DECORATIONS);
    })
    .map(|_| ())
}

fn set_res(st: &mut QolUiState, res: Result<String, String>) {
    match res {
        Ok(msg) => {
            toast::push(msg.clone(), ToastKind::Success);
            st.status_msg = msg;
        }
        Err(err) => {
            toast::push(err.clone(), ToastKind::Warning);
            st.status_msg = err;
        }
    }
}
