//! Safe `UGameUserSettings` reflection wrappers and UHT-verified offset constants (UE 5.4.4).
//!
//! All calls must run on the UE game thread.

use crate::aob::EngineGlobals;
use crate::const_assert;
use crate::fname::global_name_pool;
use crate::hooks::invoke_process_event;
use crate::reflection::{find_function_on_class, find_object_by_name, resolve_property_offset, static_find_object};
use crate::uobject::{FUObjectArray, UFunction, UObject};
use core::ffi::c_void;
use core::mem::{offset_of, size_of};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Binary-verified UHT `FProperty` byte offsets on `UGameUserSettings` (UE 5.4.4).
pub mod offsets {
    pub const B_USE_VSYNC: usize = 0x28;
    pub const RESOLUTION_SIZE_X: usize = 0x88;
    pub const RESOLUTION_SIZE_Y: usize = 0x8C;
    pub const FULLSCREEN_MODE: usize = 0xA0;
    pub const LAST_CONFIRMED_FULLSCREEN_MODE: usize = 0xA4;
    pub const PREFERRED_FULLSCREEN_MODE: usize = 0xA8;
    pub const FRAME_RATE_LIMIT: usize = 0xB8;
}

/// UE `FIntPoint` (`sizeof = 8`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FIntPoint {
    pub x: i32,
    pub y: i32,
}

const_assert!(size_of::<FIntPoint>() == 8);
const_assert!(offset_of!(FIntPoint, x) == 0);
const_assert!(offset_of!(FIntPoint, y) == 4);

unsafe fn resolve_gus_func(
    g: &EngineGlobals,
    gus: *mut UObject,
    func_name: &str,
) -> Result<*mut UFunction, String> {
    if gus.is_null() || (*gus).class_private.is_null() {
        return Err(format!("UGameUserSettings::{func_name}: null object or class"));
    }
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    find_function_on_class((*gus).class_private, pool, func_name)
        .ok_or_else(|| format!("UGameUserSettings::{func_name} not found"))
}

unsafe fn call_gus(
    g: &EngineGlobals,
    gus: *mut UObject,
    func: *mut UFunction,
    params: &mut [u8],
) -> Result<(), String> {
    let parms_size = (*func).parms_size as usize;
    if parms_size > params.len() {
        return Err(format!("UGameUserSettings ParmsSize {parms_size:#x} exceeds buffer"));
    }
    match catch_unwind(AssertUnwindSafe(|| {
        invoke_process_event(
            g,
            gus as *mut c_void,
            func as *mut c_void,
            params.as_mut_ptr() as *mut c_void,
        )
    })) {
        Ok(res) => res,
        Err(_) => Err("UGameUserSettings ProcessEvent panicked".to_string()),
    }
}

/// Fetch the active `UGameUserSettings*` singleton via `Default__GameUserSettings::GetGameUserSettings`.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn get_game_user_settings(g: &EngineGlobals) -> Option<*mut UObject> {
    let pool = global_name_pool(g)?;
    let mut cdo = static_find_object(
        g,
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        "/Script/Engine.Default__GameUserSettings",
        false,
    );
    if cdo.is_null() && g.guobject_array != 0 {
        let arr = &*(g.guobject_array as *const FUObjectArray);
        cdo = find_object_by_name(arr, pool, "Default__GameUserSettings")
            .unwrap_or(core::ptr::null_mut());
    }
    if cdo.is_null() {
        return None;
    }
    let func = resolve_gus_func(g, cdo, "GetGameUserSettings").ok()?;
    let ret_off = resolve_property_offset(&(*func).base, pool, "ReturnValue")
        .map(|p| p.offset)
        .unwrap_or(0);
    let mut buf = [0u8; 64];
    if ret_off + size_of::<*mut UObject>() > buf.len() {
        return None;
    }
    call_gus(g, cdo, func, &mut buf).ok()?;
    let ptr = *(buf.as_ptr().add(ret_off) as *const *mut UObject);
    if ptr.is_null() { None } else { Some(ptr) }
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn get_vsync_enabled(g: &EngineGlobals, gus: *mut UObject) -> Result<bool, String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, "IsVSyncEnabled")?;
    let ret_off = resolve_property_offset(&(*func).base, pool, "ReturnValue")
        .ok_or_else(|| "IsVSyncEnabled missing ReturnValue".to_string())?
        .offset;
    let mut buf = [0u8; 32];
    if ret_off >= buf.len() {
        return Err("IsVSyncEnabled ReturnValue offset out of bounds".to_string());
    }
    call_gus(g, gus, func, &mut buf)?;
    Ok(buf[ret_off] != 0)
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn set_vsync_enabled(g: &EngineGlobals, gus: *mut UObject, enabled: bool) -> Result<(), String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, "SetVSyncEnabled")?;
    let off = resolve_property_offset(&(*func).base, pool, "bEnabled")
        .ok_or_else(|| "SetVSyncEnabled missing bEnabled".to_string())?
        .offset;
    let mut buf = [0u8; 32];
    if off >= buf.len() {
        return Err("SetVSyncEnabled offset out of bounds".to_string());
    }
    buf[off] = u8::from(enabled);
    call_gus(g, gus, func, &mut buf)
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn get_fullscreen_mode(g: &EngineGlobals, gus: *mut UObject) -> Result<u8, String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, "GetFullscreenMode")?;
    let ret_off = resolve_property_offset(&(*func).base, pool, "ReturnValue")
        .ok_or_else(|| "GetFullscreenMode missing ReturnValue".to_string())?
        .offset;
    let mut buf = [0u8; 32];
    if ret_off >= buf.len() {
        return Err("GetFullscreenMode ReturnValue offset out of bounds".to_string());
    }
    call_gus(g, gus, func, &mut buf)?;
    Ok(buf[ret_off])
}

/// `mode`: `0 = Fullscreen`, `1 = WindowedFullscreen`, `2 = Windowed`.
///
/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn set_fullscreen_mode(g: &EngineGlobals, gus: *mut UObject, mode: u8) -> Result<(), String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, "SetFullscreenMode")?;
    let off = resolve_property_offset(&(*func).base, pool, "InFullscreenMode")
        .ok_or_else(|| "SetFullscreenMode missing InFullscreenMode".to_string())?
        .offset;
    let mut buf = [0u8; 32];
    if off >= buf.len() {
        return Err("SetFullscreenMode offset out of bounds".to_string());
    }
    buf[off] = mode.min(2);
    call_gus(g, gus, func, &mut buf)
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn get_screen_resolution(g: &EngineGlobals, gus: *mut UObject) -> Result<FIntPoint, String> {
    call_get_int_point(g, gus, "GetScreenResolution")
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn get_desktop_resolution(g: &EngineGlobals, gus: *mut UObject) -> Result<FIntPoint, String> {
    call_get_int_point(g, gus, "GetDesktopResolution")
}

unsafe fn call_get_int_point(g: &EngineGlobals, gus: *mut UObject, fn_name: &str) -> Result<FIntPoint, String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, fn_name)?;
    let ret_off = resolve_property_offset(&(*func).base, pool, "ReturnValue")
        .ok_or_else(|| format!("{fn_name} missing ReturnValue"))?
        .offset;
    let mut buf = [0u8; 32];
    if ret_off + size_of::<FIntPoint>() > buf.len() {
        return Err(format!("{fn_name} ReturnValue offset out of bounds"));
    }
    call_gus(g, gus, func, &mut buf)?;
    Ok(*(buf.as_ptr().add(ret_off) as *const FIntPoint))
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn set_screen_resolution(
    g: &EngineGlobals,
    gus: *mut UObject,
    resolution: FIntPoint,
) -> Result<(), String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, "SetScreenResolution")?;
    let off = resolve_property_offset(&(*func).base, pool, "Resolution")
        .ok_or_else(|| "SetScreenResolution missing Resolution".to_string())?
        .offset;
    let mut buf = [0u8; 32];
    if off + size_of::<FIntPoint>() > buf.len() {
        return Err("SetScreenResolution offset out of bounds".to_string());
    }
    *(buf.as_mut_ptr().add(off) as *mut FIntPoint) = resolution;
    call_gus(g, gus, func, &mut buf)
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn get_frame_rate_limit(g: &EngineGlobals, gus: *mut UObject) -> Result<f32, String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, "GetFrameRateLimit")?;
    let ret_off = resolve_property_offset(&(*func).base, pool, "ReturnValue")
        .ok_or_else(|| "GetFrameRateLimit missing ReturnValue".to_string())?
        .offset;
    let mut buf = [0u8; 32];
    if ret_off + size_of::<f32>() > buf.len() {
        return Err("GetFrameRateLimit ReturnValue offset out of bounds".to_string());
    }
    call_gus(g, gus, func, &mut buf)?;
    Ok(*(buf.as_ptr().add(ret_off) as *const f32))
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn set_frame_rate_limit(g: &EngineGlobals, gus: *mut UObject, new_limit: f32) -> Result<(), String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, "SetFrameRateLimit")?;
    let off = resolve_property_offset(&(*func).base, pool, "NewLimit")
        .ok_or_else(|| "SetFrameRateLimit missing NewLimit".to_string())?
        .offset;
    let mut buf = [0u8; 32];
    if off + size_of::<f32>() > buf.len() {
        return Err("SetFrameRateLimit offset out of bounds".to_string());
    }
    *(buf.as_mut_ptr().add(off) as *mut f32) = new_limit.max(0.0);
    call_gus(g, gus, func, &mut buf)
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn apply_non_resolution_settings(g: &EngineGlobals, gus: *mut UObject) -> Result<(), String> {
    let func = resolve_gus_func(g, gus, "ApplyNonResolutionSettings")?;
    let mut buf = [0u8; 16];
    call_gus(g, gus, func, &mut buf)
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn apply_resolution_settings(
    g: &EngineGlobals,
    gus: *mut UObject,
    check_command_line_overrides: bool,
) -> Result<(), String> {
    call_gus_bool_fn(g, gus, "ApplyResolutionSettings", "bCheckForCommandLineOverrides", check_command_line_overrides)
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn apply_settings(
    g: &EngineGlobals,
    gus: *mut UObject,
    check_command_line_overrides: bool,
) -> Result<(), String> {
    call_gus_bool_fn(g, gus, "ApplySettings", "bCheckForCommandLineOverrides", check_command_line_overrides)
}

/// # Safety
/// Must be called on the UE game thread with a valid `UGameUserSettings*`.
pub unsafe fn save_settings(g: &EngineGlobals, gus: *mut UObject) -> Result<(), String> {
    let func = resolve_gus_func(g, gus, "SaveSettings")?;
    let mut buf = [0u8; 16];
    call_gus(g, gus, func, &mut buf)
}

unsafe fn call_gus_bool_fn(
    g: &EngineGlobals,
    gus: *mut UObject,
    fn_name: &str,
    param_name: &str,
    value: bool,
) -> Result<(), String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = resolve_gus_func(g, gus, fn_name)?;
    let off = resolve_property_offset(&(*func).base, pool, param_name)
        .ok_or_else(|| format!("{fn_name} missing {param_name}"))?
        .offset;
    let mut buf = [0u8; 32];
    if off >= buf.len() {
        return Err(format!("{fn_name} offset out of bounds"));
    }
    buf[off] = u8::from(value);
    call_gus(g, gus, func, &mut buf)
}
