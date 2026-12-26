//! Modal stack ownership and topmost-only dismiss helpers.

use std::sync::{Mutex, OnceLock};

/// Logical modal overlays rendered above the native game viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModalId {
    CommunityPatch,
    ControlsRemap,
    DecoPicker,
    ConfirmDialog,
    External(u32),
}

static MODAL_STACK: OnceLock<Mutex<Vec<ModalId>>> = OnceLock::new();

fn stack_lock() -> &'static Mutex<Vec<ModalId>> {
    MODAL_STACK.get_or_init(|| Mutex::new(Vec::new()))
}

/// Push `id` to the top of the modal stack (moving it up if already present).
pub fn push_modal(id: ModalId) {
    if let Ok(mut st) = stack_lock().lock() {
        st.retain(|&m| m != id);
        st.push(id);
    }
}

/// Remove `id` from anywhere in the stack. Returns `true` if it was present.
pub fn remove_modal(id: ModalId) -> bool {
    if let Ok(mut st) = stack_lock().lock() {
        let before = st.len();
        st.retain(|&m| m != id);
        return st.len() < before;
    }
    false
}

/// Peek the currently active topmost modal.
pub fn top_modal() -> Option<ModalId> {
    stack_lock().lock().ok().and_then(|st| st.last().copied())
}

/// Returns `true` when `id` is currently the topmost overlay.
pub fn is_topmost(id: ModalId) -> bool {
    top_modal() == Some(id)
}

/// Pop and return the topmost modal for rising-edge Escape / Gamepad-B handling.
pub fn pop_top_modal() -> Option<ModalId> {
    stack_lock().lock().ok().and_then(|mut st| st.pop())
}

/// Returns `true` if at least one modal overlay is open.
pub fn has_any_modal() -> bool {
    stack_lock().lock().map(|st| !st.is_empty()).unwrap_or(false)
}

/// Clear all tracked modals (used during world unload or shutdown).
pub fn clear_all() {
    if let Ok(mut st) = stack_lock().lock() {
        st.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topmost_only_dismiss_order() {
        clear_all();
        push_modal(ModalId::CommunityPatch);
        push_modal(ModalId::ControlsRemap);
        push_modal(ModalId::ConfirmDialog);
        assert!(is_topmost(ModalId::ConfirmDialog));
        assert!(!is_topmost(ModalId::ControlsRemap));
        assert_eq!(pop_top_modal(), Some(ModalId::ConfirmDialog));
        assert_eq!(pop_top_modal(), Some(ModalId::ControlsRemap));
        assert_eq!(pop_top_modal(), Some(ModalId::CommunityPatch));
        assert_eq!(pop_top_modal(), None);
        assert!(!has_any_modal());
    }
}
