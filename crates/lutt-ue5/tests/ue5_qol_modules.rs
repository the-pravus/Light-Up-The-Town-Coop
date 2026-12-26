//! Unit tests for ConsoleManager flag guards, UHT offset constants, AOB parsing,
//! and fail-closed behavior on uninitialized EngineGlobals.

use lutt_ue5::aob::{is_critical_symbol_name, parse_pattern, EngineGlobals};
use lutt_ue5::aob_table::{SymbolSlot, VERIFIED_AOBS};
use lutt_ue5::achievements_ue::{activate_callback_proxy, cache_achievements, write_achievement_progress};
use lutt_ue5::audio_ue::{bink_set_volume, set_output_bus_volume, set_rtpc_value, stop_actor};
use lutt_ue5::camera_ue::{
    get_camera_fov, get_local_player_aspect_constraint, get_player_controller_show_mouse_cursor,
    offsets as cam_offsets, set_camera_fov, set_local_player_aspect_constraint,
    AspectRatioAxisConstraint,
};
use lutt_ue5::cvar::{
    classify_cvar_flags, dump_cvar_flags_matrix, find_cvar, get_console_manager, set_cvar_safe,
    CvarWriteResult, ECVF_CHEAT, ECVF_DEFAULT, ECVF_READ_ONLY, ECVF_SCALABILITY,
    ECVF_SET_BY_CODE, ECVF_SET_BY_CONSOLE, ECVF_SET_BY_MASK, ECVF_UNREGISTERED,
};
use lutt_ue5::uobject::{FArrayProperty, UObject};
use lutt_ue5::user_settings::{get_game_user_settings, offsets as gus_offsets, FIntPoint};
use lutt_ue5::types::FText;
use core::mem::{offset_of, size_of};

#[test]
fn test_all_aob_patterns_parse_and_cvar_symbols_are_optional() {
    assert_eq!(VERIFIED_AOBS.len(), 42);
    for spec in VERIFIED_AOBS {
        let parsed = parse_pattern(spec.pattern)
            .unwrap_or_else(|e| panic!("pattern failed for {}: {e}", spec.name));
        assert!(!parsed.is_empty());
    }
    assert!(!is_critical_symbol_name("IConsoleManager::SetupSingleton"));
    assert!(!is_critical_symbol_name("IConsoleManager::Singleton"));
    assert!(!is_critical_symbol_name("FConsoleManager::FindConsoleVariable"));
    assert!(!is_critical_symbol_name("FConsoleManager::ProcessUserConsoleInput"));

    let slots: Vec<SymbolSlot> = VERIFIED_AOBS.iter().map(|s| s.slot).collect();
    assert!(slots.contains(&SymbolSlot::IConsoleManagerSetupSingleton));
    assert!(slots.contains(&SymbolSlot::IConsoleManagerSingleton));
    assert!(slots.contains(&SymbolSlot::FConsoleManagerFindCvar));
    assert!(slots.contains(&SymbolSlot::FConsoleManagerProcessInput));
}

#[test]
fn test_cvar_flag_guards_match_ue54_shipping_layout() {
    assert_eq!(ECVF_CHEAT, 0x01);
    assert_eq!(ECVF_READ_ONLY, 0x04);
    assert_eq!(ECVF_UNREGISTERED, 0x08);
    assert_eq!(ECVF_SCALABILITY, 0x40);
    assert_eq!(ECVF_SET_BY_CONSOLE, 0x0D00_0000);
    assert_eq!(ECVF_SET_BY_CODE, 0x0E00_0000);
    assert!(ECVF_SET_BY_CODE > ECVF_SET_BY_CONSOLE);
    assert_eq!(ECVF_SET_BY_CODE & ECVF_SET_BY_MASK, ECVF_SET_BY_CODE);

    assert_eq!(classify_cvar_flags(ECVF_DEFAULT), Ok(()));
    assert_eq!(classify_cvar_flags(ECVF_SCALABILITY | ECVF_SET_BY_CONSOLE), Ok(()));
    assert_eq!(classify_cvar_flags(ECVF_READ_ONLY), Err(CvarWriteResult::ReadOnly));
    assert_eq!(classify_cvar_flags(ECVF_CHEAT), Err(CvarWriteResult::CheatBlocked));
    assert_eq!(classify_cvar_flags(ECVF_UNREGISTERED), Err(CvarWriteResult::NotFound));
    assert_eq!(
        classify_cvar_flags(ECVF_READ_ONLY | ECVF_SCALABILITY),
        Err(CvarWriteResult::ReadOnly)
    );
}

#[test]
fn test_verified_abi_and_uht_offset_constants() {
    assert_eq!(size_of::<FText>(), 0x10);
    assert_eq!(size_of::<FArrayProperty>(), 0x80);
    assert_eq!(offset_of!(FArrayProperty, array_flags), 0x70);
    assert_eq!(offset_of!(FArrayProperty, inner), 0x78);

    assert_eq!(size_of::<FIntPoint>(), 8);
    assert_eq!(gus_offsets::B_USE_VSYNC, 0x28);
    assert_eq!(gus_offsets::RESOLUTION_SIZE_X, 0x88);
    assert_eq!(gus_offsets::RESOLUTION_SIZE_Y, 0x8C);
    assert_eq!(gus_offsets::FULLSCREEN_MODE, 0xA0);
    assert_eq!(gus_offsets::LAST_CONFIRMED_FULLSCREEN_MODE, 0xA4);
    assert_eq!(gus_offsets::PREFERRED_FULLSCREEN_MODE, 0xA8);
    assert_eq!(gus_offsets::FRAME_RATE_LIMIT, 0xB8);

    assert_eq!(cam_offsets::ULOCAL_PLAYER_ASPECT_RATIO_AXIS_CONSTRAINT, 0xB8);
    assert_eq!(cam_offsets::UCAMERA_FIELD_OF_VIEW, 0x230);
    assert_eq!(cam_offsets::UCAMERA_ASPECT_RATIO, 0x24C);
    assert_eq!(cam_offsets::UCAMERA_ASPECT_RATIO_AXIS_CONSTRAINT, 0x250);
    assert_eq!(cam_offsets::UCAMERA_CONSTRAIN_ASPECT_RATIO_BYTE, 0x251);
    assert_eq!(cam_offsets::UCAMERA_CONSTRAIN_ASPECT_RATIO_MASK, 0x01);
    assert_eq!(cam_offsets::UCAMERA_POST_PROCESS_SETTINGS, 0x2F0);
    assert_eq!(cam_offsets::USCENE_CAPTURE_2D_POST_PROCESS_SETTINGS, 0x310);
    assert_eq!(cam_offsets::APLAYER_CAMERA_MANAGER_DEFAULT_FOV, 0x2A8);
    assert_eq!(cam_offsets::USPRING_ARM_TARGET_ARM_LENGTH, 0x230);
    assert_eq!(cam_offsets::USPRING_ARM_ENABLE_CAMERA_LAG_BYTE, 0x270);
    assert_eq!(cam_offsets::USPRING_ARM_ENABLE_CAMERA_LAG_MASK, 0x20);
    assert_eq!(cam_offsets::USPRING_ARM_CAMERA_LAG_SPEED, 0x274);
    assert_eq!(cam_offsets::APLAYER_CONTROLLER_SHOW_MOUSE_CURSOR_BYTE, 0x544);
    assert_eq!(cam_offsets::APLAYER_CONTROLLER_SHOW_MOUSE_CURSOR_MASK, 0x01);

    assert_eq!(AspectRatioAxisConstraint::MaintainXFOV as u8, 0);
    assert_eq!(AspectRatioAxisConstraint::MaintainYFOV as u8, 1);
    assert_eq!(AspectRatioAxisConstraint::MajorAxisFOV as u8, 2);
    assert_eq!(AspectRatioAxisConstraint::from_u8(1), Some(AspectRatioAxisConstraint::MaintainYFOV));
    assert_eq!(AspectRatioAxisConstraint::from_u8(9), None);
}

#[test]
fn test_fail_closed_on_zeroed_globals_and_null_objects() {
    let g = EngineGlobals::default();
    let null_obj: *mut UObject = core::ptr::null_mut();

    unsafe {
        assert!(get_console_manager(&g).is_none());
        assert!(find_cvar(&g, "t.MaxFPS").is_none());
        assert_eq!(set_cvar_safe(&g, "t.MaxFPS", "60"), CvarWriteResult::NotReady);
        let matrix = dump_cvar_flags_matrix(&g, &["t.MaxFPS", "r.SSFS"]);
        assert_eq!(matrix.len(), 2);
        assert!(!matrix[0].found);
        assert!(!matrix[1].found);

        assert!(get_game_user_settings(&g).is_none());
        assert!(get_local_player_aspect_constraint(&g, null_obj).is_none());
        assert!(!set_local_player_aspect_constraint(&g, null_obj, AspectRatioAxisConstraint::MaintainYFOV));
        assert!(get_camera_fov(&g, null_obj).is_none());
        assert!(!set_camera_fov(&g, null_obj, 90.0));
        assert!(!set_camera_fov(&g, null_obj, f32::NAN));
        assert!(get_player_controller_show_mouse_cursor(&g, null_obj).is_none());

        assert!(set_rtpc_value(&g, null_obj, 1.0, 0, null_obj, "Volume_SFX").is_err());
        assert!(set_output_bus_volume(&g, 0.5, null_obj).is_err());
        assert!(stop_actor(&g, null_obj).is_err());
        assert!(bink_set_volume(&g, null_obj, 0.5).is_err());

        assert!(cache_achievements(&g, null_obj, null_obj).is_err());
        assert!(write_achievement_progress(&g, null_obj, null_obj, "10-coins", 100.0, 0).is_err());
        assert!(activate_callback_proxy(&g, null_obj).is_err());
    }
}
