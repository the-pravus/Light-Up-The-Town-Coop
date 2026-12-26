//! Minimal Win32 bindings for `lutt-qol`.
//!
//! Avoids static store-library imports, avoids focus-stealing APIs, and resolves
//! `SetProcessInformation` dynamically so older Wine/CrossOver runtimes degrade cleanly.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use core::ffi::c_void;
use core::mem;

pub type HMODULE = *mut c_void;
pub type HANDLE = *mut c_void;
pub type HWND = *mut c_void;
pub type BOOL = i32;
pub type DWORD = u32;
pub type WORD = u16;
pub type UINT = u32;
pub type LONG = i32;
pub type LPCWSTR = *const u16;
pub type LPWSTR = *mut u16;
pub type LPCSTR = *const i8;
pub type LPTHREAD_START_ROUTINE = Option<unsafe extern "system" fn(*mut c_void) -> DWORD>;

pub const DLL_PROCESS_DETACH: DWORD = 0;
pub const DLL_PROCESS_ATTACH: DWORD = 1;

pub const LOAD_LIBRARY_SEARCH_SYSTEM32: DWORD = 0x0000_0800;
pub const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: DWORD = 0x0000_0004;
pub const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: DWORD = 0x0000_0002;

pub const ES_SYSTEM_REQUIRED: DWORD = 0x0000_0001;
pub const ES_CONTINUOUS: DWORD = 0x8000_0000;

pub const PROCESS_POWER_THROTTLING_CURRENT_VERSION: DWORD = 1;
pub const PROCESS_POWER_THROTTLING_EXECUTION_SPEED: DWORD = 0x0000_0001;
pub const PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION: DWORD = 0x0000_0004;
pub const PROCESS_INFORMATION_CLASS_POWER_THROTTLING: i32 = 4;

pub const MOVEFILE_REPLACE_EXISTING: DWORD = 0x0000_0001;
pub const MOVEFILE_WRITE_THROUGH: DWORD = 0x0000_0008;

pub const WAIT_OBJECT_0: DWORD = 0;
pub const INFINITE: DWORD = 0xFFFF_FFFF;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct POINT {
    pub x: LONG,
    pub y: LONG,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct RECT {
    pub left: LONG,
    pub top: LONG,
    pub right: LONG,
    pub bottom: LONG,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SYSTEMTIME {
    pub wYear: WORD,
    pub wMonth: WORD,
    pub wDayOfWeek: WORD,
    pub wDay: WORD,
    pub wHour: WORD,
    pub wMinute: WORD,
    pub wSecond: WORD,
    pub wMilliseconds: WORD,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PROCESS_POWER_THROTTLING_STATE {
    pub Version: DWORD,
    pub ControlMask: DWORD,
    pub StateMask: DWORD,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PROCESS_MEMORY_COUNTERS {
    pub cb: DWORD,
    pub PageFaultCount: DWORD,
    pub PeakWorkingSetSize: usize,
    pub WorkingSetSize: usize,
    pub QuotaPeakPagedPoolUsage: usize,
    pub QuotaPagedPoolUsage: usize,
    pub QuotaPeakNonPagedPoolUsage: usize,
    pub QuotaNonPagedPoolUsage: usize,
    pub PagefileUsage: usize,
    pub PeakPagefileUsage: usize,
}

type FnSetProcessInformation = unsafe extern "system" fn(
    hProcess: HANDLE,
    ProcessInformationClass: i32,
    ProcessInformation: *const c_void,
    ProcessInformationSize: DWORD,
) -> BOOL;

#[link(name = "kernel32")]
extern "system" {
    pub fn DisableThreadLibraryCalls(hLibModule: HMODULE) -> BOOL;
    pub fn CreateThread(
        lpThreadAttributes: *const c_void,
        dwStackSize: usize,
        lpStartAddress: LPTHREAD_START_ROUTINE,
        lpParameter: *mut c_void,
        dwCreationFlags: DWORD,
        lpThreadId: *mut DWORD,
    ) -> HANDLE;
    pub fn WaitForSingleObject(hHandle: HANDLE, dwMilliseconds: DWORD) -> DWORD;
    pub fn CloseHandle(hObject: HANDLE) -> BOOL;
    pub fn GetModuleFileNameW(hModule: HMODULE, lpFilename: LPWSTR, nSize: DWORD) -> DWORD;
    pub fn GetModuleHandleW(lpModuleName: LPCWSTR) -> HMODULE;
    pub fn GetModuleHandleExW(
        dwFlags: DWORD,
        lpModuleName: *const c_void,
        phModule: *mut HMODULE,
    ) -> BOOL;
    pub fn LoadLibraryExW(lpLibFileName: LPCWSTR, hFile: HANDLE, dwFlags: DWORD) -> HMODULE;
    pub fn LoadLibraryW(lpLibFileName: LPCWSTR) -> HMODULE;
    pub fn GetSystemDirectoryW(lpBuffer: LPWSTR, uSize: UINT) -> UINT;
    pub fn GetProcAddress(hModule: HMODULE, lpProcName: LPCSTR) -> *const c_void;
    pub fn GetCurrentProcessId() -> DWORD;
    pub fn GetCurrentThreadId() -> DWORD;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn GetLocalTime(lpSystemTime: *mut SYSTEMTIME);
    pub fn SetThreadExecutionState(esFlags: DWORD) -> DWORD;
    pub fn OutputDebugStringA(lpOutputString: LPCSTR);
    pub fn MoveFileExW(
        lpExistingFileName: LPCWSTR,
        lpNewFileName: LPCWSTR,
        dwFlags: DWORD,
    ) -> BOOL;
    pub fn K32GetProcessMemoryInfo(
        Process: HANDLE,
        ppsmemCounters: *mut PROCESS_MEMORY_COUNTERS,
        cb: DWORD,
    ) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowThreadProcessId(hWnd: HWND, lpdwProcessId: *mut DWORD) -> DWORD;
    pub fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    pub fn ClientToScreen(hWnd: HWND, lpPoint: *mut POINT) -> BOOL;
    pub fn ClipCursor(lpRect: *const RECT) -> BOOL;
}

/// Resolve `kernel32!SetProcessInformation` dynamically so older Wine builds skip it cleanly.
pub fn set_process_information_dynamic(
    h_process: HANDLE,
    info_class: i32,
    info_ptr: *const c_void,
    info_size: DWORD,
) -> bool {
    let kernel32 = to_wide_null("kernel32.dll");
    unsafe {
        let hmod = GetModuleHandleW(kernel32.as_ptr());
        if hmod.is_null() {
            return false;
        }
        let proc = GetProcAddress(hmod, b"SetProcessInformation\0".as_ptr() as LPCSTR);
        if proc.is_null() {
            return false;
        }
        let func: FnSetProcessInformation = mem::transmute(proc);
        func(h_process, info_class, info_ptr, info_size) != 0
    }
}

/// Confine cursor to `hwnd`'s client area when the process owns the foreground window.
pub fn clip_cursor_to_hwnd_client(hwnd: HWND) -> bool {
    if hwnd.is_null() || !is_current_process_foreground() {
        return false;
    }
    let mut rc = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rc) } == 0 {
        return false;
    }
    let mut tl = POINT { x: rc.left, y: rc.top };
    let mut br = POINT { x: rc.right, y: rc.bottom };
    unsafe {
        if ClientToScreen(hwnd, &mut tl) == 0 || ClientToScreen(hwnd, &mut br) == 0 {
            return false;
        }
        let screen_rc = RECT { left: tl.x, top: tl.y, right: br.x, bottom: br.y };
        if screen_rc.right <= screen_rc.left || screen_rc.bottom <= screen_rc.top {
            return false;
        }
        ClipCursor(&screen_rc) != 0
    }
}

/// Release any active Win32 cursor clip rectangle.
pub fn release_cursor_clip() -> bool {
    unsafe { ClipCursor(core::ptr::null()) != 0 }
}

/// Query the client area of `hwnd` in screen coordinates (`None` on invalid HWND).
pub fn window_client_screen_rect(hwnd: HWND) -> Option<RECT> {
    if hwnd.is_null() {
        return None;
    }
    let mut rc = RECT::default();
    unsafe {
        if GetClientRect(hwnd, &mut rc) == 0 {
            return None;
        }
        let mut tl = POINT { x: rc.left, y: rc.top };
        let mut br = POINT { x: rc.right, y: rc.bottom };
        if ClientToScreen(hwnd, &mut tl) == 0 || ClientToScreen(hwnd, &mut br) == 0 {
            return None;
        }
        Some(RECT { left: tl.x, top: tl.y, right: br.x, bottom: br.y })
    }
}

/// Returns `true` iff the desktop foreground window belongs to the current process.
pub fn is_current_process_foreground() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut fg_pid: DWORD = 0;
        let _ = GetWindowThreadProcessId(fg, &mut fg_pid);
        fg_pid != 0 && fg_pid == GetCurrentProcessId()
    }
}

/// Read-only query of the current process working set in bytes (`0` on failure).
pub fn current_working_set_bytes() -> u64 {
    let mut pmc = PROCESS_MEMORY_COUNTERS {
        cb: mem::size_of::<PROCESS_MEMORY_COUNTERS>() as DWORD,
        ..PROCESS_MEMORY_COUNTERS::default()
    };
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc,
            mem::size_of::<PROCESS_MEMORY_COUNTERS>() as DWORD,
        )
    };
    if ok != 0 {
        pmc.WorkingSetSize as u64
    } else {
        0
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    let mut out: Vec<u16> = s.encode_utf16().collect();
    out.push(0);
    out
}

pub fn current_exe_path_string() -> String {
    let mut buf = [0u16; 1024];
    let len = unsafe { GetModuleFileNameW(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) };
    if len == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
}

pub fn basename_from_path(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Loader-lock-safe check for `LightUpTheTown-Win64-Shipping.exe`.
pub fn is_target_shipping_exe() -> bool {
    const TARGET: &[u8] = b"lightupthetown-win64-shipping.exe";
    let mut buf = [0u16; 512];
    let len = unsafe { GetModuleFileNameW(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len > buf.len() {
        return false;
    }
    let mut start = 0usize;
    for (i, &ch) in buf[..len].iter().enumerate() {
        if ch == b'\\' as u16 || ch == b'/' as u16 {
            start = i + 1;
        }
    }
    let name = &buf[start..len];
    if name.len() != TARGET.len() {
        return false;
    }
    name.iter().zip(TARGET.iter()).all(|(&w, &expected)| {
        w <= 0x7F && (w as u8).to_ascii_lowercase() == expected
    })
}

pub fn is_module_loaded(name: &str) -> bool {
    let wide = to_wide_null(name);
    unsafe { !GetModuleHandleW(wide.as_ptr()).is_null() }
}

pub fn local_timestamp_string() -> String {
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basename_and_wide_null_work() {
        assert_eq!(basename_from_path(r"C:\Games\LUTT\LightUpTheTown.exe"), "LightUpTheTown.exe");
        assert_eq!(basename_from_path("a/b/c.dll"), "c.dll");
        assert_eq!(to_wide_null("ab"), vec![b'a' as u16, b'b' as u16, 0]);
        assert!(window_client_screen_rect(core::ptr::null_mut()).is_none());
        assert!(!clip_cursor_to_hwnd_client(core::ptr::null_mut()));
    }
}

pub fn current_process_id() -> u32 {
    unsafe { GetCurrentProcessId() }
}

pub fn replace_file_atomic(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn MoveFileExW(lpExistingFileName: *const u16, lpNewFileName: *const u16, dwFlags: u32) -> i32;
    }
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;
    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(core::iter::once(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(core::iter::once(0)).collect();
    let ok = unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}
