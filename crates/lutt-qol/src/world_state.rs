//! Neutral local world, zone, loading screen, and player mode state tracker.

use core::mem::size_of;
use core::sync::atomic::{AtomicBool, Ordering};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use lutt_qol_schema::game_data::{is_known_location, CAMPAIGN_LOCATIONS, NON_MAP_LOCATIONS};
use lutt_ue5::{
    global_name_pool, is_engine_ready, is_readable_range, resolve_property_offset, EngineGlobals,
    FName, FNamePool, FString, UObject,
};
use serde::Serialize;

use crate::runtime::logger;
use crate::ui_core::registry::ue_ui;

static LOCAL_LOADING_SCREEN: AtomicBool = AtomicBool::new(false);
static CINEMATIC_PLAYING: AtomicBool = AtomicBool::new(false);
static PAUSE_MENU_OPEN: AtomicBool = AtomicBool::new(false);
static IN_BIKE: AtomicBool = AtomicBool::new(false);
static IN_WARDROBE: AtomicBool = AtomicBool::new(false);
static IN_PHOTO_MODE: AtomicBool = AtomicBool::new(false);
static WORLD_GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static WORLD_SNAPSHOT: OnceLock<Mutex<WorldStateSnapshot>> = OnceLock::new();
static POLL_ACCUM_SECS: OnceLock<Mutex<f32>> = OnceLock::new();

const WORLD_POLL_INTERVAL_SECS: f32 = 0.15;
const SLATE_VIS_COLLAPSED: u8 = 1;
const SLATE_VIS_HIDDEN: u8 = 2;

#[derive(Debug, Clone, Default, Serialize)]
pub struct WorldStateSnapshot {
    pub location_id: String,
    pub display_name: String,
    pub in_playable_world: bool,
    pub loading_screen: bool,
    pub cinematic_playing: bool,
    pub pause_menu_open: bool,
    pub in_bike: bool,
    pub in_wardrobe: bool,
    pub in_photo_mode: bool,
    pub zone_elapsed_secs: f32,
}

fn state_lock() -> &'static Mutex<WorldStateSnapshot> {
    WORLD_SNAPSHOT.get_or_init(|| Mutex::new(WorldStateSnapshot::default()))
}

pub fn init(globals: &'static EngineGlobals) {
    let _ = WORLD_GLOBALS.set(globals);
}

pub fn on_engine_tick(dt: f32) {
    let safe = sanitize_dt(dt, 0.25);
    let should_poll = {
        let m = POLL_ACCUM_SECS.get_or_init(|| Mutex::new(WORLD_POLL_INTERVAL_SECS));
        m.lock()
            .map(|mut acc| {
                *acc += safe;
                if *acc >= WORLD_POLL_INTERVAL_SECS {
                    *acc = 0.0;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false)
    };
    if should_poll {
        if let Some(g) = WORLD_GLOBALS.get().copied() {
            if is_engine_ready(g) {
                let _ = catch_unwind(AssertUnwindSafe(|| unsafe { poll_world_state(g) }));
            }
        }
    }
    if let Ok(mut st) = state_lock().lock() {
        st.zone_elapsed_secs += safe;
        st.loading_screen = LOCAL_LOADING_SCREEN.load(Ordering::Acquire);
        st.cinematic_playing = CINEMATIC_PLAYING.load(Ordering::Acquire);
        st.pause_menu_open = PAUSE_MENU_OPEN.load(Ordering::Acquire);
        st.in_bike = IN_BIKE.load(Ordering::Acquire);
        st.in_wardrobe = IN_WARDROBE.load(Ordering::Acquire);
        st.in_photo_mode = IN_PHOTO_MODE.load(Ordering::Acquire);
    }
}

unsafe fn is_widget_visible_live(g: &EngineGlobals, w: *mut UObject) -> bool {
    if !ue_ui::is_widget_active_in_viewport(g, w) {
        return false;
    }
    !matches!(
        ue_ui::get_widget_visibility(g, w),
        Some(SLATE_VIS_COLLAPSED) | Some(SLATE_VIS_HIDDEN)
    )
}

unsafe fn read_fname_or_fstring(
    obj: *mut UObject,
    pool: &FNamePool,
    prop_name: &str,
) -> Option<String> {
    if obj.is_null() || (*obj).class_private.is_null() {
        return None;
    }
    let info = resolve_property_offset(&(*(*obj).class_private).base, pool, prop_name)?;
    let addr = (obj as usize).checked_add(info.offset)?;
    if info.element_size == size_of::<FName>() as i32 {
        if !is_readable_range(addr, size_of::<FName>()) {
            return None;
        }
        let fnm = core::ptr::read_unaligned(addr as *const FName);
        return pool.resolve_name(fnm);
    }
    if info.element_size == size_of::<FString>() as i32 {
        if !is_readable_range(addr, size_of::<FString>()) {
            return None;
        }
        let fs = &*(addr as *const FString);
        let len = fs.data.len();
        if len <= 1 || len > 512 || fs.data.data.is_null() {
            return None;
        }
        if !is_readable_range(fs.data.data as usize, len * size_of::<u16>()) {
            return None;
        }
        let slice = core::slice::from_raw_parts(fs.data.data, len - 1);
        return Some(String::from_utf16_lossy(slice));
    }
    None
}

unsafe fn detect_active_zone_from_buckets(
    g: &EngineGlobals,
    world: *mut UObject,
    pool: &FNamePool,
    streaming_mgrs: &[*mut UObject],
    main_menus: &[*mut UObject],
) -> Option<String> {
    for &mgr in streaming_mgrs {
        for prop in ["CurrentLevelConfig", "CurrentLevelLoadConfigRow", "CurrentLocation"] {
            if let Some(s) = read_fname_or_fstring(mgr, pool, prop) {
                if normalize_location_id(&s).is_some() {
                    return Some(s);
                }
            }
        }
    }
    if main_menus.iter().any(|&w| is_widget_visible_live(g, w)) {
        return Some("Home_Int_MENU".to_string());
    }
    if let Some(raw_name) = pool.resolve_name((*world).name_private) {
        let trimmed = raw_name.trim();
        if !trimmed.is_empty()
            && !trimmed.eq_ignore_ascii_case("None")
            && !trimmed.eq_ignore_ascii_case("00_MasterLevel1")
        {
            return Some(trimmed.to_string());
        }
    }
    None
}

unsafe fn poll_world_state(g: &EngineGlobals) {
    let Some(world) = ue_ui::get_live_gworld(g) else { return };
    let Some(pool) = global_name_pool(g) else { return };

    // Single GUObjectArray pass covering all 5 tracked classes.
    let mut streaming_mgrs = Vec::new();
    let mut main_menus = Vec::new();
    let mut loading_screens = Vec::new();
    let mut movie_players = Vec::new();
    let mut cine_mgrs = Vec::new();
    for obj in ue_ui::find_live_objects_by_classes(
        g,
        &[
            "BP_LevelStreamingManager_C",
            "W_MainMenu_C",
            "Widget_LoadingScreen_C",
            "UI_MovieCutscenePlayer_C",
            "BP_CinematicManager_C",
        ],
    ) {
        if obj.is_null() || (*obj).class_private.is_null() {
            continue;
        }
        let Some(cls) = pool.resolve_name((*(*obj).class_private).base.base.base.name_private) else {
            continue;
        };
        match cls.as_str() {
            "BP_LevelStreamingManager_C" => streaming_mgrs.push(obj),
            "W_MainMenu_C" => main_menus.push(obj),
            "Widget_LoadingScreen_C" => loading_screens.push(obj),
            "UI_MovieCutscenePlayer_C" => movie_players.push(obj),
            "BP_CinematicManager_C" => cine_mgrs.push(obj),
            _ => {}
        }
    }

    if let Some(raw_zone) = detect_active_zone_from_buckets(g, world, pool, &streaming_mgrs, &main_menus) {
        let prev = current_location_id();
        set_current_location(&raw_zone);
        let next = current_location_id();
        if next != prev {
            logger::info(
                "WORLD_STATE",
                &format!("zone={next} raw={raw_zone} playable={}", is_playable_zone(&next)),
            );
        }
    }

    let loading = loading_screens.iter().any(|&w| is_widget_visible_live(g, w));
    set_local_loading_screen(loading);

    let movie_live = movie_players.iter().any(|&w| is_widget_visible_live(g, w));
    let cm_playing = if movie_live {
        true
    } else {
        cine_mgrs.iter().any(|&cm| {
            ue_ui::read_bool_prop(g, cm, "bIsPlaying")
                .or_else(|| ue_ui::read_bool_prop(g, cm, "IsPlaying"))
                .or_else(|| ue_ui::read_bool_prop(g, cm, "bPlayingCinematic"))
                .unwrap_or(false)
        })
    };
    set_cinematic_playing(cm_playing);

    let in_bike = ue_ui::get_primary_player_controller(g, world)
        .and_then(|pc| ue_ui::read_obj_prop(g, pc, "AcknowledgedPawn"))
        .is_some_and(|pawn| {
            if pawn.is_null()
                || !is_readable_range(pawn as usize, size_of::<UObject>())
                || (*pawn).class_private.is_null()
            {
                return false;
            }
            pool.resolve_name((*(*pawn).class_private).base.base.base.name_private)
                .is_some_and(|cls| cls.to_ascii_lowercase().contains("bike"))
        });
    set_in_bike(in_bike);
}

/// Clamp non-finite or excessive tick deltas to `[0.0, max]`.
#[inline]
pub fn sanitize_dt(dt: f32, max: f32) -> f32 {
    if dt.is_finite() && max.is_finite() && max >= 0.0 {
        dt.clamp(0.0, max)
    } else {
        0.0
    }
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn set_local_loading_screen(loading: bool) {
    LOCAL_LOADING_SCREEN.store(loading, Ordering::Release);
    if let Ok(mut st) = state_lock().lock() {
        st.loading_screen = loading;
    }
}

pub fn is_local_loading_screen() -> bool {
    LOCAL_LOADING_SCREEN.load(Ordering::Acquire)
}

pub fn set_cinematic_playing(playing: bool) {
    CINEMATIC_PLAYING.store(playing, Ordering::Release);
}

pub fn is_cinematic_playing() -> bool {
    CINEMATIC_PLAYING.load(Ordering::Acquire)
}

pub fn set_pause_menu_open(open: bool) {
    PAUSE_MENU_OPEN.store(open, Ordering::Release);
}

pub fn is_pause_menu_open() -> bool {
    PAUSE_MENU_OPEN.load(Ordering::Acquire)
}

pub fn set_in_bike(active: bool) {
    IN_BIKE.store(active, Ordering::Release);
}

pub fn is_in_bike() -> bool {
    IN_BIKE.load(Ordering::Acquire)
}

pub fn set_in_wardrobe(active: bool) {
    IN_WARDROBE.store(active, Ordering::Release);
}

pub fn is_in_wardrobe() -> bool {
    IN_WARDROBE.load(Ordering::Acquire)
}

pub fn set_in_photo_mode(active: bool) {
    IN_PHOTO_MODE.store(active, Ordering::Release);
}

pub fn is_in_photo_mode() -> bool {
    IN_PHOTO_MODE.load(Ordering::Acquire)
}

pub fn set_current_location(raw: &str) {
    let canon = normalize_location_id(raw).unwrap_or(raw.trim());
    let playable = is_playable_zone(canon);
    let disp = display_name_for_location(canon).to_string();
    if let Ok(mut st) = state_lock().lock() {
        if !st.location_id.eq_ignore_ascii_case(canon) {
            st.zone_elapsed_secs = 0.0;
        }
        st.location_id = canon.to_string();
        st.display_name = disp;
        st.in_playable_world = playable;
    }
}

pub fn current_location_id() -> String {
    state_lock().lock().map(|s| s.location_id.clone()).unwrap_or_default()
}

pub fn is_in_playable_world() -> bool {
    state_lock().lock().map(|s| s.in_playable_world).unwrap_or(false)
}

pub fn snapshot() -> WorldStateSnapshot {
    state_lock().lock().map(|s| s.clone()).unwrap_or_default()
}

/// Normalize UE map paths, streaming sublevel names, or display names to a canonical zone ID.
pub fn normalize_location_id(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clean = trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .split('.')
        .next()
        .unwrap_or(trimmed);
    if clean.eq_ignore_ascii_case("MainMenu") {
        return Some("Home_Int_MENU");
    }
    if clean.eq_ignore_ascii_case("Market_PostGame") {
        return Some("MarketPOSTGAME");
    }
    let stripped = clean
        .strip_suffix("_Default")
        .or_else(|| clean.strip_suffix("_CinematicIntro"))
        .or_else(|| clean.strip_suffix("_Cinematic"))
        .or_else(|| clean.strip_suffix("_CelebrationNight"))
        .or_else(|| clean.strip_suffix("_Dusk_NoInt"))
        .or_else(|| clean.strip_suffix("_NoInt"))
        .or_else(|| clean.strip_suffix("_Intro"))
        .unwrap_or(clean);
    let prefix_head = clean.split('_').next().unwrap_or(clean);

    for &(loc_id, disp, sav_prefix) in CAMPAIGN_LOCATIONS {
        if trimmed.eq_ignore_ascii_case(loc_id)
            || trimmed.eq_ignore_ascii_case(disp)
            || trimmed.eq_ignore_ascii_case(sav_prefix)
            || clean.eq_ignore_ascii_case(loc_id)
            || clean.eq_ignore_ascii_case(disp)
            || clean.eq_ignore_ascii_case(sav_prefix)
            || stripped.eq_ignore_ascii_case(loc_id)
            || stripped.eq_ignore_ascii_case(sav_prefix)
            || prefix_head.eq_ignore_ascii_case(loc_id)
        {
            return Some(loc_id);
        }
    }
    for &non_map in NON_MAP_LOCATIONS {
        if clean.eq_ignore_ascii_case(non_map) {
            return Some(non_map);
        }
    }
    None
}

pub fn display_name_for_location(location_id: &str) -> &'static str {
    if let Some((_, disp, _)) = CAMPAIGN_LOCATIONS
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(location_id))
    {
        return disp;
    }
    match location_id {
        "Home_Int_MENU" => "Main Menu",
        "Windmill01" => "Windmill",
        "HedgeMaze" => "Hedge Maze",
        "MarketPOSTGAME" => "Market (Postgame)",
        "Credits" => "Credits",
        _ => "Unknown Zone",
    }
}

pub fn is_playable_zone(location_id: &str) -> bool {
    !location_id.is_empty()
        && !location_id.eq_ignore_ascii_case("Home_Int_MENU")
        && !location_id.eq_ignore_ascii_case("Credits")
        && is_known_location(location_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_normalization_and_playable_flags() {
        assert_eq!(normalize_location_id("MainMenu"), Some("Home_Int_MENU"));
        assert_eq!(normalize_location_id("Market_PostGame"), Some("MarketPOSTGAME"));
        assert!(!is_playable_zone("Home_Int_MENU"));
        assert!(!is_playable_zone("Credits"));
        assert!(sanitize_dt(f32::NAN, 0.25) == 0.0);
        assert_eq!(sanitize_dt(1.0, 0.25), 0.25);
        set_current_location("MainMenu");
        assert!(!is_in_playable_world());
        assert_eq!(display_name_for_location("Home_Int_MENU"), "Main Menu");
    }
}
