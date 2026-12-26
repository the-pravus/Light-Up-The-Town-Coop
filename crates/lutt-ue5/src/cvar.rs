//! Safe UE 5.4.4 `IConsoleManager` / `IConsoleVariable` wrappers and Kismet fallback.
//!
//! All calls touching `IConsoleManager` or `UObject::ProcessEvent` must run on the UE game thread.
//! Flag bitmasks below are verified directly against `LightUpTheTown-Win64-Shipping.exe` (UE 5.4.4).

use crate::aob::EngineGlobals;
use crate::fname::global_name_pool;
use crate::hooks::invoke_process_event;
use crate::memory::{is_readable_range, FMemory, UeFString};
use crate::reflection::{find_function, find_object_by_name, resolve_property_offset, static_find_object};
use crate::uobject::{FUObjectArray, UFunction};
use core::ffi::c_void;
use core::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};

// Binary-verified UE 5.4.4 EConsoleVariableFlags values:
// - ReadOnly (0x04) checked via `shr ebx, 2; and bl, 1` before printing "(ReadOnly)" (0x00f96be7/0x00f96e24).
// - Unregistered (0x08) checked via `shr eax, 3; test al, 1` in FindConsoleVariable (0x00f8c45e).
// - SetBy* priority labels confirmed via 0x00f8e140 ("Code" = 0x0E00_0000, "Console" = 0x0D00_0000).
pub const ECVF_DEFAULT: u32 = 0x0000_0000;
pub const ECVF_CHEAT: u32 = 0x0000_0001;
pub const ECVF_SCALABILITY_GROUP: u32 = 0x0000_0002;
pub const ECVF_READ_ONLY: u32 = 0x0000_0004;
pub const ECVF_UNREGISTERED: u32 = 0x0000_0008;
pub const ECVF_CREATED_FROM_INI: u32 = 0x0000_0010;
pub const ECVF_RENDER_THREAD_SAFE: u32 = 0x0000_0020;
pub const ECVF_SCALABILITY: u32 = 0x0000_0040;

pub const ECVF_SET_BY_MASK: u32 = 0xFF00_0000;
pub const ECVF_SET_BY_CONSTRUCTOR: u32 = 0x0000_0000;
pub const ECVF_SET_BY_SCALABILITY: u32 = 0x0100_0000;
pub const ECVF_SET_BY_GAME_SETTING: u32 = 0x0200_0000;
pub const ECVF_SET_BY_PROJECT_SETTING: u32 = 0x0300_0000;
pub const ECVF_SET_BY_SYSTEM_SETTINGS_INI: u32 = 0x0400_0000;
pub const ECVF_SET_BY_DEVICE_PROFILE: u32 = 0x0500_0000;
pub const ECVF_SET_BY_CONSOLE_VARIABLES_INI: u32 = 0x0900_0000;
pub const ECVF_SET_BY_COMMANDLINE: u32 = 0x0A00_0000;
pub const ECVF_SET_BY_PREVIEW: u32 = 0x0B00_0000;
pub const ECVF_SET_BY_HOTFIX: u32 = 0x0C00_0000;
pub const ECVF_SET_BY_CONSOLE: u32 = 0x0D00_0000;
pub const ECVF_SET_BY_CODE: u32 = 0x0E00_0000;

// FConsoleManager vtable byte offsets (vtable RVA 0x066534d0)
pub const FCONSOLE_MANAGER_VTABLE_FIND_CVAR: usize = 0xB8;
pub const FCONSOLE_MANAGER_VTABLE_FIND_OBJECT: usize = 0xC0;
pub const FCONSOLE_MANAGER_VTABLE_PROCESS_INPUT: usize = 0xE0;

// IConsoleVariable vtable byte offsets (vtable RVA 0x06654128)
// Verified in UE 5.4.4 Shipping binary: +0x98=GetBool, +0xA0=GetInt, +0xA8=GetFloat, +0xB0=GetString.
pub const ICVAR_VTABLE_GET_FLAGS: usize = 0x18;
pub const ICVAR_VTABLE_SET_FLAGS: usize = 0x20;
pub const ICVAR_VTABLE_AS_VARIABLE: usize = 0x30;
pub const ICVAR_VTABLE_SET: usize = 0x88;
pub const ICVAR_VTABLE_GET_BOOL: usize = 0x98;
pub const ICVAR_VTABLE_GET_INT: usize = 0xA0;
pub const ICVAR_VTABLE_GET_FLOAT: usize = 0xA8;
pub const ICVAR_VTABLE_GET_STRING: usize = 0xB0;

/// Outcome of attempting to update a console variable safely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CvarWriteResult {
    Applied,
    ReadOnly,
    CheatBlocked,
    NotFound,
    NotReady,
}

/// Snapshot of a console variable's flags and current scalar values.
#[derive(Debug, Clone, PartialEq)]
pub struct CvarFlagsSnapshot {
    pub name: String,
    pub found: bool,
    pub flags: u32,
    pub is_read_only: bool,
    pub is_cheat: bool,
    pub is_scalability: bool,
    pub is_unregistered: bool,
    pub set_by_priority: u32,
    pub int_value: Option<i32>,
    pub float_value: Option<f32>,
}

/// Validate `IConsoleVariable::GetFlags()` before writing.
/// Rejects `ECVF_READ_ONLY`, `ECVF_CHEAT`, and `ECVF_UNREGISTERED`, while allowing `ECVF_SCALABILITY`.
#[inline]
pub const fn classify_cvar_flags(flags: u32) -> Result<(), CvarWriteResult> {
    if (flags & ECVF_UNREGISTERED) != 0 {
        return Err(CvarWriteResult::NotFound);
    }
    if (flags & ECVF_READ_ONLY) != 0 {
        return Err(CvarWriteResult::ReadOnly);
    }
    if (flags & ECVF_CHEAT) != 0 {
        return Err(CvarWriteResult::CheatBlocked);
    }
    Ok(())
}

/// Return the live `IConsoleManager*` singleton if already initialized, or `None` if unavailable.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn get_console_manager(g: &EngineGlobals) -> Option<*mut c_void> {
    if g.iconsole_manager_singleton == 0
        || !is_readable_range(g.iconsole_manager_singleton, size_of::<usize>())
    {
        return None;
    }
    let ptr = *(g.iconsole_manager_singleton as *const *mut c_void);
    if ptr.is_null() || !is_readable_range(ptr as usize, size_of::<usize>()) {
        return None;
    }
    Some(ptr)
}

unsafe fn vtable_fn(obj: *mut c_void, byte_offset: usize) -> Option<usize> {
    if obj.is_null() || !is_readable_range(obj as usize, size_of::<usize>()) {
        return None;
    }
    let vt = *(obj as *const usize);
    let slot_addr = vt.checked_add(byte_offset)?;
    if !is_readable_range(slot_addr, size_of::<usize>()) {
        return None;
    }
    let func = *(slot_addr as *const usize);
    if func == 0 { None } else { Some(func) }
}

/// Look up an `IConsoleVariable*` by name via `FConsoleManager::FindConsoleVariable`.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn find_cvar(g: &EngineGlobals, name: &str) -> Option<*mut c_void> {
    if name.is_empty() {
        return None;
    }
    let mgr = get_console_manager(g)?;
    let fn_addr = if g.fconsole_manager_find_cvar != 0 {
        g.fconsole_manager_find_cvar
    } else {
        vtable_fn(mgr, FCONSOLE_MANAGER_VTABLE_FIND_CVAR)?
    };
    type FnFindCvar = unsafe extern "C" fn(*mut c_void, *const u16, u8) -> *mut c_void;
    let f: FnFindCvar = core::mem::transmute(fn_addr);
    let mut wide: Vec<u16> = name.encode_utf16().collect();
    wide.push(0);
    let res = catch_unwind(AssertUnwindSafe(|| f(mgr, wide.as_ptr(), 1))).ok()?;
    if res.is_null() || !is_readable_range(res as usize, size_of::<usize>()) {
        None
    } else {
        Some(res)
    }
}

/// Read raw `EConsoleVariableFlags` from a resolved `IConsoleVariable*`.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn get_cvar_flags(g: &EngineGlobals, name: &str) -> Option<u32> {
    let cvar = find_cvar(g, name)?;
    let fn_addr = vtable_fn(cvar, ICVAR_VTABLE_GET_FLAGS)?;
    type FnGetFlags = unsafe extern "C" fn(*mut c_void) -> u32;
    let f: FnGetFlags = core::mem::transmute(fn_addr);
    catch_unwind(AssertUnwindSafe(|| f(cvar))).ok()
}

/// Read an integer CVar value via `IConsoleVariable::GetInt`.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn get_cvar_int(g: &EngineGlobals, name: &str) -> Option<i32> {
    let cvar = find_cvar(g, name)?;
    let fn_addr = vtable_fn(cvar, ICVAR_VTABLE_GET_INT)?;
    type FnGetInt = unsafe extern "C" fn(*mut c_void) -> i32;
    let f: FnGetInt = core::mem::transmute(fn_addr);
    catch_unwind(AssertUnwindSafe(|| f(cvar))).ok()
}

/// Read a float CVar value via `IConsoleVariable::GetFloat`.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn get_cvar_float(g: &EngineGlobals, name: &str) -> Option<f32> {
    let cvar = find_cvar(g, name)?;
    let fn_addr = vtable_fn(cvar, ICVAR_VTABLE_GET_FLOAT)?;
    type FnGetFloat = unsafe extern "C" fn(*mut c_void) -> f32;
    let f: FnGetFloat = core::mem::transmute(fn_addr);
    catch_unwind(AssertUnwindSafe(|| f(cvar))).ok()
}

/// Safely write a console variable using `ECVF_SET_BY_CODE` after checking flag guards.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn set_cvar_safe(g: &EngineGlobals, name: &str, value: &str) -> CvarWriteResult {
    if get_console_manager(g).is_none() {
        return CvarWriteResult::NotReady;
    }
    let Some(cvar) = find_cvar(g, name) else {
        return CvarWriteResult::NotFound;
    };
    let Some(get_flags_addr) = vtable_fn(cvar, ICVAR_VTABLE_GET_FLAGS) else {
        return CvarWriteResult::NotReady;
    };
    type FnGetFlags = unsafe extern "C" fn(*mut c_void) -> u32;
    let get_flags: FnGetFlags = core::mem::transmute(get_flags_addr);
    let Ok(flags) = catch_unwind(AssertUnwindSafe(|| get_flags(cvar))) else {
        return CvarWriteResult::NotReady;
    };
    if let Err(blocked) = classify_cvar_flags(flags) {
        return blocked;
    }
    let Some(set_addr) = vtable_fn(cvar, ICVAR_VTABLE_SET) else {
        return CvarWriteResult::NotReady;
    };
    type FnSet = unsafe extern "C" fn(*mut c_void, *const u16, u32);
    let set_fn: FnSet = core::mem::transmute(set_addr);
    let mut wide: Vec<u16> = value.encode_utf16().collect();
    wide.push(0);
    if catch_unwind(AssertUnwindSafe(|| set_fn(cvar, wide.as_ptr(), ECVF_SET_BY_CODE))).is_ok() {
        CvarWriteResult::Applied
    } else {
        CvarWriteResult::NotReady
    }
}

/// Capture a diagnostic matrix of flags and current values for the named CVars.
///
/// # Safety
/// Must be called on the UE game thread.
pub unsafe fn dump_cvar_flags_matrix(g: &EngineGlobals, names: &[&str]) -> Vec<CvarFlagsSnapshot> {
    names
        .iter()
        .map(|&name| {
            let Some(flags) = get_cvar_flags(g, name) else {
                return CvarFlagsSnapshot {
                    name: name.to_string(),
                    found: false,
                    flags: 0,
                    is_read_only: false,
                    is_cheat: false,
                    is_scalability: false,
                    is_unregistered: false,
                    set_by_priority: 0,
                    int_value: None,
                    float_value: None,
                };
            };
            CvarFlagsSnapshot {
                name: name.to_string(),
                found: true,
                flags,
                is_read_only: (flags & ECVF_READ_ONLY) != 0,
                is_cheat: (flags & ECVF_CHEAT) != 0,
                is_scalability: (flags & ECVF_SCALABILITY) != 0,
                is_unregistered: (flags & ECVF_UNREGISTERED) != 0,
                set_by_priority: flags & ECVF_SET_BY_MASK,
                int_value: get_cvar_int(g, name),
                float_value: get_cvar_float(g, name),
            }
        })
        .collect()
}

/// Fallback console command execution via `UKismetSystemLibrary::ExecuteConsoleCommand` (`ProcessEvent`).
/// Prefer `set_cvar_safe` for individual CVars because it verifies flags prior to writing.
///
/// # Safety
/// Must be called on the UE game thread with a valid `world_context`.
pub unsafe fn exec_console_command_via_kismet(
    g: &EngineGlobals,
    world_context: *mut c_void,
    command: &str,
    specific_player: *mut c_void,
) -> Result<(), String> {
    if world_context.is_null() {
        return Err("exec_console_command_via_kismet: null world_context".to_string());
    }
    let mem = FMemory::from_globals(g);
    if !mem.is_valid() {
        return Err("exec_console_command_via_kismet: FMemory symbols not resolved".to_string());
    }
    let pool = global_name_pool(g).ok_or_else(|| "FNamePool not initialized".to_string())?;
    let mut cdo = static_find_object(
        g,
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        "/Script/Engine.Default__KismetSystemLibrary",
        false,
    );
    let mut func = static_find_object(
        g,
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        "/Script/Engine.KismetSystemLibrary:ExecuteConsoleCommand",
        false,
    ) as *mut UFunction;
    if (cdo.is_null() || func.is_null()) && g.guobject_array != 0 {
        let arr = &*(g.guobject_array as *const FUObjectArray);
        if cdo.is_null() {
            cdo = find_object_by_name(arr, pool, "Default__KismetSystemLibrary")
                .unwrap_or(core::ptr::null_mut());
        }
        if func.is_null() && !cdo.is_null() && !(*cdo).class_private.is_null() {
            func = find_function(&(*(*cdo).class_private).base, pool, "ExecuteConsoleCommand")
                .unwrap_or(core::ptr::null_mut());
        }
    }
    if cdo.is_null() || func.is_null() {
        return Err("KismetSystemLibrary::ExecuteConsoleCommand not found".to_string());
    }
    let fstruct = &(*func).base;
    let parms_size = ((*func).parms_size as usize).max(0x20);
    if parms_size > 256 {
        return Err(format!("ExecuteConsoleCommand unexpected ParmsSize {parms_size:#x}"));
    }
    let world_off = resolve_property_offset(fstruct, pool, "WorldContextObject")
        .ok_or_else(|| "missing param WorldContextObject".to_string())?
        .offset;
    let cmd_off = resolve_property_offset(fstruct, pool, "Command")
        .ok_or_else(|| "missing param Command".to_string())?
        .offset;
    let pc_off = resolve_property_offset(fstruct, pool, "SpecificPlayer").map(|p| p.offset);
    if world_off + 8 > parms_size || cmd_off + 16 > parms_size {
        return Err("ExecuteConsoleCommand param offsets out of bounds".to_string());
    }
    let cmd_ue = UeFString::from_str(mem, command)?;
    let mut buf = [0u8; 256];
    *(buf.as_mut_ptr().add(world_off) as *mut *mut c_void) = world_context;
    core::ptr::write(buf.as_mut_ptr().add(cmd_off) as *mut _, *cmd_ue.as_raw());
    if let Some(off) = pc_off {
        if off + 8 <= parms_size {
            *(buf.as_mut_ptr().add(off) as *mut *mut c_void) = specific_player;
        }
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        invoke_process_event(g, cdo as *mut c_void, func as *mut c_void, buf.as_mut_ptr() as *mut c_void)
    }));
    drop(cmd_ue);
    match res {
        Ok(inner) => inner,
        Err(_) => Err("ExecuteConsoleCommand panicked".to_string()),
    }
}
