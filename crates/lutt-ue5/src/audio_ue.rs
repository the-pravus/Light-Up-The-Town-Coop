//! Reflection wrappers for Wwise (`UAkGameplayStatics`) and Bink2 (`UBinkMediaPlayer`).
//!
//! All calls must run on the UE game thread.

use crate::aob::EngineGlobals;
use crate::fname::{fname_from_str, global_name_pool};
use crate::hooks::invoke_process_event;
use crate::memory::{FMemory, UeFString};
use crate::reflection::{find_function_on_class, find_object_by_name, resolve_property_offset, static_find_object};
use crate::types::{FName, EFindName};
use crate::uobject::{FUObjectArray, UFunction, UObject};
use core::ffi::c_void;
use core::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};

unsafe fn find_ak_cdo(g: &EngineGlobals) -> Result<*mut UObject, String> {
    let mut cdo = static_find_object(
        g,
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        "/Script/AkAudio.Default__AkGameplayStatics",
        false,
    );
    if cdo.is_null() && g.guobject_array != 0 {
        if let Some(pool) = global_name_pool(g) {
            let arr = &*(g.guobject_array as *const FUObjectArray);
            cdo = find_object_by_name(arr, pool, "Default__AkGameplayStatics")
                .unwrap_or(core::ptr::null_mut());
        }
    }
    if cdo.is_null() {
        Err("Default__AkGameplayStatics not found".to_string())
    } else {
        Ok(cdo)
    }
}

unsafe fn call_reflect(
    g: &EngineGlobals,
    target: *mut UObject,
    func: *mut UFunction,
    buf: &mut [u8],
) -> Result<(), String> {
    let parms_size = (*func).parms_size as usize;
    if parms_size > buf.len() {
        return Err(format!("audio_ue ParmsSize {parms_size:#x} exceeds buffer"));
    }
    match catch_unwind(AssertUnwindSafe(|| {
        invoke_process_event(g, target as *mut c_void, func as *mut c_void, buf.as_mut_ptr() as *mut c_void)
    })) {
        Ok(inner) => inner,
        Err(_) => Err("audio_ue ProcessEvent panicked".to_string()),
    }
}

/// Call `UAkGameplayStatics::SetRTPCValue(RTPCValue, Value, InterpolationTimeMs, Actor, RTPC)`.
/// Supports either an explicit `rtpc_obj` (`UAkRtpc*`) or a string name `rtpc_name`.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn set_rtpc_value(
    g: &EngineGlobals,
    rtpc_obj: *mut UObject,
    value: f32,
    interpolation_time_ms: i32,
    actor: *mut UObject,
    rtpc_name: &str,
) -> Result<(), String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let cdo = find_ak_cdo(g)?;
    let func = find_function_on_class((*cdo).class_private, pool, "SetRTPCValue")
        .ok_or_else(|| "UAkGameplayStatics::SetRTPCValue not found".to_string())?;
    let fstruct = &(*func).base;
    let mut buf = [0u8; 128];

    if let Some(p) = resolve_property_offset(fstruct, pool, "RTPCValue") {
        if p.offset + size_of::<*mut UObject>() <= buf.len() {
            *(buf.as_mut_ptr().add(p.offset) as *mut *mut UObject) = rtpc_obj;
        }
    }
    if let Some(p) = resolve_property_offset(fstruct, pool, "Value") {
        if p.offset + size_of::<f32>() <= buf.len() {
            *(buf.as_mut_ptr().add(p.offset) as *mut f32) = value;
        }
    }
    if let Some(p) = resolve_property_offset(fstruct, pool, "InterpolationTimeMs") {
        if p.offset + size_of::<i32>() <= buf.len() {
            *(buf.as_mut_ptr().add(p.offset) as *mut i32) = interpolation_time_ms;
        }
    }
    if let Some(p) = resolve_property_offset(fstruct, pool, "Actor") {
        if p.offset + size_of::<*mut UObject>() <= buf.len() {
            *(buf.as_mut_ptr().add(p.offset) as *mut *mut UObject) = actor;
        }
    }
    if let Some(p) = resolve_property_offset(fstruct, pool, "RTPC") {
        if p.offset + size_of::<FName>() <= buf.len() && !rtpc_name.is_empty() {
            if let Ok(fname) = fname_from_str(g, rtpc_name, EFindName::Add) {
                *(buf.as_mut_ptr().add(p.offset) as *mut FName) = fname;
            }
        }
    }
    call_reflect(g, cdo, func, &mut buf)
}

/// Call `UAkGameplayStatics::SetOutputBusVolume(BusVolume, Actor)`.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn set_output_bus_volume(
    g: &EngineGlobals,
    bus_volume: f32,
    actor: *mut UObject,
) -> Result<(), String> {
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let cdo = find_ak_cdo(g)?;
    let func = find_function_on_class((*cdo).class_private, pool, "SetOutputBusVolume")
        .ok_or_else(|| "UAkGameplayStatics::SetOutputBusVolume not found".to_string())?;
    let fstruct = &(*func).base;
    let mut buf = [0u8; 64];
    let vol_off = resolve_property_offset(fstruct, pool, "BusVolume")
        .ok_or_else(|| "SetOutputBusVolume missing BusVolume".to_string())?
        .offset;
    let actor_off = resolve_property_offset(fstruct, pool, "Actor")
        .ok_or_else(|| "SetOutputBusVolume missing Actor".to_string())?
        .offset;
    if vol_off + size_of::<f32>() > buf.len() || actor_off + size_of::<*mut UObject>() > buf.len() {
        return Err("SetOutputBusVolume param offset out of bounds".to_string());
    }
    *(buf.as_mut_ptr().add(vol_off) as *mut f32) = bus_volume.clamp(0.0, 4.0);
    *(buf.as_mut_ptr().add(actor_off) as *mut *mut UObject) = actor;
    call_reflect(g, cdo, func, &mut buf)
}

/// Call `UAkGameplayStatics::StopActor(Actor)`.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn stop_actor(g: &EngineGlobals, actor: *mut UObject) -> Result<(), String> {
    if actor.is_null() {
        return Err("stop_actor: null actor".to_string());
    }
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let cdo = find_ak_cdo(g)?;
    let func = find_function_on_class((*cdo).class_private, pool, "StopActor")
        .ok_or_else(|| "UAkGameplayStatics::StopActor not found".to_string())?;
    let actor_off = resolve_property_offset(&(*func).base, pool, "Actor")
        .ok_or_else(|| "StopActor missing Actor".to_string())?
        .offset;
    let mut buf = [0u8; 32];
    if actor_off + size_of::<*mut UObject>() > buf.len() {
        return Err("StopActor offset out of bounds".to_string());
    }
    *(buf.as_mut_ptr().add(actor_off) as *mut *mut UObject) = actor;
    call_reflect(g, cdo, func, &mut buf)
}

/// Call `UBinkMediaPlayer::SetVolume(Rate)` (Bink2 embedded audio outputs outside Wwise).
///
/// # Safety
/// Must be called on the UE game thread with a valid `UBinkMediaPlayer*`.
pub unsafe fn bink_set_volume(
    g: &EngineGlobals,
    bink_player: *mut UObject,
    volume: f32,
) -> Result<(), String> {
    const CPF_PARM: u64 = 0x0000_0000_0000_0080;
    const CPF_RETURN_PARM: u64 = 0x0000_0000_0000_0400;
    if bink_player.is_null() || (*bink_player).class_private.is_null() {
        return Err("bink_set_volume: null player".to_string());
    }
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let func = find_function_on_class((*bink_player).class_private, pool, "SetVolume")
        .ok_or_else(|| "UBinkMediaPlayer::SetVolume not found".to_string())?;
    let fstruct = &(*func).base;
    let clamped = volume.clamp(0.0, 1.0);
    let prop_opt = resolve_property_offset(fstruct, pool, "Rate")
        .or_else(|| resolve_property_offset(fstruct, pool, "InRate"))
        .or_else(|| resolve_property_offset(fstruct, pool, "Volume"))
        .or_else(|| resolve_property_offset(fstruct, pool, "InVolume"))
        .or_else(|| resolve_property_offset(fstruct, pool, "NewVolume"));
    let (vol_off, elem_size, _pname) = if let Some(info) = prop_opt {
        (info.offset, info.element_size, info.name)
    } else {
        // Fallback: pick the first non-return input float/double parameter on SetVolume.
        let mut found = None;
        let mut seen = Vec::new();
        let mut field = fstruct.child_properties;
        while !field.is_null() {
            let prop = &*(field as *const crate::uobject::FProperty);
            let nm = pool.resolve_name((*field).name_private).unwrap_or_default();
            seen.push(format!("{nm}({}B,f={:#x})", prop.element_size, prop.property_flags));
            if (prop.property_flags & CPF_PARM) != 0
                && (prop.property_flags & CPF_RETURN_PARM) == 0
                && (prop.element_size == 4 || prop.element_size == 8)
            {
                found = Some((prop.offset_internal.max(0) as usize, prop.element_size, nm));
                break;
            }
            field = (*field).next;
        }
        found.ok_or_else(|| format!("UBinkMediaPlayer::SetVolume param not found; seen={seen:?}"))?
    };
    let mut buf = [0u8; 32];
    if elem_size == 8 {
        if vol_off + size_of::<f64>() > buf.len() {
            return Err("UBinkMediaPlayer::SetVolume f64 offset out of bounds".to_string());
        }
        core::ptr::write_unaligned(buf.as_mut_ptr().add(vol_off) as *mut f64, clamped as f64);
    } else {
        if vol_off + size_of::<f32>() > buf.len() {
            return Err("UBinkMediaPlayer::SetVolume offset out of bounds".to_string());
        }
        core::ptr::write_unaligned(buf.as_mut_ptr().add(vol_off) as *mut f32, clamped);
    }
    call_reflect(g, bink_player, func, &mut buf)
}

/// Call `UAkGameplayStatics::SetBusConfig(BusName, ChannelConfiguration)` if needed.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn set_bus_config(
    g: &EngineGlobals,
    bus_name: &str,
    channel_config: u8,
) -> Result<(), String> {
    let mem = FMemory::from_globals(g);
    if !mem.is_valid() {
        return Err("set_bus_config: FMemory symbols not resolved".to_string());
    }
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let cdo = find_ak_cdo(g)?;
    let func = find_function_on_class((*cdo).class_private, pool, "SetBusConfig")
        .ok_or_else(|| "UAkGameplayStatics::SetBusConfig not found".to_string())?;
    let fstruct = &(*func).base;
    let name_off = resolve_property_offset(fstruct, pool, "BusName")
        .ok_or_else(|| "SetBusConfig missing BusName".to_string())?
        .offset;
    let cfg_off = resolve_property_offset(fstruct, pool, "ChannelConfiguration")
        .ok_or_else(|| "SetBusConfig missing ChannelConfiguration".to_string())?
        .offset;
    let mut buf = [0u8; 64];
    if name_off + 16 > buf.len() || cfg_off >= buf.len() {
        return Err("SetBusConfig offset out of bounds".to_string());
    }
    let bus_ue = UeFString::from_str(mem, bus_name)?;
    core::ptr::write(buf.as_mut_ptr().add(name_off) as *mut _, *bus_ue.as_raw());
    buf[cfg_off] = channel_config;
    let res = call_reflect(g, cdo, func, &mut buf);
    drop(bus_ue);
    res
}
