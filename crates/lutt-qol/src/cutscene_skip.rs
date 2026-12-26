//! Solo cutscene and intro sequence skip helper with tail-frame and ambient blacklists.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use lutt_ue5::{
    global_name_pool, is_readable_range, resolve_property_offset, with_mod_call_guard,
    EngineGlobals, FName, UFunction, UObject,
};

use crate::bridge::{host_bridge, BridgeDecision};
use crate::config_store;
use crate::runtime::logger;
use crate::ui_core::registry::ue_ui;
use crate::world_state;

/// Minimum time remaining (seconds) before a sequence end so UE-223753 tail-frame state stays valid.
pub const TAIL_GUARD_SECS: f32 = 0.35;

/// Ambient sequences that must never be skipped or treated as story cutscenes.
pub const AMBIENT_BP_SEQUENCES: &[&str] = &[
    "Sequence_Bathroom",
    "Sequence_Sledding",
    "Skating01",
];

const STORY_ALLOWLIST: &[&str] = &[
    "LS_01a_ArrivingHome",
    "LS_01b_BarnScene",
    "LS_01_CamMoveFromBarn",
    "LS_01_ReturnCamToPlayer",
    "LS_HomeTutEnd",
    "LS_Suburb01Intro",
    "LS_EmileMeet",
    "LS_Market_EmileStandInteraction",
    "LS_PowersOut",
    "LS_TreeDecorateStart",
    "LS_StormHome",
    "LS_Tower",
    "LS_Market02_Intro",
    "LS_TowerIntro",
    "Lutt_OpeningDrive_v03",
    "Lutt_OpeningDrive_v04",
    "FMS_OpeningDrive_Bnk",
];

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static PENDING_SKIP: AtomicBool = AtomicBool::new(false);
static SKIP_COUNT: AtomicU64 = AtomicU64::new(0);
static STATE: OnceLock<Mutex<SkipState>> = OnceLock::new();

#[derive(Default)]
struct SkipState {
    active_sequence: String,
    active_remaining_secs: Option<f32>,
    movie_active: bool,
    opening_cutscene_finished_seen: bool,
    cooldown_secs: f32,
}

fn state_lock() -> &'static Mutex<SkipState> {
    STATE.get_or_init(|| Mutex::new(SkipState::default()))
}

fn has_forbidden_path_chars(path: &str) -> bool {
    path.is_empty()
        || path.contains("..")
        || path.contains('\\')
        || path.chars().any(char::is_control)
}

/// Checks whether a sequence name or path is eligible for solo cutscene skipping.
pub fn is_skippable_sequence(seq_name_or_path: &str) -> bool {
    if has_forbidden_path_chars(seq_name_or_path) {
        return false;
    }
    let trimmed = seq_name_or_path.trim();
    if trimmed.contains('/') && !trimmed.starts_with("/Game/") {
        return false;
    }
    if trimmed.contains("/BPSequences/") {
        return false;
    }
    let leaf = trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .split('.')
        .next()
        .unwrap_or(trimmed);
    let lower = trimmed.to_ascii_lowercase();
    if leaf.starts_with("LS_Inactive")
        || leaf.starts_with("CinemaLoop_")
        || leaf.starts_with("Seq_Snoring")
        || leaf == "LS_MainMenu_Continue"
        || leaf == "LS_StoryCutscene"
        || leaf == "LS_Unknown"
        || lower.contains("nora")
        || lower.contains("bellflower")
        || lower.contains("tutorial")
        || AMBIENT_BP_SEQUENCES.contains(&leaf)
    {
        return false;
    }
    // Opening drive movie and known story sequences are always eligible; reject generic ambient names.
    if STORY_ALLOWLIST.contains(&leaf) {
        return true;
    }
    leaf.strip_prefix("LS_").is_some_and(|rest| !rest.is_empty())
        || leaf.strip_suffix("_Bnk").is_some_and(|rest| !rest.is_empty())
}

/// Checks whether a skip is safe given sequence name and remaining playback duration.
pub fn can_skip_sequence(seq_name_or_path: &str, remaining_secs: Option<f32>, movie_active: bool) -> bool {
    if !config_store::qol_snapshot().bugfixes.solo_cutscene_skip {
        return false;
    }
    if let Some(rem) = remaining_secs {
        if !rem.is_finite() || rem <= TAIL_GUARD_SECS {
            return false;
        }
    }
    if movie_active {
        return true;
    }
    is_skippable_sequence(seq_name_or_path)
}

pub fn init(globals: &'static EngineGlobals) {
    let _ = GLOBALS.set(globals);
    INITIALIZED.store(true, Ordering::Release);
    PENDING_SKIP.store(false, Ordering::Release);
    if let Ok(mut st) = state_lock().lock() {
        *st = SkipState::default();
    }
}

pub fn on_engine_tick(dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !INITIALIZED.load(Ordering::Acquire) {
            return;
        }
        let safe_dt = world_state::sanitize_dt(dt, 0.25);
        if let Ok(mut st) = state_lock().lock() {
            st.cooldown_secs = (st.cooldown_secs - safe_dt).max(0.0);
        }
        if !PENDING_SKIP.swap(false, Ordering::AcqRel) {
            return;
        }
        if let Some(g) = GLOBALS.get().copied() {
            let _ = execute_skip_on_game_thread(g);
        }
    }));
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if !INITIALIZED.load(Ordering::Acquire) || obj.is_null() || func.is_null() {
            return false;
        }
        let Some(g) = GLOBALS.get().copied() else {
            return false;
        };
        unsafe { observe_cutscene_event(g, obj as *mut UObject, func as *mut UFunction, parms) }
    }))
    .unwrap_or(false)
}

pub fn shutdown() {
    INITIALIZED.store(false, Ordering::Release);
    PENDING_SKIP.store(false, Ordering::Release);
    if let Ok(mut st) = state_lock().lock() {
        *st = SkipState::default();
    }
}

/// Requests an immediate guarded skip for the currently playing story cutscene or intro movie.
pub fn request_skip_now() -> bool {
    if !config_store::qol_snapshot().bugfixes.solo_cutscene_skip {
        return false;
    }
    if host_bridge().on_cutscene_skip_input() != BridgeDecision::ApplyLocally {
        return false;
    }
    if !world_state::is_cinematic_playing() {
        let movie = state_lock().lock().map(|s| s.movie_active).unwrap_or(false);
        if !movie {
            return false;
        }
    }
    if let Some(g) = GLOBALS.get().copied() {
        if execute_skip_on_game_thread(g) {
            return true;
        }
    }
    PENDING_SKIP.store(true, Ordering::Release);
    true
}

unsafe fn observe_cutscene_event(
    g: &EngineGlobals,
    obj: *mut UObject,
    func: *mut UFunction,
    parms: *mut c_void,
) -> bool {
    let Some(pool) = global_name_pool(g) else {
        return false;
    };
    if (*obj).class_private.is_null() {
        return false;
    }
    let Some(cls) = pool.resolve_name((*(*obj).class_private).base.base.base.name_private) else {
        return false;
    };
    let Some(fn_name) = pool.resolve_name((*func).base.base.base.name_private) else {
        return false;
    };
    match (cls.as_str(), fn_name.as_str()) {
        ("UI_MovieCutscenePlayer_C", "Construct") => {
            if let Ok(mut st) = state_lock().lock() {
                st.movie_active = true;
                st.active_sequence = "Lutt_OpeningDrive_v04".to_string();
            }
        }
        ("UI_MovieCutscenePlayer_C", "Destruct") => {
            if let Ok(mut st) = state_lock().lock() {
                st.movie_active = false;
                if st.active_sequence.starts_with("Lutt_OpeningDrive") {
                    st.active_sequence.clear();
                }
            }
        }
        ("BP_CinematicManager_C", "PlayCutscene")
        | ("BP_CinematicManager_C", "StartCutscene") => {
            if let Some(seq) = read_fname_param(g, func, parms) {
                if let Ok(mut st) = state_lock().lock() {
                    st.active_sequence = seq;
                }
            }
        }
        ("BP_CinematicManager_C", "SkipCutscene") => {
            let snap = state_lock()
                .lock()
                .map(|s| (s.active_sequence.clone(), s.active_remaining_secs, s.movie_active))
                .unwrap_or_default();
            if !can_skip_sequence(&snap.0, snap.1, snap.2) && !snap.0.is_empty() {
                return true;
            }
        }
        _ => {}
    }
    false
}

unsafe fn read_fname_param(g: &EngineGlobals, _func: *mut UFunction, parms: *mut c_void) -> Option<String> {
    if parms.is_null() || !is_readable_range(parms as usize, size_of::<FName>()) {
        return None;
    }
    let pool = global_name_pool(g)?;
    let name = *(parms as *const FName);
    if name.is_none() {
        return None;
    }
    pool.resolve_name(name)
}

fn execute_skip_on_game_thread(g: &EngineGlobals) -> bool {
    let Ok(st) = state_lock().lock() else {
        return false;
    };
    if st.cooldown_secs > 0.0 {
        return false;
    }
    let active_seq = st.active_sequence.clone();
    let movie_active = st.movie_active;
    drop(st);

    unsafe {
        if movie_active {
            if skip_movie_player_ue(g) {
                SKIP_COUNT.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut st) = state_lock().lock() {
                    st.movie_active = false;
                    st.opening_cutscene_finished_seen = true;
                    st.cooldown_secs = 0.5;
                }
                return true;
            }
        }
        let Some((cm, remaining)) = find_playing_cinematic_and_remaining(g) else {
            return false;
        };
        if let Ok(mut st) = state_lock().lock() {
            st.active_remaining_secs = remaining;
        }
        if !can_skip_sequence(&active_seq, remaining, false) {
            logger::info(
                "CUTSCENE_SKIP",
                &format!("blocked skip seq={active_seq} rem={remaining:?}"),
            );
            return false;
        }
        if let Some(skip_fn) = ue_ui::find_fn_on_obj(g, cm, "SkipCutscene") {
            let called = with_mod_call_guard(|| {
                let mut p = ue_ui::DynParams::new();
                p.call(g, cm, skip_fn).is_ok()
            });
            if called {
                SKIP_COUNT.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut st) = state_lock().lock() {
                    st.cooldown_secs = 0.5;
                }
                logger::info("CUTSCENE_SKIP", &format!("skipped seq={active_seq} rem={remaining:?}"));
                return true;
            }
        }
    }
    false
}

unsafe fn find_playing_cinematic_and_remaining(g: &EngineGlobals) -> Option<(*mut UObject, Option<f32>)> {
    for cm in ue_ui::find_live_objects_by_class(g, "BP_CinematicManager_C") {
        let playing = ue_ui::find_fn_on_obj(g, cm, "GetIsCinematicPlaying")
            .and_then(|f| {
                let mut p = ue_ui::DynParams::new();
                p.call(g, cm, f).ok()?;
                p.read_prop::<u8>(g, f, "Playing")
                    .or_else(|| p.read_prop::<u8>(g, f, "ReturnValue"))
                    .map(|v| v != 0)
            })
            .unwrap_or(false);
        if !playing {
            continue;
        }
        let remaining = ue_ui::read_obj_prop(g, cm, "ActiveSequencePlayer")
            .or_else(|| ue_ui::read_obj_prop(g, cm, "SequencePlayer"))
            .and_then(|sp| read_player_remaining_secs(g, sp));
        return Some((cm, remaining));
    }
    None
}

unsafe fn read_player_remaining_secs(g: &EngineGlobals, player: *mut UObject) -> Option<f32> {
    let cur = read_frame_seconds(g, player, "GetCurrentTime")?;
    let end = read_frame_seconds(g, player, "GetEndTime")
        .or_else(|| read_frame_seconds(g, player, "GetDuration"))?;
    Some((end - cur).max(0.0))
}

unsafe fn read_frame_seconds(g: &EngineGlobals, player: *mut UObject, fn_name: &str) -> Option<f32> {
    let f = ue_ui::find_fn_on_obj(g, player, fn_name)?;
    let mut p = ue_ui::DynParams::new();
    p.call(g, player, f).ok()?;
    // FQualifiedFrameTime holds FFrameTime (int32 frame + float sub) and FFrameRate (num/den).
    p.read_prop::<f32>(g, f, "ReturnValue")
}

unsafe fn skip_movie_player_ue(g: &EngineGlobals) -> bool {
    let mut handled = false;
    with_mod_call_guard(|| {
        for movie in ue_ui::find_live_objects_by_class(g, "UI_MovieCutscenePlayer_C") {
            mark_opening_cutscene_finished(g);
            for fn_name in ["FinishCutscene", "OnVideoEnd", "SkipMovie", "RemoveSelfWidgetFromStack"] {
                if let Some(f) = ue_ui::find_fn_on_obj(g, movie, fn_name) {
                    let mut p = ue_ui::DynParams::new();
                    if p.call(g, movie, f).is_ok() {
                        handled = true;
                        break;
                    }
                }
            }
        }
    });
    handled
}

unsafe fn mark_opening_cutscene_finished(g: &EngineGlobals) {
    let Some(pool) = global_name_pool(g) else {
        return;
    };
    for gi in ue_ui::find_live_objects_by_class(g, "GameInstance_LUTT_C") {
        let Some(su) = ue_ui::read_obj_prop(g, gi, "CurrentUserSave") else {
            continue;
        };
        if su.is_null() || (*su).class_private.is_null() {
            continue;
        }
        if let Some(info) = resolve_property_offset(&(*(*su).class_private).base, pool, "OpeningCutsceneFinished") {
            let _ = lutt_ue5::write_bool_property(su as *mut u8, &info, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_blacklist_and_tail_guard() {
        let _guard = crate::ui_core::UI_TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!is_skippable_sequence("Sequence_Bathroom"));
        assert!(!is_skippable_sequence("Sequence_Sledding"));
        assert!(!is_skippable_sequence("Skating01"));
        assert!(!is_skippable_sequence("/Game/BPSequences/Foo.Foo"));
        assert!(!is_skippable_sequence("LS_InactiveIdle"));
        assert!(!is_skippable_sequence("CinemaLoop_Snow"));
        assert!(!is_skippable_sequence("Seq_Snoring"));
        assert!(!is_skippable_sequence("LS_MainMenu_Continue"));
        assert!(!is_skippable_sequence("LS_NoraIntro"));
        assert!(!is_skippable_sequence("BellflowerTutorial"));
        assert!(!is_skippable_sequence("LS_StoryCutscene"));
        assert!(!is_skippable_sequence("LS_Unknown"));
        assert!(is_skippable_sequence("LS_Suburb01Intro"));
        assert!(is_skippable_sequence("Lutt_OpeningDrive_v03"));
        assert!(is_skippable_sequence("LS_TowerIntro"));

        let _ = config_store::update_qol(|c| c.bugfixes.solo_cutscene_skip = true);
        assert!(!can_skip_sequence("LS_TowerIntro", Some(0.20), false));
        assert!(!can_skip_sequence("LS_TowerIntro", Some(0.35), false));
        assert!(!can_skip_sequence("LS_TowerIntro", Some(f32::NAN), false));
        assert!(can_skip_sequence("LS_TowerIntro", Some(1.50), false));
        assert!(can_skip_sequence("Sequence_Bathroom", Some(2.0), true));
        assert!(!can_skip_sequence("Sequence_Bathroom", Some(2.0), false));
        let _ = config_store::update_qol(|c| c.bugfixes.solo_cutscene_skip = false);
        assert!(!can_skip_sequence("LS_TowerIntro", Some(5.0), false));
    }
}
