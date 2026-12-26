//! Shared Night-Sky UI primitives, pause coordinator, modal stack, and toasts.

use core::ffi::c_void;
use std::path::Path;
use std::sync::Mutex;

use lutt_ue5::{EngineGlobals, UObject};

pub mod modal_stack;
pub mod pause_coordinator;
pub mod registry;
pub mod toast;

/// Global test mutex serializing UI state tests within this crate.
pub static UI_TEST_MUTEX: Mutex<()> = Mutex::new(());

pub fn init(globals: &'static EngineGlobals, _data_dir: &Path) -> Result<(), String> {
    registry::ue_ui::clear_object_cache();
    let _ = globals;
    Ok(())
}

pub fn on_engine_tick(engine: *mut c_void, dt: f32, b_idle_mode: bool) {
    toast::on_engine_tick(dt);
    let _ = (engine, b_idle_mode);
}

pub fn on_process_event(obj: *mut c_void, func: *mut c_void, parms: *mut c_void) -> bool {
    let _ = (obj, func, parms);
    false
}

pub fn shutdown() {
    let _ = registry::drain_rooted_textures();
    modal_stack::clear_all();
    pause_coordinator::reset();
    toast::clear();
}

pub fn wake_main_menu_and_sync(_globals: &EngineGlobals, _force: bool) {}

pub unsafe fn invoke_hooked_button_click(
    _globals: &EngineGlobals,
    _btn: *mut UObject,
) -> Result<String, String> {
    Err("button click hook is not active".to_string())
}

/// Escape a UTF-8 string into a JSON string literal (including quotes).
pub fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}
