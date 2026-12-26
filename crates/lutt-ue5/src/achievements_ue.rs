//! Native Unreal Engine achievement callback proxy wrappers via `ProcessEvent`.
//!
//! Uses `UAchievementQueryCallbackProxy::CacheAchievements` and
//! `UAchievementWriteCallbackProxy::WriteAchievementProgress` with no direct
//! `steam_api64.dll` import. All calls must run on the UE game thread.

use crate::aob::EngineGlobals;
use crate::fname::{fname_from_str, global_name_pool};
use crate::hooks::invoke_process_event;
use crate::reflection::{find_function_on_class, find_object_by_name, resolve_property_offset, static_find_object};
use crate::types::{EFindName, FName};
use crate::uobject::{FUObjectArray, UFunction, UObject};
use core::ffi::c_void;
use core::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};

unsafe fn find_cdo(g: &EngineGlobals, path: &str, short_name: &str) -> Result<*mut UObject, String> {
    let mut cdo = static_find_object(g, core::ptr::null_mut(), core::ptr::null_mut(), path, false);
    if cdo.is_null() && g.guobject_array != 0 {
        if let Some(pool) = global_name_pool(g) {
            let arr = &*(g.guobject_array as *const FUObjectArray);
            cdo = find_object_by_name(arr, pool, short_name).unwrap_or(core::ptr::null_mut());
        }
    }
    if cdo.is_null() {
        Err(format!("{short_name} not found"))
    } else {
        Ok(cdo)
    }
}

unsafe fn call_proxy_factory(
    g: &EngineGlobals,
    cdo: *mut UObject,
    func: *mut UFunction,
    buf: &mut [u8],
) -> Result<(), String> {
    let parms_size = (*func).parms_size as usize;
    if parms_size > buf.len() {
        return Err(format!("achievements_ue ParmsSize {parms_size:#x} exceeds buffer"));
    }
    match catch_unwind(AssertUnwindSafe(|| {
        invoke_process_event(g, cdo as *mut c_void, func as *mut c_void, buf.as_mut_ptr() as *mut c_void)
    })) {
        Ok(res) => res,
        Err(_) => Err("achievements_ue ProcessEvent panicked".to_string()),
    }
}

/// Invoke `UAchievementQueryCallbackProxy::CacheAchievements(WorldContextObject, PlayerController)`.
/// Returns the created callback proxy `UObject*` (caller may call `Activate()` if needed).
///
/// # Safety
/// Must be called on the UE game thread with valid `world_context` and `player_controller`.
pub unsafe fn cache_achievements(
    g: &EngineGlobals,
    world_context: *mut UObject,
    player_controller: *mut UObject,
) -> Result<*mut UObject, String> {
    if world_context.is_null() || player_controller.is_null() {
        return Err("cache_achievements: null world_context or player_controller".to_string());
    }
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let cdo = find_cdo(
        g,
        "/Script/OnlineSubsystemUtils.Default__AchievementQueryCallbackProxy",
        "Default__AchievementQueryCallbackProxy",
    )?;
    let func = find_function_on_class((*cdo).class_private, pool, "CacheAchievements")
        .ok_or_else(|| "CacheAchievements UFunction not found".to_string())?;
    let fstruct = &(*func).base;
    let world_off = resolve_property_offset(fstruct, pool, "WorldContextObject")
        .ok_or_else(|| "CacheAchievements missing WorldContextObject".to_string())?
        .offset;
    let pc_off = resolve_property_offset(fstruct, pool, "PlayerController")
        .ok_or_else(|| "CacheAchievements missing PlayerController".to_string())?
        .offset;
    let ret_off = resolve_property_offset(fstruct, pool, "ReturnValue")
        .ok_or_else(|| "CacheAchievements missing ReturnValue".to_string())?
        .offset;

    let mut buf = [0u8; 64];
    if world_off + size_of::<*mut UObject>() > buf.len()
        || pc_off + size_of::<*mut UObject>() > buf.len()
        || ret_off + size_of::<*mut UObject>() > buf.len()
    {
        return Err("CacheAchievements param offsets out of bounds".to_string());
    }
    *(buf.as_mut_ptr().add(world_off) as *mut *mut UObject) = world_context;
    *(buf.as_mut_ptr().add(pc_off) as *mut *mut UObject) = player_controller;
    call_proxy_factory(g, cdo, func, &mut buf)?;
    let proxy = *(buf.as_ptr().add(ret_off) as *const *mut UObject);
    if proxy.is_null() {
        return Err("CacheAchievements returned null proxy".to_string());
    }
    Ok(proxy)
}

/// Invoke `UAchievementWriteCallbackProxy::WriteAchievementProgress(WorldContextObject, PlayerController, AchievementName, Progress, UserTag)`.
/// Returns the created callback proxy `UObject*`.
///
/// # Safety
/// Must be called on the UE game thread with valid `world_context` and `player_controller`.
pub unsafe fn write_achievement_progress(
    g: &EngineGlobals,
    world_context: *mut UObject,
    player_controller: *mut UObject,
    achievement_name: &str,
    progress: f32,
    user_tag: i32,
) -> Result<*mut UObject, String> {
    if world_context.is_null() || player_controller.is_null() {
        return Err("write_achievement_progress: null world_context or player_controller".to_string());
    }
    if achievement_name.is_empty() || !progress.is_finite() {
        return Err("write_achievement_progress: invalid name or progress".to_string());
    }
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let cdo = find_cdo(
        g,
        "/Script/OnlineSubsystemUtils.Default__AchievementWriteCallbackProxy",
        "Default__AchievementWriteCallbackProxy",
    )?;
    let func = find_function_on_class((*cdo).class_private, pool, "WriteAchievementProgress")
        .ok_or_else(|| "WriteAchievementProgress UFunction not found".to_string())?;
    let fstruct = &(*func).base;
    let world_off = resolve_property_offset(fstruct, pool, "WorldContextObject")
        .ok_or_else(|| "WriteAchievementProgress missing WorldContextObject".to_string())?
        .offset;
    let pc_off = resolve_property_offset(fstruct, pool, "PlayerController")
        .ok_or_else(|| "WriteAchievementProgress missing PlayerController".to_string())?
        .offset;
    let name_off = resolve_property_offset(fstruct, pool, "AchievementName")
        .ok_or_else(|| "WriteAchievementProgress missing AchievementName".to_string())?
        .offset;
    let prog_off = resolve_property_offset(fstruct, pool, "Progress")
        .ok_or_else(|| "WriteAchievementProgress missing Progress".to_string())?
        .offset;
    let tag_off = resolve_property_offset(fstruct, pool, "UserTag").map(|p| p.offset);
    let ret_off = resolve_property_offset(fstruct, pool, "ReturnValue")
        .ok_or_else(|| "WriteAchievementProgress missing ReturnValue".to_string())?
        .offset;

    let mut buf = [0u8; 64];
    if world_off + size_of::<*mut UObject>() > buf.len()
        || pc_off + size_of::<*mut UObject>() > buf.len()
        || name_off + size_of::<FName>() > buf.len()
        || prog_off + size_of::<f32>() > buf.len()
        || ret_off + size_of::<*mut UObject>() > buf.len()
    {
        return Err("WriteAchievementProgress param offsets out of bounds".to_string());
    }
    let fname = fname_from_str(g, achievement_name, EFindName::Add)
        .map_err(|e| format!("failed to build achievement FName: {e}"))?;
    *(buf.as_mut_ptr().add(world_off) as *mut *mut UObject) = world_context;
    *(buf.as_mut_ptr().add(pc_off) as *mut *mut UObject) = player_controller;
    *(buf.as_mut_ptr().add(name_off) as *mut FName) = fname;
    *(buf.as_mut_ptr().add(prog_off) as *mut f32) = progress.clamp(0.0, 100.0);
    if let Some(off) = tag_off {
        if off + size_of::<i32>() <= buf.len() {
            *(buf.as_mut_ptr().add(off) as *mut i32) = user_tag;
        }
    }
    call_proxy_factory(g, cdo, func, &mut buf)?;
    let proxy = *(buf.as_ptr().add(ret_off) as *const *mut UObject);
    if proxy.is_null() {
        return Err("WriteAchievementProgress returned null proxy".to_string());
    }
    Ok(proxy)
}

/// Trigger `Activate()` on an online callback proxy returned by `cache_achievements`
/// or `write_achievement_progress`.
///
/// # Safety
/// Must be called on the UE game thread with a valid proxy `UObject*`.
pub unsafe fn activate_callback_proxy(g: &EngineGlobals, proxy: *mut UObject) -> Result<(), String> {
    if proxy.is_null() || (*proxy).class_private.is_null() {
        return Err("activate_callback_proxy: null proxy".to_string());
    }
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = find_function_on_class((*proxy).class_private, pool, "Activate")
        .ok_or_else(|| "UOnlineBlueprintCallProxyBase::Activate not found".to_string())?;
    let mut buf = [0u8; 16];
    call_proxy_factory(g, proxy, func, &mut buf)
}
