//! Environment-gated background test settings (`LUTT_BG_PLAYTEST=1`).
//!
//! Inactive during normal play. When enabled, disables Windows background power
//! throttling dynamically via `GetProcAddress` (without stealing focus) and
//! redirects mod data directories to `LUTT_TEST_SAVE_ROOT`.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::env;
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::bridge::host_bridge;
use crate::runtime::logger;
use crate::runtime::win32::{
    set_process_information_dynamic, to_wide_null, ClientToScreen, GetClientRect,
    GetCurrentProcess, GetCurrentProcessId, GetForegroundWindow, GetModuleHandleW, GetProcAddress,
    GetWindowThreadProcessId, SetThreadExecutionState, BOOL, DWORD, ES_CONTINUOUS,
    ES_SYSTEM_REQUIRED, HWND, LPCSTR, POINT, PROCESS_INFORMATION_CLASS_POWER_THROTTLING,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE, RECT, UINT,
};

#[derive(Debug, Clone)]
pub struct BgPlaytestConfig {
    pub enabled: bool,
    pub test_save_root: Option<PathBuf>,
    pub control_port: Option<u16>,
    pub data_dir: PathBuf,
    pub initial_fg_hwnd: usize,
}

static BG_CONFIG: OnceLock<BgPlaytestConfig> = OnceLock::new();
static VC_ENV_ENABLED: AtomicBool = AtomicBool::new(false);
static VC_INSTALLED: AtomicBool = AtomicBool::new(false);
static VC_ENGAGED_ONCE: AtomicBool = AtomicBool::new(false);
static VC_ACTIVE: AtomicBool = AtomicBool::new(false);
static VC_X: AtomicI32 = AtomicI32::new(0);
static VC_Y: AtomicI32 = AtomicI32::new(0);
static VC_MAIN_HWND: AtomicUsize = AtomicUsize::new(0);
static VC_ORIG_WNDPROC: AtomicUsize = AtomicUsize::new(0);
static VC_TICK_DIV: AtomicU32 = AtomicU32::new(0);
static VC_MOUSE_MSGS: AtomicU64 = AtomicU64::new(0);
static VC_FOCUS_EATEN: AtomicU64 = AtomicU64::new(0);

static ORIG_GET_CURSOR_POS: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_FG_WINDOW: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_ACTIVE_WINDOW: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_FOCUS: AtomicUsize = AtomicUsize::new(0);

static TARGET_GET_CURSOR_POS: AtomicUsize = AtomicUsize::new(0);
static TARGET_GET_FG_WINDOW: AtomicUsize = AtomicUsize::new(0);
static TARGET_GET_ACTIVE_WINDOW: AtomicUsize = AtomicUsize::new(0);
static TARGET_GET_FOCUS: AtomicUsize = AtomicUsize::new(0);

static FN_CALL_WNDPROC_W: AtomicUsize = AtomicUsize::new(0);
static FN_SET_WNDLONG_PTR_W: AtomicUsize = AtomicUsize::new(0);
static FN_GET_WNDLONG_PTR_W: AtomicUsize = AtomicUsize::new(0);
static FN_POST_MSG_W: AtomicUsize = AtomicUsize::new(0);
static FN_ENUM_WINDOWS: AtomicUsize = AtomicUsize::new(0);
static FN_IS_VISIBLE: AtomicUsize = AtomicUsize::new(0);
static FN_GET_WINDOW: AtomicUsize = AtomicUsize::new(0);

const GWLP_WNDPROC: i32 = -4;
const GW_OWNER: UINT = 4;
const WM_ACTIVATE: UINT = 0x0006;
const WM_SETFOCUS: UINT = 0x0007;
const WM_KILLFOCUS: UINT = 0x0008;
const WM_ACTIVATEAPP: UINT = 0x001C;
const WM_NCACTIVATE: UINT = 0x0086;
const WM_MOUSEMOVE: UINT = 0x0200;
const WM_LBUTTONDOWN: UINT = 0x0201;
const WM_LBUTTONUP: UINT = 0x0202;
const WM_LBUTTONDBLCLK: UINT = 0x0203;
const WM_RBUTTONDOWN: UINT = 0x0204;
const WM_RBUTTONUP: UINT = 0x0205;
const WM_RBUTTONDBLCLK: UINT = 0x0206;
const WM_MBUTTONDOWN: UINT = 0x0207;
const WM_MBUTTONUP: UINT = 0x0208;
const WM_MOUSEWHEEL: UINT = 0x020A;
const WM_MOUSEHWHEEL: UINT = 0x020E;
const WA_INACTIVE: usize = 0;
const WA_ACTIVE: usize = 1;

type FnWndProc = unsafe extern "system" fn(HWND, UINT, usize, isize) -> isize;
type FnCallWindowProcW = unsafe extern "system" fn(usize, HWND, UINT, usize, isize) -> isize;
type FnSetWindowLongPtrW = unsafe extern "system" fn(HWND, i32, isize) -> isize;
type FnGetWindowLongPtrW = unsafe extern "system" fn(HWND, i32) -> isize;
type FnPostMessageW = unsafe extern "system" fn(HWND, UINT, usize, isize) -> BOOL;
type FnEnumWindowsCb = unsafe extern "system" fn(HWND, isize) -> BOOL;
type FnEnumWindows = unsafe extern "system" fn(FnEnumWindowsCb, isize) -> BOOL;
type FnIsWindowVisible = unsafe extern "system" fn(HWND) -> BOOL;
type FnGetWindow = unsafe extern "system" fn(HWND, UINT) -> HWND;
type FnGetCursorPos = unsafe extern "system" fn(*mut POINT) -> BOOL;
type FnGetHwnd = unsafe extern "system" fn() -> HWND;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusLossAction {
    Forward,
    EatZero,
    CoerceTrue,
}

fn is_strict_bg_env(val: Option<&str>) -> bool {
    val == Some("1")
}

/// Extract signed 16-bit `(x, y)` coordinates from a Win32 mouse message `lParam`.
pub fn decode_lparam_xy(lparam: isize) -> (i32, i32) {
    let x = (lparam as u16) as i16 as i32;
    let y = ((lparam >> 16) as u16) as i16 as i32;
    (x, y)
}

pub fn is_client_mouse_msg(msg: UINT) -> bool {
    matches!(
        msg,
        WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_RBUTTONDOWN
            | WM_RBUTTONUP
            | WM_RBUTTONDBLCLK
            | WM_MBUTTONDOWN
            | WM_MBUTTONUP
    )
}

pub fn is_screen_mouse_msg(msg: UINT) -> bool {
    matches!(msg, WM_MOUSEWHEEL | WM_MOUSEHWHEEL)
}

pub fn focus_loss_action(msg: UINT, wparam: usize, active: bool) -> FocusLossAction {
    if !active {
        return FocusLossAction::Forward;
    }
    match msg {
        WM_ACTIVATE if (wparam & 0xFFFF) == WA_INACTIVE => FocusLossAction::EatZero,
        WM_ACTIVATEAPP if wparam == 0 => FocusLossAction::EatZero,
        WM_NCACTIVATE if wparam == 0 => FocusLossAction::CoerceTrue,
        WM_KILLFOCUS => FocusLossAction::EatZero,
        _ => FocusLossAction::Forward,
    }
}

#[inline]
pub fn vcursor_env_active() -> bool {
    VC_ENV_ENABLED.load(Ordering::Relaxed)
}

pub fn is_virtual_cursor_installed() -> bool {
    VC_INSTALLED.load(Ordering::Acquire)
}

pub fn is_virtual_cursor_active() -> bool {
    VC_ACTIVE.load(Ordering::Acquire)
}

/// Read-only snapshot of virtual cursor hook state and counters.
pub fn virtual_cursor_stats() -> (bool, bool, usize, u64, u64, i32, i32) {
    (
        VC_INSTALLED.load(Ordering::Acquire),
        VC_ACTIVE.load(Ordering::Acquire),
        VC_MAIN_HWND.load(Ordering::Acquire),
        VC_MOUSE_MSGS.load(Ordering::Relaxed),
        VC_FOCUS_EATEN.load(Ordering::Relaxed),
        VC_X.load(Ordering::Relaxed),
        VC_Y.load(Ordering::Relaxed),
    )
}

fn parse_env_bool(key: &str) -> bool {
    match env::var(key) {
        Ok(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => false,
    }
}

fn parse_env_nonempty_path(key: &str) -> Option<PathBuf> {
    env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn parse_env_port(key: &str) -> Option<u16> {
    env::var(key)
        .ok()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&p| p > 0)
}

/// Resolve `%LOCALAPPDATA%\LightUpTheTown\Saved\<data_dir_name>` (or test root override).
pub fn resolve_data_dir(test_save_root: Option<&PathBuf>) -> PathBuf {
    let dir_name = host_bridge().data_dir_name();
    if let Some(root) = test_save_root {
        return root.join(dir_name);
    }
    if let Ok(local_app) = env::var("LOCALAPPDATA") {
        if !local_app.trim().is_empty() {
            let saved_folder = crate::save_router::resolve_saved_folder_name();
            return PathBuf::from(local_app)
                .join("LightUpTheTown")
                .join(saved_folder)
                .join(dir_name);
        }
    }
    env::temp_dir().join(format!("LightUpTheTown_{dir_name}"))
}

pub fn init_config() -> &'static BgPlaytestConfig {
    BG_CONFIG.get_or_init(|| {
        let enabled = parse_env_bool("LUTT_BG_PLAYTEST");
        let strict_bg = is_strict_bg_env(env::var("LUTT_BG_PLAYTEST").ok().as_deref());
        VC_ENV_ENABLED.store(strict_bg, Ordering::Release);
        let test_save_root = parse_env_nonempty_path("LUTT_TEST_SAVE_ROOT");
        let control_port = if enabled {
            parse_env_port("LUTT_TEST_CONTROL_PORT")
        } else {
            None
        };
        let data_dir = resolve_data_dir(test_save_root.as_ref());
        let initial_fg_hwnd = unsafe { GetForegroundWindow() as usize };

        BgPlaytestConfig {
            enabled,
            test_save_root,
            control_port,
            data_dir,
            initial_fg_hwnd,
        }
    })
}

pub fn config() -> &'static BgPlaytestConfig {
    init_config()
}

/// Apply unfocused keep-alive hints without touching foreground focus or Z-order.
pub fn apply_unfocused_keepalive() -> (bool, bool) {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    let pt_ok = set_process_information_dynamic(
        unsafe { GetCurrentProcess() },
        PROCESS_INFORMATION_CLASS_POWER_THROTTLING,
        (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
        core::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
    );
    let exec_ok = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) } != 0;
    (pt_ok, exec_ok)
}

pub fn observe_foreground_hwnd() -> usize {
    unsafe { GetForegroundWindow() as usize }
}

unsafe fn user32_proc(name: &[u8]) -> usize {
    let u32_mod = GetModuleHandleW(to_wide_null("user32.dll").as_ptr());
    if u32_mod.is_null() {
        return 0;
    }
    GetProcAddress(u32_mod, name.as_ptr() as LPCSTR) as usize
}

struct EnumBest {
    pid: DWORD,
    best_hwnd: usize,
    best_area: i64,
}

unsafe extern "system" fn enum_main_hwnd_cb(hwnd: HWND, lparam: isize) -> BOOL {
    let best = &mut *(lparam as *mut EnumBest);
    let mut pid: DWORD = 0;
    let _ = GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != best.pid {
        return 1;
    }
    let is_vis = FN_IS_VISIBLE.load(Ordering::Relaxed);
    let get_win = FN_GET_WINDOW.load(Ordering::Relaxed);
    if is_vis != 0 {
        let f: FnIsWindowVisible = core::mem::transmute(is_vis);
        if f(hwnd) == 0 {
            return 1;
        }
    }
    if get_win != 0 {
        let f: FnGetWindow = core::mem::transmute(get_win);
        if !f(hwnd, GW_OWNER).is_null() {
            return 1;
        }
    }
    let mut rc = RECT::default();
    if GetClientRect(hwnd, &mut rc) != 0 {
        let w = (rc.right - rc.left) as i64;
        let h = (rc.bottom - rc.top) as i64;
        if w >= 320 && h >= 200 && w * h > best.best_area {
            best.best_area = w * h;
            best.best_hwnd = hwnd as usize;
        }
    }
    1
}

unsafe fn find_game_main_hwnd() -> usize {
    let enum_fn = FN_ENUM_WINDOWS.load(Ordering::Relaxed);
    if enum_fn == 0 {
        return 0;
    }
    let mut state = EnumBest {
        pid: GetCurrentProcessId(),
        best_hwnd: 0,
        best_area: 0,
    };
    let f: FnEnumWindows = core::mem::transmute(enum_fn);
    let _ = f(enum_main_hwnd_cb, (&mut state as *mut EnumBest) as isize);
    state.best_hwnd
}

unsafe extern "system" fn detour_get_cursor_pos(pt: *mut POINT) -> BOOL {
    if !pt.is_null() && VC_ACTIVE.load(Ordering::Acquire) {
        (*pt).x = VC_X.load(Ordering::Relaxed);
        (*pt).y = VC_Y.load(Ordering::Relaxed);
        return 1;
    }
    let orig = ORIG_GET_CURSOR_POS.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let f: FnGetCursorPos = core::mem::transmute(orig);
    f(pt)
}

unsafe extern "system" fn detour_get_fg_window() -> HWND {
    if VC_ACTIVE.load(Ordering::Acquire) {
        let h = VC_MAIN_HWND.load(Ordering::Acquire);
        if h != 0 {
            return h as HWND;
        }
    }
    let orig = ORIG_GET_FG_WINDOW.load(Ordering::Acquire);
    if orig == 0 {
        return core::ptr::null_mut();
    }
    let f: FnGetHwnd = core::mem::transmute(orig);
    f()
}

unsafe extern "system" fn detour_get_active_window() -> HWND {
    if VC_ACTIVE.load(Ordering::Acquire) {
        let h = VC_MAIN_HWND.load(Ordering::Acquire);
        if h != 0 {
            return h as HWND;
        }
    }
    let orig = ORIG_GET_ACTIVE_WINDOW.load(Ordering::Acquire);
    if orig == 0 {
        return core::ptr::null_mut();
    }
    let f: FnGetHwnd = core::mem::transmute(orig);
    f()
}

unsafe extern "system" fn detour_get_focus() -> HWND {
    if VC_ACTIVE.load(Ordering::Acquire) {
        let h = VC_MAIN_HWND.load(Ordering::Acquire);
        if h != 0 {
            let orig = ORIG_GET_FOCUS.load(Ordering::Acquire);
            if orig != 0 {
                let f: FnGetHwnd = core::mem::transmute(orig);
                let cur = f();
                if cur.is_null() || cur as usize != h {
                    return h as HWND;
                }
                return cur;
            }
            return h as HWND;
        }
    }
    let orig = ORIG_GET_FOCUS.load(Ordering::Acquire);
    if orig == 0 {
        return core::ptr::null_mut();
    }
    let f: FnGetHwnd = core::mem::transmute(orig);
    f()
}

unsafe extern "system" fn proxy_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: usize,
    lparam: isize,
) -> isize {
    let orig = VC_ORIG_WNDPROC.load(Ordering::Acquire);
    let call_fn = FN_CALL_WNDPROC_W.load(Ordering::Acquire);
    if orig == 0 || call_fn == 0 {
        return 0;
    }
    let call_orig: FnCallWindowProcW = core::mem::transmute(call_fn);

    if is_client_mouse_msg(msg) || is_screen_mouse_msg(msg) {
        let (x, y) = decode_lparam_xy(lparam);
        let mut pt = POINT { x, y };
        if is_client_mouse_msg(msg) {
            let _ = ClientToScreen(hwnd, &mut pt);
        }
        VC_X.store(pt.x, Ordering::Relaxed);
        VC_Y.store(pt.y, Ordering::Relaxed);
        VC_ACTIVE.store(true, Ordering::Release);
        VC_MOUSE_MSGS.fetch_add(1, Ordering::Relaxed);
        if !VC_ENGAGED_ONCE.swap(true, Ordering::SeqCst) {
            let post_fn = FN_POST_MSG_W.load(Ordering::Relaxed);
            if post_fn != 0 {
                let post: FnPostMessageW = core::mem::transmute(post_fn);
                let _ = post(hwnd, WM_ACTIVATEAPP, 1, 0);
                let _ = post(hwnd, WM_ACTIVATE, WA_ACTIVE, 0);
                let _ = post(hwnd, WM_SETFOCUS, 0, 0);
            }
            logger::info(
                "VCURSOR_ENGAGED",
                &format!("hwnd=0x{:x} sx={} sy={} msg=0x{:x}", hwnd as usize, pt.x, pt.y, msg),
            );
        }
        return call_orig(orig, hwnd, msg, wparam, lparam);
    }

    match focus_loss_action(msg, wparam, VC_ACTIVE.load(Ordering::Acquire)) {
        FocusLossAction::EatZero => {
            VC_FOCUS_EATEN.fetch_add(1, Ordering::Relaxed);
            0
        }
        FocusLossAction::CoerceTrue => {
            VC_FOCUS_EATEN.fetch_add(1, Ordering::Relaxed);
            call_orig(orig, hwnd, msg, 1, lparam)
        }
        FocusLossAction::Forward => call_orig(orig, hwnd, msg, wparam, lparam),
    }
}

unsafe fn install_one_hook(
    sym: &[u8],
    detour: *mut c_void,
    target_slot: &AtomicUsize,
    orig_slot: &AtomicUsize,
) -> Result<(), String> {
    let target = user32_proc(sym);
    if target == 0 {
        return Err("missing user32 export".to_string());
    }
    let orig = lutt_ue5::install_detour(target, detour)?;
    target_slot.store(target, Ordering::Release);
    orig_slot.store(orig as usize, Ordering::Release);
    Ok(())
}

/// Game-thread installer polled only when `LUTT_BG_PLAYTEST=1`.
pub fn tick_virtual_cursor() {
    if !vcursor_env_active() || VC_INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let n = VC_TICK_DIV.fetch_add(1, Ordering::Relaxed);
    if n % 30 != 0 {
        return;
    }
    unsafe {
        if FN_ENUM_WINDOWS.load(Ordering::Relaxed) == 0 {
            FN_CALL_WNDPROC_W.store(user32_proc(b"CallWindowProcW\0"), Ordering::Release);
            FN_SET_WNDLONG_PTR_W.store(user32_proc(b"SetWindowLongPtrW\0"), Ordering::Release);
            FN_GET_WNDLONG_PTR_W.store(user32_proc(b"GetWindowLongPtrW\0"), Ordering::Release);
            FN_POST_MSG_W.store(user32_proc(b"PostMessageW\0"), Ordering::Release);
            FN_ENUM_WINDOWS.store(user32_proc(b"EnumWindows\0"), Ordering::Release);
            FN_IS_VISIBLE.store(user32_proc(b"IsWindowVisible\0"), Ordering::Release);
            FN_GET_WINDOW.store(user32_proc(b"GetWindow\0"), Ordering::Release);
        }
        let hwnd = find_game_main_hwnd();
        if hwnd == 0 {
            return;
        }
        let set_wp = FN_SET_WNDLONG_PTR_W.load(Ordering::Relaxed);
        let call_wp = FN_CALL_WNDPROC_W.load(Ordering::Relaxed);
        if set_wp == 0 || call_wp == 0 {
            return;
        }
        let set_fn: FnSetWindowLongPtrW = core::mem::transmute(set_wp);
        let prev = set_fn(hwnd as HWND, GWLP_WNDPROC, proxy_wnd_proc as FnWndProc as usize as isize);
        if prev == 0 {
            return;
        }
        VC_MAIN_HWND.store(hwnd, Ordering::Release);
        VC_ORIG_WNDPROC.store(prev as usize, Ordering::Release);
        let r1 = install_one_hook(
            b"GetCursorPos\0",
            detour_get_cursor_pos as *mut c_void,
            &TARGET_GET_CURSOR_POS,
            &ORIG_GET_CURSOR_POS,
        );
        let r2 = install_one_hook(
            b"GetForegroundWindow\0",
            detour_get_fg_window as *mut c_void,
            &TARGET_GET_FG_WINDOW,
            &ORIG_GET_FG_WINDOW,
        );
        let r3 = install_one_hook(
            b"GetActiveWindow\0",
            detour_get_active_window as *mut c_void,
            &TARGET_GET_ACTIVE_WINDOW,
            &ORIG_GET_ACTIVE_WINDOW,
        );
        let r4 = install_one_hook(
            b"GetFocus\0",
            detour_get_focus as *mut c_void,
            &TARGET_GET_FOCUS,
            &ORIG_GET_FOCUS,
        );
        VC_INSTALLED.store(true, Ordering::Release);
        logger::info(
            "VCURSOR_INSTALLED",
            &format!(
                "hwnd=0x{hwnd:x} orig_wp=0x{:x} cursor={} fg={} active={} focus={}",
                prev as usize,
                r1.is_ok(),
                r2.is_ok(),
                r3.is_ok(),
                r4.is_ok()
            ),
        );
    }
}

pub fn deactivate_virtual_cursor() {
    if VC_ACTIVE.swap(false, Ordering::SeqCst) {
        logger::info(
            "VCURSOR_STATS",
            &format!(
                "mouse_msgs={} focus_eaten={} last_x={} last_y={}",
                VC_MOUSE_MSGS.load(Ordering::Relaxed),
                VC_FOCUS_EATEN.load(Ordering::Relaxed),
                VC_X.load(Ordering::Relaxed),
                VC_Y.load(Ordering::Relaxed)
            ),
        );
    }
}

pub fn uninstall_virtual_cursor() {
    deactivate_virtual_cursor();
    if !VC_INSTALLED.swap(false, Ordering::SeqCst) {
        return;
    }
    unsafe {
        let hwnd = VC_MAIN_HWND.swap(0, Ordering::AcqRel);
        let orig_wp = VC_ORIG_WNDPROC.swap(0, Ordering::AcqRel);
        let get_wp = FN_GET_WNDLONG_PTR_W.load(Ordering::Relaxed);
        let set_wp = FN_SET_WNDLONG_PTR_W.load(Ordering::Relaxed);
        if hwnd != 0 && orig_wp != 0 && get_wp != 0 && set_wp != 0 {
            let get_fn: FnGetWindowLongPtrW = core::mem::transmute(get_wp);
            let set_fn: FnSetWindowLongPtrW = core::mem::transmute(set_wp);
            let cur = get_fn(hwnd as HWND, GWLP_WNDPROC) as usize;
            if cur == proxy_wnd_proc as FnWndProc as usize {
                let _ = set_fn(hwnd as HWND, GWLP_WNDPROC, orig_wp as isize);
            }
        }
        for (target_slot, orig_slot) in [
            (&TARGET_GET_CURSOR_POS, &ORIG_GET_CURSOR_POS),
            (&TARGET_GET_FG_WINDOW, &ORIG_GET_FG_WINDOW),
            (&TARGET_GET_ACTIVE_WINDOW, &ORIG_GET_ACTIVE_WINDOW),
            (&TARGET_GET_FOCUS, &ORIG_GET_FOCUS),
        ] {
            let target = target_slot.swap(0, Ordering::AcqRel);
            if target != 0 {
                let _ = lutt_ue5::remove_detour(target);
                orig_slot.store(0, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vcursor_inactive_by_default_and_strict_env_gate() {
        assert!(!is_strict_bg_env(None));
        assert!(!is_strict_bg_env(Some("")));
        assert!(!is_strict_bg_env(Some("0")));
        assert!(!is_strict_bg_env(Some("true")));
        assert!(is_strict_bg_env(Some("1")));
        assert!(!is_virtual_cursor_installed());
        assert!(!is_virtual_cursor_active());
        assert_eq!(TARGET_GET_CURSOR_POS.load(Ordering::Relaxed), 0);
        assert_eq!(TARGET_GET_FG_WINDOW.load(Ordering::Relaxed), 0);
        assert_eq!(TARGET_GET_ACTIVE_WINDOW.load(Ordering::Relaxed), 0);
        assert_eq!(TARGET_GET_FOCUS.load(Ordering::Relaxed), 0);
        assert_eq!(VC_ORIG_WNDPROC.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn lparam_decode_and_msg_classification() {
        let pos = ((720u32 as usize) << 16 | (1280u32 as usize)) as isize;
        assert_eq!(decode_lparam_xy(pos), (1280, 720));
        let neg = ((-12i16 as u16 as u32) << 16 | (-5i16 as u16 as u32)) as isize;
        assert_eq!(decode_lparam_xy(neg), (-5, -12));
        assert!(is_client_mouse_msg(WM_MOUSEMOVE));
        assert!(is_client_mouse_msg(WM_LBUTTONDOWN));
        assert!(is_client_mouse_msg(WM_LBUTTONUP));
        assert!(is_client_mouse_msg(WM_RBUTTONDOWN));
        assert!(is_client_mouse_msg(WM_RBUTTONUP));
        assert!(!is_client_mouse_msg(WM_MOUSEWHEEL));
        assert!(is_screen_mouse_msg(WM_MOUSEWHEEL));
    }

    #[test]
    fn focus_loss_filter_only_runs_when_active() {
        assert_eq!(focus_loss_action(WM_ACTIVATE, WA_INACTIVE, false), FocusLossAction::Forward);
        assert_eq!(focus_loss_action(WM_ACTIVATE, WA_INACTIVE, true), FocusLossAction::EatZero);
        assert_eq!(focus_loss_action(WM_ACTIVATE, WA_ACTIVE, true), FocusLossAction::Forward);
        assert_eq!(focus_loss_action(WM_ACTIVATEAPP, 0, true), FocusLossAction::EatZero);
        assert_eq!(focus_loss_action(WM_ACTIVATEAPP, 1, true), FocusLossAction::Forward);
        assert_eq!(focus_loss_action(WM_NCACTIVATE, 0, true), FocusLossAction::CoerceTrue);
        assert_eq!(focus_loss_action(WM_NCACTIVATE, 1, true), FocusLossAction::Forward);
        assert_eq!(focus_loss_action(WM_KILLFOCUS, 0, true), FocusLossAction::EatZero);
    }

    #[test]
    fn resolve_data_dir_prefers_test_save_root() {
        let root = PathBuf::from(r"C:\Temp\lutt_isolated");
        assert_eq!(
            resolve_data_dir(Some(&root)),
            PathBuf::from(r"C:\Temp\lutt_isolated\CommunityPatch")
        );
    }

    #[test]
    fn resolve_data_dir_uses_bridge_name() {
        let dir = resolve_data_dir(None);
        let s = dir.to_string_lossy();
        assert!(
            s.ends_with(r"LightUpTheTown\Saved\CommunityPatch") || s.contains("CommunityPatch"),
            "unexpected default data_dir: {s}"
        );
    }
}
