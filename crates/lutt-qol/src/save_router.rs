//! Unified Layer 1 (`ProcessEvent`) and Layer 2 (`FGenericSaveGameSystem::GetSaveGamePath`)
//! save path router with precedence: ExternalOverride -> SoloProfile -> VanillaDefault.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::env;
use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use lutt_gvas::lutt_ops::{extract_user_options, graft_user_options, strip_user_options, upsert_single_user_option};
use lutt_gvas::{decode, encode, GvasString, PropertyTag, PropertyTypeName, PropertyValue};
use lutt_ue5::aob::parse_pattern;
use lutt_ue5::{
    call_original_process_event, fname_from_str, global_name_pool,
    install_detour, is_engine_ready, is_readable_range, read_bool_property, remove_detour,
    resolve_property_offset, EFindName, EngineGlobals, FMemory, FName, FNamePool, FProperty,
    FString, FStructProperty, UeFString, UFunction, UObject, UStruct,
};
use serde::Serialize;

use crate::runtime::logger;
use crate::runtime::win32::{
    to_wide_null, GetCurrentProcessId, GetCurrentThreadId, MoveFileExW,
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

pub const GET_SAVE_GAME_PATH_EXPECTED_RVA: usize = 0x03a1_ca80;
pub const GET_SAVE_GAME_PATH_AOB: &str =
    "48 89 5C 24 08 57 48 83 EC 20 49 8B F8 48 8B DA E8 ?? ?? ?? ?? \
     83 78 08 00 74 05 4C 8B 00 EB 07 4C 8D 05 ?? ?? ?? ?? 4C 8B CF \
     48 8D 15 ?? ?? ?? ?? 48 8B CB E8 ?? ?? ?? ?? 48 8B C3";
const EXPECTED_SAVE_FMT: &str = "%sSaveGames/%s.sav";
const BLOCKED_SLOT_NAME: &str = "Profiles/_blocked/rejected_path";
const UNRESOLVED_OFFSET: usize = usize::MAX;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveRouterError {
    InvalidSlotName(String),
    InvalidProfileId(String),
    CrossRouteBlocked(String),
    ProfileAlreadyExists(String),
    SourceSaveNotFound(String),
    Catalog(String),
    Gvas(String),
    Io(String),
}

impl fmt::Display for SaveRouterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSlotName(s) => write!(f, "invalid slot name: {s}"),
            Self::InvalidProfileId(s) => write!(f, "invalid profile id: {s}"),
            Self::CrossRouteBlocked(s) => write!(f, "blocked cross-profile save access: {s}"),
            Self::ProfileAlreadyExists(s) => write!(f, "profile already exists: {s}"),
            Self::SourceSaveNotFound(s) => write!(f, "source .sav files missing in {s}"),
            Self::Catalog(s) => write!(f, "catalog error: {s}"),
            Self::Gvas(s) => write!(f, "GVAS error: {s}"),
            Self::Io(s) => write!(f, "I/O error: {s}"),
        }
    }
}

impl std::error::Error for SaveRouterError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveRoute {
    VanillaDefault,
    SoloProfile { profile_id: String, rel_prefix: String },
    ExternalOverride { label: String, rel_prefix: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewriteOutcome {
    Rewritten(String),
    AlreadyRouted(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavePathDecision {
    PassThrough { already_routed: bool },
    Redirected(String),
    Rejected { reason: String },
}

#[derive(Default)]
struct RouterState {
    external_override: Option<(String, String)>,
    solo_profile: Option<(String, String)>,
    save_games_override: Option<PathBuf>,
}

static ROUTER_STATE: OnceLock<Mutex<RouterState>> = OnceLock::new();
static ROUTER_GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static WRITE_GUARD_ACTIVE: AtomicBool = AtomicBool::new(false);
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static ORIG_GET_SAVE_GAME_PATH: AtomicUsize = AtomicUsize::new(0);
static HOOKED_GET_SAVE_GAME_PATH_VA: AtomicUsize = AtomicUsize::new(0);
static HOOKED_GET_SAVE_GAME_PATH_RVA: AtomicUsize = AtomicUsize::new(0);
static GAME_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static PE_REWRITES: AtomicU64 = AtomicU64::new(0);
static PE_REJECTS: AtomicU64 = AtomicU64::new(0);
static PATH_REDIRECTS: AtomicU64 = AtomicU64::new(0);
static PATH_REJECTS: AtomicU64 = AtomicU64::new(0);

fn state_lock() -> &'static Mutex<RouterState> {
    ROUTER_STATE.get_or_init(|| Mutex::new(RouterState::default()))
}

pub fn active_route() -> SaveRoute {
    let Ok(st) = state_lock().lock() else {
        return SaveRoute::VanillaDefault;
    };
    if let Some((ref label, ref rel)) = st.external_override {
        return SaveRoute::ExternalOverride { label: label.clone(), rel_prefix: rel.clone() };
    }
    if let Some((ref id, ref rel)) = st.solo_profile {
        return SaveRoute::SoloProfile { profile_id: id.clone(), rel_prefix: rel.clone() };
    }
    SaveRoute::VanillaDefault
}

pub fn active_rel_prefix() -> Option<String> {
    match active_route() {
        SaveRoute::VanillaDefault => None,
        SaveRoute::SoloProfile { rel_prefix, .. }
        | SaveRoute::ExternalOverride { rel_prefix, .. } => Some(rel_prefix),
    }
}

pub fn set_solo_profile(profile_id: Option<&str>) -> Result<SaveRoute, SaveRouterError> {
    let Some(id) = profile_id.map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default")) else {
        if let Ok(mut st) = state_lock().lock() {
            st.solo_profile = None;
        }
        return Ok(active_route());
    };
    let clean = validate_route_token(id)?;
    let rel = format!("Profiles/{clean}");
    if let Ok(mut st) = state_lock().lock() {
        st.solo_profile = Some((clean, rel));
    }
    Ok(active_route())
}

pub fn set_external_override(label: Option<&str>, rel_prefix: Option<&str>) -> Result<SaveRoute, SaveRouterError> {
    let Ok(mut st) = state_lock().lock() else {
        return Ok(SaveRoute::VanillaDefault);
    };
    match (label, rel_prefix) {
        (Some(lbl), Some(rel)) => {
            let clean_rel = validate_slot_name(rel)?;
            st.external_override = Some((lbl.to_string(), clean_rel));
        }
        _ => st.external_override = None,
    }
    drop(st);
    Ok(active_route())
}

pub fn set_write_guard_active(active: bool) {
    WRITE_GUARD_ACTIVE.store(active, Ordering::Release);
}

pub fn is_write_guard_active() -> bool {
    WRITE_GUARD_ACTIVE.load(Ordering::Acquire)
}

pub fn set_save_games_dir_override(dir: Option<PathBuf>) {
    if let Ok(mut st) = state_lock().lock() {
        st.save_games_override = dir;
    }
}

pub fn format_saved_folder_name(suffix: Option<&str>) -> String {
    match suffix {
        Some(s) if !s.is_empty() => format!("Saved_{s}"),
        _ => "Saved".to_string(),
    }
}

pub fn resolve_saved_folder_name() -> String {
    let suffix = parse_saved_dir_suffix(&env::args().collect::<Vec<_>>());
    format_saved_folder_name(suffix.as_deref())
}

pub fn resolve_save_games_dir() -> PathBuf {
    if let Ok(st) = state_lock().lock() {
        if let Some(ref ov) = st.save_games_override {
            return ov.clone();
        }
    }
    if let Ok(root) = env::var("LUTT_TEST_SAVE_ROOT") {
        let trimmed = root.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            return if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("SaveGames")) {
                p
            } else {
                p.join("SaveGames")
            };
        }
    }
    let saved_folder = resolve_saved_folder_name();
    if let Ok(local_app) = env::var("LOCALAPPDATA") {
        if !local_app.trim().is_empty() {
            return PathBuf::from(local_app).join("LightUpTheTown").join(saved_folder).join("SaveGames");
        }
    }
    env::temp_dir().join("LightUpTheTown").join(saved_folder).join("SaveGames")
}

pub fn active_save_dir() -> PathBuf {
    let base = resolve_save_games_dir();
    match active_rel_prefix() {
        Some(rel) => base.join(rel),
        None => base,
    }
}

fn parse_saved_dir_suffix(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let s = args[i].trim();
        let lower = s.to_ascii_lowercase();
        let raw = if let Some(rest) = lower.strip_prefix("-saveddirsuffix=") {
            Some(s[s.len() - rest.len()..].trim().trim_matches('"'))
        } else if lower == "-saveddirsuffix" {
            args.get(i + 1).map(|n| n.trim().trim_matches('"'))
        } else {
            None
        };
        if let Some(val) = raw {
            if !val.is_empty() && !val.contains("..") && !val.contains(['/', '\\', ':', '\0']) {
                return Some(val.to_string());
            }
        }
        i += 1;
    }
    None
}

fn is_windows_reserved_device(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

pub fn validate_route_token(raw: &str) -> Result<String, SaveRouterError> {
    if raw.is_empty() || raw.len() > 64 {
        return Err(SaveRouterError::InvalidProfileId("length must be 1..=64".to_string()));
    }
    if raw.starts_with('.') || raw.eq_ignore_ascii_case("_blocked") || raw.eq_ignore_ascii_case("_guest_cache") {
        return Err(SaveRouterError::InvalidProfileId(format!("reserved token {raw:?}")));
    }
    if !raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return Err(SaveRouterError::InvalidProfileId(format!("disallowed characters in {raw:?}")));
    }
    if is_windows_reserved_device(raw) {
        return Err(SaveRouterError::InvalidProfileId(format!("reserved device name {raw:?}")));
    }
    Ok(raw.to_string())
}

pub fn validate_slot_name(raw: &str) -> Result<String, SaveRouterError> {
    if raw.is_empty() || raw.trim().is_empty() || raw.contains('\0') || raw.contains(':') || raw.contains("..") {
        return Err(SaveRouterError::InvalidSlotName(raw.to_string()));
    }
    if raw.chars().any(|c| c.is_control()) || raw.starts_with(['/', '\\']) || raw.ends_with(['/', '\\']) {
        return Err(SaveRouterError::InvalidSlotName(raw.to_string()));
    }
    let mut segs = Vec::new();
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() || seg == "." || seg == ".." || seg.ends_with(['.', ' '])
            || seg.chars().any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
            || is_windows_reserved_device(seg)
        {
            return Err(SaveRouterError::InvalidSlotName(format!("invalid segment {seg:?}")));
        }
        segs.push(seg);
    }
    Ok(segs.join("/"))
}

fn starts_with_prefix_ci(slot: &str, prefix_with_slash: &str) -> bool {
    slot.len() > prefix_with_slash.len()
        && slot
            .as_bytes()
            .get(..prefix_with_slash.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(prefix_with_slash.as_bytes()))
}

pub fn rewrite_slot_name_if_active(raw_slot: &str, active_prefix: &str) -> Result<RewriteOutcome, SaveRouterError> {
    let clean = validate_slot_name(raw_slot)?;
    let prefix_slash = format!("{active_prefix}/");
    if starts_with_prefix_ci(&clean, &prefix_slash) {
        return Ok(RewriteOutcome::AlreadyRouted(clean));
    }
    if starts_with_prefix_ci(&clean, "Profiles/") {
        return Err(SaveRouterError::CrossRouteBlocked(format!(
            "slot {clean:?} targets another profile than {active_prefix:?}"
        )));
    }
    Ok(RewriteOutcome::Rewritten(format!("{prefix_slash}{clean}")))
}

pub fn evaluate_save_game_path_guard(raw_slot: &str, active_prefix: Option<&str>) -> SavePathDecision {
    let clean = match validate_slot_name(raw_slot) {
        Ok(s) => s,
        Err(e) => return SavePathDecision::Rejected { reason: e.to_string() },
    };
    let Some(prefix) = active_prefix else {
        return SavePathDecision::PassThrough { already_routed: false };
    };
    match rewrite_slot_name_if_active(&clean, prefix) {
        Ok(RewriteOutcome::AlreadyRouted(_)) => SavePathDecision::PassThrough { already_routed: true },
        Ok(RewriteOutcome::Rewritten(new_slot)) => SavePathDecision::Redirected(new_slot),
        Err(e) => SavePathDecision::Rejected { reason: e.to_string() },
    }
}

/// Crash-safe atomic write via same-directory temporary file + `sync_all` + `MoveFileExW`.
pub fn atomic_write_bytes(target_path: &Path, bytes: &[u8]) -> Result<(), SaveRouterError> {
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| SaveRouterError::Io(format!("create_dir_all {}: {e}", parent.display())))?;
    }
    let pid = unsafe { GetCurrentProcessId() };
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let base = target_path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp_path = target_path.with_file_name(format!("{base}.tmp.{pid}.{seq}"));
    {
        let mut f = File::create(&tmp_path)
            .map_err(|e| SaveRouterError::Io(format!("create {}: {e}", tmp_path.display())))?;
        f.write_all(bytes)
            .map_err(|e| SaveRouterError::Io(format!("write {}: {e}", tmp_path.display())))?;
        f.sync_all()
            .map_err(|e| SaveRouterError::Io(format!("sync {}: {e}", tmp_path.display())))?;
    }
    let src_w = to_wide_null(&tmp_path.to_string_lossy());
    let dst_w = to_wide_null(&target_path.to_string_lossy());
    let ok = unsafe {
        MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)
    };
    if ok == 0 {
        let _ = fs::remove_file(&tmp_path);
        return Err(SaveRouterError::Io(format!("MoveFileExW failed for {}", target_path.display())));
    }
    Ok(())
}

pub const OPT_FIELD_STRING: &str = "String_10_975B7B7748458B67F1AD61BDDE4D4E9B";
pub const OPT_FIELD_FLOAT: &str = "Float_11_8AC068B9433A4C507EAC55B6A91BC35E";
pub const OPT_FIELD_INT: &str = "Int_12_31FBA0F442C6A5DBB501089159405075";
pub const OPT_FIELD_BOOL: &str = "Bool_9_2D885F624DD9B46D8AAD8DB0B88F645B";
pub const OPT_FIELD_COLOR: &str = "Color_20_301D4D1A4900676A4E0A09B295B71C04";
pub const OPT_FIELD_VECTOR: &str = "Vector_21_4C80B9334EDBE2F971843999160E41BE";
pub const OPT_FIELD_CHOICE_ID: &str = "ChoiceID_19_35F474A14F86BC25BBA40691BE3E9294";

#[derive(Debug, Clone, PartialEq)]
pub struct OptionSaveValue {
    pub string_val: String,
    pub float_val: f64,
    pub int_val: i32,
    pub bool_val: bool,
    pub color_bgra: [u8; 4],
    pub vector_val: [f64; 3],
    pub choice_id: String,
}

impl Default for OptionSaveValue {
    fn default() -> Self {
        Self {
            string_val: String::new(),
            float_val: 0.0,
            int_val: 0,
            bool_val: false,
            color_bgra: [0, 0, 0, 255],
            vector_val: [0.0, 0.0, 0.0],
            choice_id: String::new(),
        }
    }
}

impl OptionSaveValue {
    pub fn to_property_value(&self) -> PropertyValue {
        let color_type = PropertyTypeName {
            name: GvasString::from("StructProperty"),
            inners: vec![PropertyTypeName {
                name: GvasString::from("Color"),
                inners: vec![PropertyTypeName::simple("/Script/CoreUObject")],
            }],
        };
        let vector_type = PropertyTypeName {
            name: GvasString::from("StructProperty"),
            inners: vec![PropertyTypeName {
                name: GvasString::from("Vector"),
                inners: vec![PropertyTypeName::simple("/Script/CoreUObject")],
            }],
        };
        let bool_flags = if self.bool_val { lutt_gvas::tag_flags::BOOL_TRUE } else { 0 };
        PropertyValue::Struct(vec![
            PropertyTag { name: GvasString::from(OPT_FIELD_STRING), type_name: PropertyTypeName::simple("StrProperty"), flags: 0, array_index: None, property_guid: None, extensions: None, value: PropertyValue::Str(GvasString::new(&self.string_val)) },
            PropertyTag { name: GvasString::from(OPT_FIELD_FLOAT), type_name: PropertyTypeName::simple("DoubleProperty"), flags: 0, array_index: None, property_guid: None, extensions: None, value: PropertyValue::Double(self.float_val) },
            PropertyTag { name: GvasString::from(OPT_FIELD_INT), type_name: PropertyTypeName::simple("IntProperty"), flags: 0, array_index: None, property_guid: None, extensions: None, value: PropertyValue::Int32(self.int_val) },
            PropertyTag { name: GvasString::from(OPT_FIELD_BOOL), type_name: PropertyTypeName::simple("BoolProperty"), flags: bool_flags, array_index: None, property_guid: None, extensions: None, value: PropertyValue::Bool(self.bool_val) },
            PropertyTag { name: GvasString::from(OPT_FIELD_COLOR), type_name: color_type, flags: lutt_gvas::tag_flags::HAS_BINARY_OR_NATIVE_SERIALIZE, array_index: None, property_guid: None, extensions: None, value: PropertyValue::Color(self.color_bgra) },
            PropertyTag { name: GvasString::from(OPT_FIELD_VECTOR), type_name: vector_type, flags: lutt_gvas::tag_flags::HAS_BINARY_OR_NATIVE_SERIALIZE, array_index: None, property_guid: None, extensions: None, value: PropertyValue::Vector(self.vector_val) },
            PropertyTag { name: GvasString::from(OPT_FIELD_CHOICE_ID), type_name: PropertyTypeName::simple("StrProperty"), flags: 0, array_index: None, property_guid: None, extensions: None, value: PropertyValue::Str(GvasString::new(&self.choice_id)) },
        ])
    }
}

pub fn is_mod_internal_option_key(key: &str) -> bool {
    let t = key.trim();
    t.is_empty() || t.to_ascii_uppercase().starts_with("LUTT_MOD_")
}

pub fn strip_user_options_from_bytes(user_bytes: &[u8]) -> Result<(Vec<u8>, bool), SaveRouterError> {
    let mut gvas = decode(user_bytes).map_err(|e| SaveRouterError::Gvas(e.to_string()))?;
    let stripped = strip_user_options(&mut gvas).is_some();
    Ok((encode(&gvas), stripped))
}

pub fn graft_user_options_bytes(base_user_bytes: &[u8], target_user_bytes: &[u8]) -> Result<(Vec<u8>, bool), SaveRouterError> {
    let base = decode(base_user_bytes).map_err(|e| SaveRouterError::Gvas(e.to_string()))?;
    let Some(opts) = extract_user_options(&base) else {
        return Ok((target_user_bytes.to_vec(), false));
    };
    let mut target = decode(target_user_bytes).map_err(|e| SaveRouterError::Gvas(e.to_string()))?;
    graft_user_options(&mut target, opts);
    Ok((encode(&target), true))
}

pub fn graft_default_user_options_into_dir(save_games_dir: &Path, target_dir: &Path) -> Result<bool, SaveRouterError> {
    let src = save_games_dir.join("user_0.sav");
    let dst = target_dir.join("user_0.sav");
    if !src.is_file() || !dst.is_file() {
        return Ok(false);
    }
    let src_bytes = fs::read(&src).map_err(|e| SaveRouterError::Io(e.to_string()))?;
    let dst_bytes = fs::read(&dst).map_err(|e| SaveRouterError::Io(e.to_string()))?;
    let (merged, grafted) = graft_user_options_bytes(&src_bytes, &dst_bytes)?;
    if grafted {
        atomic_write_bytes(&dst, &merged)?;
    }
    Ok(grafted)
}

pub fn mirror_user_option_to_default(save_games_dir: &Path, key: &str, value: PropertyValue) -> Result<bool, SaveRouterError> {
    if is_mod_internal_option_key(key) {
        return Ok(false);
    }
    let dst = save_games_dir.join("user_0.sav");
    if !dst.is_file() {
        return Ok(false);
    }
    let bytes = fs::read(&dst).map_err(|e| SaveRouterError::Io(e.to_string()))?;
    let mut gvas = decode(&bytes).map_err(|e| SaveRouterError::Gvas(e.to_string()))?;
    upsert_single_user_option(&mut gvas, key, value).map_err(|e| SaveRouterError::Gvas(e.to_string()))?;
    atomic_write_bytes(&dst, &encode(&gvas))?;
    Ok(true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveStaticsFn {
    SaveGameToSlot,
    LoadGameFromSlot,
    DoesSaveGameExist,
    DeleteGameInSlot,
    AsyncSaveGameToSlot,
    AsyncLoadGameFromSlot,
}

impl SaveStaticsFn {
    const fn idx(self) -> usize {
        match self {
            Self::SaveGameToSlot => 0,
            Self::LoadGameFromSlot => 1,
            Self::DoesSaveGameExist => 2,
            Self::DeleteGameInSlot => 3,
            Self::AsyncSaveGameToSlot => 4,
            Self::AsyncLoadGameFromSlot => 5,
        }
    }

    const fn fallback_slot_offset(self) -> usize {
        match self {
            Self::SaveGameToSlot | Self::AsyncSaveGameToSlot => 0x08,
            Self::LoadGameFromSlot | Self::DoesSaveGameExist | Self::DeleteGameInSlot | Self::AsyncLoadGameFromSlot => 0x00,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::SaveGameToSlot => "SaveGameToSlot",
            Self::LoadGameFromSlot => "LoadGameFromSlot",
            Self::DoesSaveGameExist => "DoesSaveGameExist",
            Self::DeleteGameInSlot => "DeleteGameInSlot",
            Self::AsyncSaveGameToSlot => "AsyncSaveGameToSlot",
            Self::AsyncLoadGameFromSlot => "AsyncLoadGameFromSlot",
        }
    }
}

struct CachedFnameIds {
    ready: AtomicBool,
    save_game_to_slot: AtomicU32,
    load_game_from_slot: AtomicU32,
    does_save_game_exist: AtomicU32,
    delete_game_in_slot: AtomicU32,
    async_save_game_to_slot: AtomicU32,
    async_load_game_from_slot: AtomicU32,
    update_user_option: AtomicU32,
    gameplay_statics: AtomicU32,
}

static FNAME_IDS: CachedFnameIds = CachedFnameIds {
    ready: AtomicBool::new(false),
    save_game_to_slot: AtomicU32::new(0),
    load_game_from_slot: AtomicU32::new(0),
    does_save_game_exist: AtomicU32::new(0),
    delete_game_in_slot: AtomicU32::new(0),
    async_save_game_to_slot: AtomicU32::new(0),
    async_load_game_from_slot: AtomicU32::new(0),
    update_user_option: AtomicU32::new(0),
    gameplay_statics: AtomicU32::new(0),
};
static SLOT_OFFSETS: [AtomicUsize; 6] = [const { AtomicUsize::new(UNRESOLVED_OFFSET) }; 6];

thread_local! {
    static IN_MOD_SAVE_READ: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

type FnGetSaveGamePath = unsafe extern "C" fn(*mut c_void, *mut FString, *const u16, i32) -> *mut FString;

pub fn init(globals: &'static EngineGlobals) {
    let _ = ROUTER_GLOBALS.set(globals);
    cache_fname_ids(globals);
    match install_save_path_guard(globals) {
        Ok(rva) => logger::info("SAVE_ROUTER", &format!("get_save_game_path_hook=true rva=0x{rva:x}")),
        Err(err) => logger::warn("SAVE_ROUTER", &format!("get_save_game_path_hook=false err=\"{err}\"")),
    }
}

pub fn shutdown() {
    let va = HOOKED_GET_SAVE_GAME_PATH_VA.swap(0, Ordering::AcqRel);
    if va != 0 {
        let _ = unsafe { remove_detour(va) };
    }
    ORIG_GET_SAVE_GAME_PATH.store(0, Ordering::Release);
    HOOKED_GET_SAVE_GAME_PATH_RVA.store(0, Ordering::Release);
    GAME_THREAD_ID.store(0, Ordering::Release);
}

pub fn on_engine_tick() {
    GAME_THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
}

pub fn is_save_path_guard_installed() -> bool {
    HOOKED_GET_SAVE_GAME_PATH_VA.load(Ordering::Acquire) != 0
        && ORIG_GET_SAVE_GAME_PATH.load(Ordering::Acquire) != 0
}

pub fn save_path_guard_rva() -> Option<usize> {
    let rva = HOOKED_GET_SAVE_GAME_PATH_RVA.load(Ordering::Acquire);
    (rva != 0).then_some(rva)
}

fn cache_fname_ids(g: &EngineGlobals) {
    let resolve = |slot: &AtomicU32, name: &str| {
        if slot.load(Ordering::Relaxed) == 0 {
            if let Ok(fnm) = unsafe { fname_from_str(g, name, EFindName::Find) } {
                if fnm.comparison_index != 0 {
                    slot.store(fnm.comparison_index, Ordering::Release);
                }
            }
        }
    };
    resolve(&FNAME_IDS.save_game_to_slot, "SaveGameToSlot");
    resolve(&FNAME_IDS.load_game_from_slot, "LoadGameFromSlot");
    resolve(&FNAME_IDS.does_save_game_exist, "DoesSaveGameExist");
    resolve(&FNAME_IDS.delete_game_in_slot, "DeleteGameInSlot");
    resolve(&FNAME_IDS.async_save_game_to_slot, "AsyncSaveGameToSlot");
    resolve(&FNAME_IDS.async_load_game_from_slot, "AsyncLoadGameFromSlot");
    resolve(&FNAME_IDS.update_user_option, "UpdateUserOptionWithNewValue");
    resolve(&FNAME_IDS.gameplay_statics, "GameplayStatics");
    FNAME_IDS.ready.store(true, Ordering::Release);
}

struct FStringSwapGuard {
    target: *mut FString,
    saved: FString,
    temp: UeFString,
}

impl FStringSwapGuard {
    unsafe fn swap(target: *mut FString, temp: UeFString) -> Self {
        let saved = core::ptr::read(target);
        core::ptr::write(target, *temp.as_raw());
        Self { target, saved, temp }
    }
}

impl Drop for FStringSwapGuard {
    fn drop(&mut self) {
        unsafe {
            let cur = core::ptr::read(self.target);
            core::ptr::write(self.target, self.saved);
            if cur.data.data != self.temp.as_raw().data.data {
                *self.temp.as_raw_mut() = cur;
            }
        }
    }
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    if obj.is_null() || func.is_null() {
        return false;
    }
    let Some(g) = ROUTER_GLOBALS.get().copied() else {
        return false;
    };
    if !FNAME_IDS.ready.load(Ordering::Acquire) {
        cache_fname_ids(g);
    }
    let fn_id = unsafe { (*(func as *const UObject)).name_private.comparison_index };
    if fn_id == 0 {
        return false;
    }
    let upd_id = FNAME_IDS.update_user_option.load(Ordering::Relaxed);
    if upd_id != 0 && fn_id == upd_id {
        if active_rel_prefix().is_some() && !parms.is_null() {
            unsafe { try_mirror_update_user_option(g, func as *const UStruct, parms) };
        }
        return false;
    }
    let save_fn = if fn_id == FNAME_IDS.save_game_to_slot.load(Ordering::Relaxed) {
        Some(SaveStaticsFn::SaveGameToSlot)
    } else if fn_id == FNAME_IDS.load_game_from_slot.load(Ordering::Relaxed) {
        Some(SaveStaticsFn::LoadGameFromSlot)
    } else if fn_id == FNAME_IDS.does_save_game_exist.load(Ordering::Relaxed) {
        Some(SaveStaticsFn::DoesSaveGameExist)
    } else if fn_id == FNAME_IDS.delete_game_in_slot.load(Ordering::Relaxed) {
        Some(SaveStaticsFn::DeleteGameInSlot)
    } else if fn_id == FNAME_IDS.async_save_game_to_slot.load(Ordering::Relaxed) {
        Some(SaveStaticsFn::AsyncSaveGameToSlot)
    } else if fn_id == FNAME_IDS.async_load_game_from_slot.load(Ordering::Relaxed) {
        Some(SaveStaticsFn::AsyncLoadGameFromSlot)
    } else {
        None
    };
    let (Some(kind), false) = (save_fn, parms.is_null()) else {
        return false;
    };
    unsafe { handle_save_statics_call(g, kind, obj, func, parms) }
}

unsafe fn handle_save_statics_call(
    g: &EngineGlobals,
    save_fn: SaveStaticsFn,
    obj: *mut c_void,
    func: *mut c_void,
    parms: *mut c_void,
) -> bool {
    let gs_id = FNAME_IDS.gameplay_statics.load(Ordering::Relaxed);
    let func_uobj = func as *const UObject;
    if gs_id != 0 && !(*func_uobj).outer_private.is_null() {
        if (*(*func_uobj).outer_private).name_private.comparison_index != gs_id {
            return false;
        }
    }
    let mut slot_off = SLOT_OFFSETS[save_fn.idx()].load(Ordering::Acquire);
    if slot_off == UNRESOLVED_OFFSET {
        slot_off = global_name_pool(g)
            .and_then(|pool| resolve_property_offset(func as *const UStruct, pool, "SlotName"))
            .map(|info| info.offset)
            .unwrap_or_else(|| save_fn.fallback_slot_offset());
        SLOT_OFFSETS[save_fn.idx()].store(slot_off, Ordering::Release);
    }
    let slot_addr = (parms as usize).saturating_add(slot_off);
    if !is_readable_range(slot_addr, size_of::<FString>()) {
        return false;
    }
    let slot_ptr = slot_addr as *mut FString;
    let raw_slot = (*slot_ptr).to_rust_string();
    if let Err(err) = validate_slot_name(&raw_slot) {
        PE_REJECTS.fetch_add(1, Ordering::Relaxed);
        zero_return_value(func as *const UFunction, parms);
        logger::warn("SAVE_ROUTER_REJECT", &format!("fn={} err=\"{err}\"", save_fn.name()));
        return true;
    }
    let Some(prefix) = active_rel_prefix() else {
        if is_write_guard_active()
            && !IN_MOD_SAVE_READ.with(core::cell::Cell::get)
            && matches!(save_fn.name(), "SaveGameToSlot" | "AsyncSaveGameToSlot" | "DeleteGameInSlot")
        {
            zero_return_value(func as *const UFunction, parms);
            return true;
        }
        return false;
    };
    match rewrite_slot_name_if_active(&raw_slot, &prefix) {
        Ok(RewriteOutcome::AlreadyRouted(_)) => false,
        Ok(RewriteOutcome::Rewritten(rewritten)) => {
            let mem = FMemory::from_globals(g);
            if !mem.is_valid() {
                return false;
            }
            let Ok(ue_str) = UeFString::from_str(mem, &rewritten) else {
                PE_REJECTS.fetch_add(1, Ordering::Relaxed);
                zero_return_value(func as *const UFunction, parms);
                return true;
            };
            let _guard = FStringSwapGuard::swap(slot_ptr, ue_str);
            let res = call_original_process_event(obj, func, parms);
            drop(_guard);
            if res.is_ok() {
                PE_REWRITES.fetch_add(1, Ordering::Relaxed);
            }
            true
        }
        Err(err) => {
            PE_REJECTS.fetch_add(1, Ordering::Relaxed);
            zero_return_value(func as *const UFunction, parms);
            logger::warn("SAVE_ROUTER_REJECT", &format!("fn={} err=\"{err}\"", save_fn.name()));
            true
        }
    }
}

unsafe fn zero_return_value(func: *const UFunction, parms: *mut c_void) {
    let ret_off = (*func).return_value_offset as usize;
    let parms_sz = (*func).parms_size as usize;
    if ret_off != u16::MAX as usize && ret_off < parms_sz {
        let len = parms_sz - ret_off;
        if is_readable_range((parms as usize).saturating_add(ret_off), len) {
            core::ptr::write_bytes((parms as *mut u8).add(ret_off), 0, len);
        }
    }
}

unsafe fn try_mirror_update_user_option(g: &EngineGlobals, func_struct: *const UStruct, parms: *mut c_void) {
    let Some(pool) = global_name_pool(g) else {
        return;
    };
    let mut opt_key: Option<String> = None;
    let mut opt_val: Option<PropertyValue> = None;
    let mut field = (*func_struct).child_properties;
    while !field.is_null() {
        let prop = field as *const FProperty;
        let cls_name = if !(*field).class_private.is_null() {
            pool.resolve_name((*(*field).class_private).name)
        } else {
            None
        };
        let p_addr = (parms as usize).saturating_add((*prop).offset_internal.max(0) as usize);
        match cls_name.as_deref() {
            Some("StrProperty") if opt_key.is_none() && is_readable_range(p_addr, size_of::<FString>()) => {
                opt_key = Some((*(p_addr as *const FString)).to_rust_string());
            }
            Some("NameProperty") if opt_key.is_none() && is_readable_range(p_addr, size_of::<FName>()) => {
                opt_key = pool.resolve_name(*(p_addr as *const FName));
            }
            Some("StructProperty") if opt_val.is_none() => {
                let sp = prop as *const FStructProperty;
                if !(*sp).struct_type.is_null() {
                    opt_val = read_struct_option_save(&(*(*sp).struct_type).base, pool, p_addr as *const u8);
                }
            }
            _ => {}
        }
        field = (*field).next;
    }
    if let (Some(key), Some(val)) = (opt_key, opt_val) {
        if !is_mod_internal_option_key(&key) {
            let _ = mirror_user_option_to_default(&resolve_save_games_dir(), &key, val);
        }
    }
}

unsafe fn read_struct_option_save(
    script_struct: *const UStruct,
    pool: &FNamePool,
    base_ptr: *const u8,
) -> Option<PropertyValue> {
    let mut out = OptionSaveValue::default();
    let mut matched = 0usize;
    let mut field = (*script_struct).child_properties;
    while !field.is_null() {
        let prop = field as *const FProperty;
        let fname = pool.resolve_name((*field).name_private).unwrap_or_default();
        let f_addr = (base_ptr as usize).saturating_add((*prop).offset_internal.max(0) as usize);
        if fname.starts_with("String_10_") && is_readable_range(f_addr, size_of::<FString>()) {
            out.string_val = (*(f_addr as *const FString)).to_rust_string();
            matched += 1;
        } else if fname.starts_with("Float_11_") {
            if (*prop).element_size == 8 && is_readable_range(f_addr, 8) {
                out.float_val = *(f_addr as *const f64);
                matched += 1;
            } else if (*prop).element_size == 4 && is_readable_range(f_addr, 4) {
                out.float_val = *(f_addr as *const f32) as f64;
                matched += 1;
            }
        } else if fname.starts_with("Int_12_") && is_readable_range(f_addr, 4) {
            out.int_val = *(f_addr as *const i32);
            matched += 1;
        } else if fname.starts_with("Bool_9_") {
            if let Some(info) = resolve_property_offset(script_struct, pool, &fname) {
                if let Some(b) = read_bool_property(base_ptr, &info) {
                    out.bool_val = b;
                    matched += 1;
                }
            }
        } else if fname.starts_with("Color_20_") && is_readable_range(f_addr, 4) {
            out.color_bgra = *(f_addr as *const [u8; 4]);
            matched += 1;
        } else if fname.starts_with("Vector_21_") && is_readable_range(f_addr, 24) {
            out.vector_val = *(f_addr as *const [f64; 3]);
            matched += 1;
        } else if fname.starts_with("ChoiceID_19_") && is_readable_range(f_addr, size_of::<FString>()) {
            out.choice_id = (*(f_addr as *const FString)).to_rust_string();
            matched += 1;
        }
        field = (*field).next;
    }
    (matched >= 2).then(|| out.to_property_value())
}

pub fn scan_get_save_game_path_va(image_base: usize) -> Option<(usize, usize)> {
    if image_base == 0 || !is_readable_range(image_base, 0x400) {
        return None;
    }
    let pat = parse_pattern(GET_SAVE_GAME_PATH_AOB).ok()?;
    let pe_off = unsafe { *(image_base.wrapping_add(0x3C) as *const u32) } as usize;
    let nt = image_base.checked_add(pe_off)?;
    if !is_readable_range(nt, 0x108) { return None; }
    let num_sec = unsafe { *(nt.wrapping_add(6) as *const u16) } as usize;
    let opt_sz = unsafe { *(nt.wrapping_add(20) as *const u16) } as usize;
    let sec_base = nt.checked_add(24 + opt_sz)?;
    if !is_readable_range(sec_base, num_sec.checked_mul(40)?) { return None; }

    let (mut text_rva, mut text_len) = (0usize, 0usize);
    for i in 0..num_sec {
        let sh = sec_base + i * 40;
        let name = unsafe { core::slice::from_raw_parts(sh as *const u8, 8) };
        if &name[..5] == b".text" && name[5] == 0 {
            text_len = unsafe { *((sh + 8) as *const u32) } as usize;
            text_rva = unsafe { *((sh + 12) as *const u32) } as usize;
            break;
        }
    }
    if text_rva == 0 || text_len < pat.len() { return None; }
    let text_va = image_base.checked_add(text_rva)?;
    if !is_readable_range(text_va, text_len) { return None; }
    let text = unsafe { core::slice::from_raw_parts(text_va as *const u8, text_len) };

    let expected_w: Vec<u16> = EXPECTED_SAVE_FMT.encode_utf16().chain(Some(0)).collect();
    let mut found_rva = None;
    let mut hits = 0usize;
    for i in 0..=(text.len() - pat.len()) {
        if text[i] != 0x48 || text[i + 1] != 0x89 || text[i + 2] != 0x5C { continue; }
        if !pat.iter().enumerate().all(|(j, &p)| p.is_none_or(|b| text[i + j] == b)) { continue; }
        let rva = text_rva + i;
        let disp = i32::from_le_bytes(text[i + 45..i + 49].try_into().ok()?);
        let str_va = (image_base + rva + 49).wrapping_add_signed(disp as isize);
        if is_readable_range(str_va, expected_w.len() * 2) {
            let actual = unsafe { core::slice::from_raw_parts(str_va as *const u16, expected_w.len()) };
            if actual == expected_w.as_slice() {
                found_rva = Some(rva);
                hits += 1;
                if hits > 1 { return None; }
            }
        }
    }
    found_rva.map(|rva| (image_base + rva, rva))
}

pub fn install_save_path_guard(globals: &EngineGlobals) -> Result<usize, String> {
    if is_save_path_guard_installed() {
        return Ok(HOOKED_GET_SAVE_GAME_PATH_RVA.load(Ordering::Acquire));
    }
    let (va, rva) = scan_get_save_game_path_va(globals.image_base)
        .ok_or_else(|| "GetSaveGamePath AOB not uniquely matched".to_string())?;
    let orig = unsafe { install_detour(va, get_save_game_path_detour as *mut c_void)? };
    ORIG_GET_SAVE_GAME_PATH.store(orig as usize, Ordering::Release);
    HOOKED_GET_SAVE_GAME_PATH_VA.store(va, Ordering::Release);
    HOOKED_GET_SAVE_GAME_PATH_RVA.store(rva, Ordering::Release);
    Ok(rva)
}

unsafe fn read_bounded_wide_string(ptr: *const u16, max_units: usize) -> String {
    if ptr.is_null() { return String::new(); }
    let mut buf = Vec::new();
    for i in 0..max_units {
        let addr = (ptr as usize).saturating_add(i * 2);
        if !is_readable_range(addr, 2) { break; }
        let ch = *(addr as *const u16);
        if ch == 0 { break; }
        buf.push(ch);
    }
    String::from_utf16_lossy(&buf)
}

unsafe extern "C" fn get_save_game_path_detour(
    this: *mut c_void,
    out_path: *mut FString,
    name: *const u16,
    user_index: i32,
) -> *mut FString {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let orig_addr = ORIG_GET_SAVE_GAME_PATH.load(Ordering::Acquire);
        if orig_addr == 0 {
            return out_path;
        }
        let orig: FnGetSaveGamePath = core::mem::transmute(orig_addr);
        let prefix = active_rel_prefix();
        if is_write_guard_active() && prefix.is_none() && !IN_MOD_SAVE_READ.with(core::cell::Cell::get) {
            let wide = to_wide_null(BLOCKED_SLOT_NAME);
            return orig(this, out_path, wide.as_ptr(), user_index);
        }
        let raw_name = read_bounded_wide_string(name, 512);
        match evaluate_save_game_path_guard(&raw_name, prefix.as_deref()) {
            SavePathDecision::PassThrough { .. } => orig(this, out_path, name, user_index),
            SavePathDecision::Redirected(rewritten) => {
                PATH_REDIRECTS.fetch_add(1, Ordering::Relaxed);
                let wide = to_wide_null(&rewritten);
                orig(this, out_path, wide.as_ptr(), user_index)
            }
            SavePathDecision::Rejected { reason } => {
                PATH_REJECTS.fetch_add(1, Ordering::Relaxed);
                logger::warn("SAVE_ROUTER_PATH_REJECT", &format!("reason=\"{reason}\""));
                let wide = to_wide_null(BLOCKED_SLOT_NAME);
                orig(this, out_path, wide.as_ptr(), user_index)
            }
        }
    }));
    res.unwrap_or(out_path)
}

/// Reload `MasterSaveGameData` and `CurrentUserSave` on the live `GameInstance_LUTT_C`
/// from the currently active save directory (invalidating stale cached pointers first).
pub fn reload_game_instance_saves(globals: &EngineGlobals) -> (bool, bool) {
    use crate::ui_core::registry::ue_ui;

    if !is_engine_ready(globals) || globals.process_event == 0 || globals.guobject_array == 0 {
        return (false, false);
    }
    let gt_id = GAME_THREAD_ID.load(Ordering::Relaxed);
    if gt_id != 0 && unsafe { GetCurrentThreadId() } != gt_id {
        return (false, false);
    }
    let dir = active_save_dir();
    let has_master = dir.join("MasterSaveData.sav").is_file();
    let has_user = dir.join("user_0.sav").is_file();
    let (mut reloaded_master, mut reloaded_user) = (false, false);

    unsafe {
        let Some(gi) = ue_ui::find_live_objects_by_class(globals, "GameInstance_LUTT_C")
            .into_iter()
            .next()
        else {
            return (false, false);
        };
        // Clear cached save pointers first so switching to an empty profile cannot retain stale RAM state.
        if !has_master {
            let _ = ue_ui::write_obj_prop(globals, gi, "MasterSaveGameData", core::ptr::null_mut());
        }
        if !has_user {
            let _ = ue_ui::write_obj_prop(globals, gi, "CurrentUserSave", core::ptr::null_mut());
        }
        if !has_master && !has_user {
            return (false, false);
        }
        let gs_cdo = ue_ui::find_object_cached_safe(globals, "/Script/Engine.Default__GameplayStatics", false);
        if gs_cdo.is_null() {
            return (false, false);
        }
        let Some(load_fn) = ue_ui::find_fn_on_obj(globals, gs_cdo, "LoadGameFromSlot") else {
            return (false, false);
        };
        let fmem = FMemory::from_globals(globals);
        let load_slot = |slot_name: &str| -> Option<*mut UObject> {
            let ue_slot = UeFString::from_str(fmem, slot_name).ok()?;
            let mut p = ue_ui::DynParams::new();
            let wrote = p.write_prop(globals, load_fn, "SlotName", *ue_slot.as_raw());
            p.write_prop(globals, load_fn, "UserIndex", 0i32);
            IN_MOD_SAVE_READ.with(|c| c.set(true));
            let ok = wrote && p.call(globals, gs_cdo, load_fn).is_ok();
            IN_MOD_SAVE_READ.with(|c| c.set(false));
            drop(ue_slot);
            if !ok { return None; }
            let ret = p.read_prop::<*mut UObject>(globals, load_fn, "ReturnValue")?;
            (!ret.is_null()).then_some(ret)
        };
        if has_master {
            if let Some(obj) = load_slot("MasterSaveData") {
                reloaded_master = ue_ui::write_obj_prop(globals, gi, "MasterSaveGameData", obj);
            }
        }
        if has_user {
            if let Some(obj) = load_slot("user_0") {
                reloaded_user = ue_ui::write_obj_prop(globals, gi, "CurrentUserSave", obj);
            }
        }
    }
    logger::info("SAVE_ROUTER_RELOAD", &format!("master={reloaded_master} user={reloaded_user}"));
    (reloaded_master, reloaded_user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_precedence_and_validation() {
        let _ = set_external_override(None, None);
        let _ = set_solo_profile(None);
        assert_eq!(active_route(), SaveRoute::VanillaDefault);
        let _ = set_solo_profile(Some("slot_two"));
        assert!(matches!(active_route(), SaveRoute::SoloProfile { ref profile_id, .. } if profile_id == "slot_two"));
        let _ = set_external_override(Some("ext"), Some("External/run1"));
        assert!(matches!(active_route(), SaveRoute::ExternalOverride { ref label, .. } if label == "ext"));
        let _ = set_external_override(None, None);
        assert!(matches!(active_route(), SaveRoute::SoloProfile { ref profile_id, .. } if profile_id == "slot_two"));
        let _ = set_solo_profile(None);
        assert_eq!(active_route(), SaveRoute::VanillaDefault);

        assert!(validate_slot_name("../escape").is_err());
        assert!(validate_slot_name("CON").is_err());
        assert_eq!(validate_slot_name("user_0").unwrap(), "user_0");
        assert!(is_mod_internal_option_key("LUTT_MOD_FOV"));
        assert!(!is_mod_internal_option_key("MasterVolume"));
        assert_eq!(
            evaluate_save_game_path_guard("user_0", Some("Profiles/slot_two")),
            SavePathDecision::Redirected("Profiles/slot_two/user_0".to_string())
        );
        assert!(matches!(
            evaluate_save_game_path_guard("Profiles/other/user_0", Some("Profiles/slot_two")),
            SavePathDecision::Rejected { .. }
        ));
        assert_eq!(format_saved_folder_name(None), "Saved");
        assert_eq!(format_saved_folder_name(Some("")), "Saved");
        assert_eq!(format_saved_folder_name(Some("CommunityPatchQA_r1")), "Saved_CommunityPatchQA_r1");
    }
}
