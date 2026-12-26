use lutt_qol_schema::*;
use std::collections::HashSet;

#[test]
fn controls_config_roundtrip_and_qol_hotkeys_defaults() {
    let legacy_toml = r#"
schema_version = 1
[accessibility]
scissor_hold_seconds = 5.0
"#;
    let parsed = ControlsConfig::from_toml_str(legacy_toml).expect("legacy controls parse");
    assert_eq!(parsed.accessibility.scissor_hold_seconds, 1.0);
    assert_eq!(parsed.qol_hotkeys.hide_hud, "F10");
    assert_eq!(parsed.qol_hotkeys.deco_picker, "F3");
    assert_eq!(parsed.qol_hotkeys.camera_reset, "None");
    assert_eq!(parsed.qol_hotkeys.deco_redo, "None");
    assert_eq!(parsed.qol_hotkeys.deco_rotate_90, "None");
    assert_eq!(parsed.qol_hotkeys.quick_backup, "None");

    let mut cfg = parsed.clone();
    cfg.qol_hotkeys.hide_hud = "  ".to_string();
    cfg.qol_hotkeys.deco_rotate_90 = "R".to_string();
    cfg.accessibility.scissor_hold_seconds = f32::NAN;
    cfg.sanitize();
    assert_eq!(cfg.qol_hotkeys.hide_hud, "F10");
    assert_eq!(cfg.accessibility.scissor_hold_seconds, 0.50);

    let encoded = cfg.to_toml_string().expect("serialize controls");
    let decoded = ControlsConfig::from_toml_str(&encoded).expect("deserialize controls");
    assert_eq!(decoded, cfg);
}

#[test]
fn qol_config_roundtrip_clamping_and_preset_expansion() {
    let mut cfg = QolConfig::default();
    assert!(!cfg.bugfixes.solo_pause_world);
    assert!(!cfg.bugfixes.clip_cursor_in_gameplay);
    assert_eq!(cfg.saves.active_solo_profile, "default");

    cfg.display.fps_cap = 999;
    cfg.display.main_menu_fps_cap = 5;
    cfg.display.fov_degrees = 200.0;
    cfg.graphics.screen_percentage = 10.0;
    cfg.graphics.tsr_history_pct = 175;
    cfg.graphics.sharpen = 3.0;
    cfg.graphics.shadow_quality = 9;
    cfg.camera.photo_freecam_speed = 9.0;
    cfg.reticle_hud.reticle_scale = 0.1;
    cfg.reticle_hud.hud_scale = 9.0;
    cfg.reticle_hud.subtitle_scale = f32::NAN;
    cfg.audio.master_pct = 250;
    cfg.deco_qol.bulb_density_multiplier = 4.0;
    cfg.deco_qol.recent = (0..12).map(|i| format!("item_{i}")).collect();
    cfg.saves.active_solo_profile = "../bad".to_string();
    cfg.saves.rolling_backup_keep_count = 99;
    cfg.saves.rolling_backup_interval_mins = 0;
    cfg.sanitize();

    assert_eq!(cfg.display.fps_cap, 360);
    assert_eq!(cfg.display.main_menu_fps_cap, 24);
    assert_eq!(cfg.display.fov_degrees, 110.0);
    assert_eq!(cfg.graphics.screen_percentage, 50.0);
    assert_eq!(cfg.graphics.tsr_history_pct, 200);
    assert_eq!(cfg.graphics.sharpen, 1.0);
    assert_eq!(cfg.graphics.shadow_quality, 3);
    assert_eq!(cfg.camera.photo_freecam_speed, 4.0);
    assert_eq!(cfg.reticle_hud.reticle_scale, 0.75);
    assert_eq!(cfg.reticle_hud.hud_scale, 1.50);
    assert_eq!(cfg.reticle_hud.subtitle_scale, 1.0);
    assert_eq!(cfg.audio.master_pct, 100);
    assert_eq!(cfg.deco_qol.bulb_density_multiplier, 2.0);
    assert_eq!(cfg.deco_qol.recent.len(), 8);
    assert_eq!(cfg.saves.active_solo_profile, "default");
    assert_eq!(cfg.saves.rolling_backup_keep_count, 15);
    assert_eq!(cfg.saves.rolling_backup_interval_mins, 1);

    cfg.apply_graphics_preset(GraphicsPreset::Balanced);
    assert_eq!(cfg.display.fps_cap, 60);
    assert_eq!(cfg.display.main_menu_fps_cap, 30);
    assert_eq!(cfg.graphics.upscale_preset, UpscalePreset::Quality67);
    assert_eq!(cfg.graphics.screen_percentage, 67.0);
    assert_eq!(cfg.graphics.lumen_gi, LumenGiMode::Vanilla);
    assert_eq!(cfg.graphics.lumen_reflections, LumenReflMode::Ssr);

    cfg.apply_graphics_preset(GraphicsPreset::LaptopSaver);
    assert_eq!(cfg.display.fps_cap, 60);
    assert_eq!(cfg.display.main_menu_fps_cap, 30);
    assert_eq!(cfg.graphics.upscale_preset, UpscalePreset::Balanced58);
    assert_eq!(cfg.graphics.screen_percentage, 58.0);
    assert_eq!(cfg.graphics.lumen_gi, LumenGiMode::Vanilla);
    assert_eq!(cfg.graphics.lumen_reflections, LumenReflMode::Ssr);

    cfg.apply_graphics_preset(GraphicsPreset::LowEndIgpu);
    assert_eq!(cfg.display.fps_cap, 40);
    assert_eq!(cfg.graphics.screen_percentage, 50.0);
    assert_eq!(cfg.graphics.snow_particles, TriToggle::Off);
    assert_eq!(cfg.graphics.virtual_shadow_maps, TriToggle::Off);
    assert_eq!(cfg.graphics.lumen_gi, LumenGiMode::Vanilla);

    cfg.apply_graphics_preset(GraphicsPreset::D3DMetalMac);
    assert_eq!(cfg.display.fps_cap, 60);
    assert_eq!(cfg.graphics.screen_percentage, 67.0);
    assert_eq!(cfg.graphics.lumen_gi, LumenGiMode::Vanilla);
    assert_eq!(cfg.graphics.lumen_reflections, LumenReflMode::Off);

    // Backward compatibility: older qol.toml values still deserialize cleanly.
    for (raw, expected) in [
        ("Vanilla", LumenGiMode::Vanilla),
        ("Lumen", LumenGiMode::Lumen),
        ("FastLumen", LumenGiMode::FastLumen),
        ("UltraLowLumen", LumenGiMode::UltraLowLumen),
        ("Off", LumenGiMode::Off),
    ] {
        let legacy = format!("[graphics]\nlumen_gi = \"{raw}\"\n");
        let parsed = QolConfig::from_toml_str(&legacy).expect("legacy lumen_gi parse");
        assert_eq!(parsed.graphics.lumen_gi, expected);
    }

    let toml_str = cfg.to_toml_string().expect("serialize qol");
    let round = QolConfig::from_toml_str(&toml_str).expect("deserialize qol");
    assert_eq!(round, cfg);
}

#[test]
fn creative_config_taint_and_clamping() {
    let mut c = CreativeConfig::default();
    assert!(!c.solo_creative_opt_in);
    assert_eq!(c.flight_mode, FlightMode::Off);
    assert_eq!(c.solo_time_of_day, TimeOfDayPreset::Auto);
    assert!(c.mark_profile_tainted("slot_alpha"));
    assert!(!c.mark_profile_tainted("SLOT_ALPHA"));
    assert!(c.is_profile_tainted("slot_alpha"));
    assert!(!c.is_profile_tainted("default"));

    c.solo_walk_speed_pct = 999;
    c.solo_jump_boost_pct = 10;
    c.creative_tainted_profiles.push("  ".to_string());
    c.creative_tainted_profiles.push("Slot_Alpha".to_string());
    c.sanitize();
    assert_eq!(c.solo_walk_speed_pct, MAX_MOVE_SPEED_PCT);
    assert_eq!(c.solo_jump_boost_pct, MIN_JUMP_BOOST_PCT);
    assert_eq!(c.creative_tainted_profiles.len(), 1);

    let s = c.to_toml_string().expect("serialize creative");
    assert_eq!(CreativeConfig::from_toml_str(&s).unwrap(), c);
}

#[test]
fn profiles_validation_and_catalog_sanitize() {
    assert!(validate_profile_id("default").is_ok());
    assert!(validate_profile_id("cozy_slot-2").is_ok());
    assert!(validate_profile_id("").is_err());
    assert!(validate_profile_id("../escape").is_err());
    assert!(validate_profile_id("CON").is_err());
    assert!(validate_profile_id("com1").is_err());
    assert!(validate_profile_id(&"a".repeat(49)).is_err());

    let mut cat = SoloProfileCatalog {
        schema_version: 9,
        active_profile_id: "missing".to_string(),
        profiles: vec![SoloProfileEntry {
            id: "slot2".to_string(),
            display_name: "  ".to_string(),
            ..Default::default()
        }],
    };
    cat.sanitize();
    assert_eq!(cat.schema_version, PROFILE_CATALOG_SCHEMA_VERSION);
    assert_eq!(cat.active_profile_id, "default");
    assert!(cat.find_profile("default").is_some());
    assert_eq!(cat.find_profile("slot2").unwrap().display_name, "slot2");
    let json = cat.to_json_string().unwrap();
    assert_eq!(SoloProfileCatalog::from_json_str(&json).unwrap(), cat);
}

#[test]
fn game_tables_and_blueprint_validation() {
    assert_eq!(ALL_DECORATION_STYLES.len(), 66);
    assert_eq!(ALL_CLOTHING_ITEM_PATHS.len(), 36);
    assert_eq!(CAMPAIGN_LOCATIONS.len(), 21);
    assert_eq!(NON_MAP_LOCATIONS.len(), 5);
    assert!(is_known_location("Suburb01"));
    assert!(is_known_location("HedgeMaze"));
    assert!(!is_known_location("NotAZone"));

    let style_set: HashSet<&str> = ALL_DECORATION_STYLES.iter().copied().collect();
    assert_eq!(style_set.len(), 66);
    for &p in ALL_DECORATION_STYLES {
        assert!(is_valid_decoration_style_path(p), "bad style {p}");
    }
    for &(p, _) in ALL_CLOTHING_ITEM_PATHS {
        assert!(is_valid_clothing_asset_path(p), "bad clothing {p}");
    }
    assert!(!is_story_cutscene_allowed("LS_StoryCutscene"));
    assert!(!is_story_cutscene_allowed("Sequence_Sledding"));
    assert!(is_story_cutscene_allowed("LS_Suburb01Intro"));

    let guid = Guid::from_hex("01234567-89ab-cdef-0123-456789abcdef").unwrap();
    assert_eq!(guid.to_hex(), "0123456789abcdef0123456789abcdef");

    let valid_item = BlueprintItem {
        style_path: ALL_DECORATION_STYLES[0].to_string(),
        class_path: None,
        pos: [10.0, 20.0, 30.0],
        rot_deg: [0.0, 90.0, 0.0],
        scale: [1.0, 1.0, 1.0],
        end_pos: Some([100.0, 20.0, 30.0]),
        bulb_spacing: Some(25.0),
        density: Some(1.25),
        rgb: Some([1.0, 0.8, 0.4]),
    };
    let mut bp = TownBlueprintV1 {
        name: "Test".to_string(),
        location_id: "Suburb01".to_string(),
        items: vec![valid_item.clone()],
        ..Default::default()
    };
    assert!(bp.validate().is_ok());

    let json = bp.to_json_string().unwrap();
    assert_eq!(TownBlueprintV1::from_json_str(&json).unwrap(), bp);

    bp.items[0].style_path = "/Game/Evil/DS_Fake.DS_Fake".to_string();
    assert!(bp.validate().is_err());
    bp.items[0] = valid_item.clone();
    bp.items[0].pos[0] = f64::NAN;
    assert!(bp.validate().is_err());
    bp.items[0] = valid_item.clone();
    bp.items[0].bulb_spacing = Some(4.9);
    assert!(bp.validate().is_err());
    bp.items[0] = valid_item.clone();
    bp.items[0].density = Some(2.5);
    assert!(bp.validate().is_err());
    bp.items[0] = valid_item.clone();
    bp.items[0].rgb = Some([1.2, 0.0, 0.0]);
    assert!(bp.validate().is_err());

    bp.items = vec![valid_item; MAX_BLUEPRINT_ITEMS + 1];
    assert!(bp.validate().is_err());
}

#[test]
fn input_conflict_solver_guards_confirm_and_links_photo_mode() {
    let mut solver = InputConflictSolver::with_stock_defaults();
    let confirm = ActionSlot::new(
        ImcContext::UserInterface,
        "IA_UI_Confirm",
        "kbm",
        DeviceSlot::Kbm,
    );
    assert_eq!(solver.check_bind(&confirm, None), BindCheck::AntiSoftlockBlocked);

    let jump = ActionSlot::new(
        ImcContext::HolidayDefault,
        "IA_Jump_H",
        "kbm",
        DeviceSlot::Kbm,
    );
    let jump_photo = ActionSlot::new(
        ImcContext::PhotoMode,
        "IA_Jump_H",
        "kbm",
        DeviceSlot::Kbm,
    );
    assert!(solver.apply_bind(&jump, Some("K"), false).is_ok());
    assert_eq!(solver.get(&jump_photo), Some("K"));

    let plan = resolve_look_invert_negate(&LookConfig {
        mouse_invert_y: true,
        controller_invert_y: false,
        ..Default::default()
    });
    assert!(plan.mouse_b_y && plan.mouse_needs_negate_modifier && plan.gamepad_b_y);
}
