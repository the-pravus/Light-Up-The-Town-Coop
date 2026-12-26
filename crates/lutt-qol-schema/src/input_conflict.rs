//! Context-aware Enhanced Input conflict solver across all 4 LUTT `UInputMappingContext`s,
//! multi-context auto-linking, anti-softlock guard, and 4-way Look Invert negate table.

use crate::config::LookConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// All 4 binary-verified `UInputMappingContext` assets in *Light Up The Town*.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ImcContext {
    HolidayDefault,
    PhotoMode,
    UserInterface,
    DecorationUserAdjustment,
}

impl ImcContext {
    pub const fn asset_name(self) -> &'static str {
        match self {
            Self::HolidayDefault => "IMC_HolidayDefault",
            Self::PhotoMode => "IMC_PhotoMode",
            Self::UserInterface => "IMC_UserInterface",
            Self::DecorationUserAdjustment => "IMC_DecorationUserAdjustment",
        }
    }
}

/// Binding device family (`KB+M` vs `Gamepad`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DeviceSlot {
    Kbm,
    Gamepad,
}

/// Unique keybind target identified by `(IMC, ActionName, SlotId, Device)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ActionSlot {
    pub imc: ImcContext,
    pub action: String,
    pub slot_id: String,
    pub device: DeviceSlot,
}

impl ActionSlot {
    pub fn new(imc: ImcContext, action: &str, slot_id: &str, device: DeviceSlot) -> Self {
        Self {
            imc,
            action: action.to_string(),
            slot_id: slot_id.to_string(),
            device,
        }
    }
}

/// Result of checking a prospective key assignment before applying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindCheck {
    Clean,
    /// Intentionally shared vanilla pair (for example `IA_Interact` + `IA_CloseDecPanel`).
    SoftSharedPair(Vec<ActionSlot>),
    /// Real conflict in the same context group; offers Swap or Cancel.
    Conflict(Vec<ActionSlot>),
    /// Would leave `IA_UI_Confirm` unbound, or both `IA_Pause` and `IA_UI_Cancel` unbound.
    AntiSoftlockBlocked,
}

/// Core actions duplicated across `IMC_HolidayDefault` and `IMC_PhotoMode` that stay auto-linked.
pub const AUTO_LINKED_GAMEPLAY_PHOTO_ACTIONS: &[&str] = &[
    "IA_Move_H",
    "IA_Jump_H",
    "IA_Run",
    "IA_Pause",
    "IA_TogglePhotoMode",
    "IA_ToggleAimMode",
    "IA_OpenHelpMenu",
    "IA_TabForward",
    "IA_TabBackward",
];

/// Vanilla contextual pairs that intentionally share a button in `IMC_HolidayDefault`.
pub const ALLOW_SHARED_PAIRS: &[(&str, &str)] = &[
    ("IA_Interact", "IA_CloseDecPanel"),
    ("IA_OpenMap", "IA_OpenHelpMenu"),
];

fn is_allowed_shared_pair(a: &str, b: &str) -> bool {
    ALLOW_SHARED_PAIRS
        .iter()
        .any(|&(x, y)| (a == x && b == y) || (a == y && b == x))
}

/// `UInputModifierNegate` booleans (`bX +0x28`, `bY +0x29`, `bZ +0x2A`) for `IA_Cursor`.
///
/// Vanilla `IMC_HolidayDefault[08]` and `IMC_PhotoMode[05]` ship `Gamepad_Right2D` with
/// `bX=false, bY=true, bZ=false`, so `gamepad_b_y` is `!cfg.controller_invert_y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LookNegatePlan {
    pub mouse_b_x: bool,
    pub mouse_b_y: bool,
    pub mouse_needs_negate_modifier: bool,
    pub gamepad_b_x: bool,
    pub gamepad_b_y: bool,
    pub invert_25d_stick_cursor: bool,
}

pub fn resolve_look_invert_negate(cfg: &LookConfig) -> LookNegatePlan {
    LookNegatePlan {
        mouse_b_x: cfg.mouse_invert_x,
        mouse_b_y: cfg.mouse_invert_y,
        mouse_needs_negate_modifier: cfg.mouse_invert_x || cfg.mouse_invert_y,
        gamepad_b_x: cfg.controller_invert_x,
        gamepad_b_y: !cfg.controller_invert_y,
        invert_25d_stick_cursor: cfg.invert_25d_stick_cursor,
    }
}

/// Stateful binding table and conflict resolver seeded with stock bindings.
#[derive(Debug, Clone)]
pub struct InputConflictSolver {
    bindings: BTreeMap<ActionSlot, Option<String>>,
}

impl Default for InputConflictSolver {
    fn default() -> Self {
        Self::with_stock_defaults()
    }
}

impl InputConflictSolver {
    pub fn with_stock_defaults() -> Self {
        Self {
            bindings: crate::input_conflict_defaults::seed_stock_defaults(),
        }
    }

    pub fn get(&self, slot: &ActionSlot) -> Option<&str> {
        self.bindings.get(slot).and_then(|o| o.as_deref())
    }

    pub fn check_bind(&self, target: &ActionSlot, new_key: Option<&str>) -> BindCheck {
        let Some(key) = new_key else {
            if self.would_softlock_unbind(target) {
                return BindCheck::AntiSoftlockBlocked;
            }
            return BindCheck::Clean;
        };

        let mut hard = Vec::new();
        let mut soft = Vec::new();
        for (slot, bound) in &self.bindings {
            if slot == target || slot.imc != target.imc || slot.device != target.device {
                continue;
            }
            if bound.as_deref() == Some(key) {
                if slot.imc == ImcContext::HolidayDefault
                    && is_allowed_shared_pair(&target.action, &slot.action)
                {
                    soft.push(slot.clone());
                } else {
                    hard.push(slot.clone());
                }
            }
        }
        if !hard.is_empty() {
            BindCheck::Conflict(hard)
        } else if !soft.is_empty() {
            BindCheck::SoftSharedPair(soft)
        } else {
            BindCheck::Clean
        }
    }

    pub fn apply_bind(
        &mut self,
        target: &ActionSlot,
        new_key: Option<&str>,
        swap_conflicts: bool,
    ) -> Result<Vec<ActionSlot>, BindCheck> {
        let check = self.check_bind(target, new_key);
        let swapped = match check {
            BindCheck::AntiSoftlockBlocked => return Err(BindCheck::AntiSoftlockBlocked),
            BindCheck::Conflict(ref others) if !swap_conflicts => {
                return Err(BindCheck::Conflict(others.clone()));
            }
            BindCheck::Conflict(others) => others,
            BindCheck::Clean | BindCheck::SoftSharedPair(_) => Vec::new(),
        };

        let old_key = self.bindings.get(target).cloned().flatten();
        if swap_conflicts {
            if old_key.is_none()
                && swapped
                    .iter()
                    .any(|conflict_slot| self.would_softlock_unbind(conflict_slot))
            {
                return Err(BindCheck::AntiSoftlockBlocked);
            }
            for conflict_slot in &swapped {
                self.set_with_linked(conflict_slot, old_key.clone());
            }
        }
        self.set_with_linked(target, new_key.map(str::to_string));
        Ok(swapped)
    }

    fn set_with_linked(&mut self, slot: &ActionSlot, key: Option<String>) {
        self.bindings.insert(slot.clone(), key.clone());
        if AUTO_LINKED_GAMEPLAY_PHOTO_ACTIONS.contains(&slot.action.as_str()) {
            let sibling_imc = match slot.imc {
                ImcContext::HolidayDefault => Some(ImcContext::PhotoMode),
                ImcContext::PhotoMode => Some(ImcContext::HolidayDefault),
                _ => None,
            };
            if let Some(imc) = sibling_imc {
                let mut twin = slot.clone();
                twin.imc = imc;
                if self.bindings.contains_key(&twin) {
                    self.bindings.insert(twin, key);
                }
            }
        }
    }

    fn would_softlock_unbind(&self, target: &ActionSlot) -> bool {
        if target.action == "IA_UI_Confirm" {
            let other_confirm_bound = self.bindings.iter().any(|(slot, bound)| {
                slot != target
                    && slot.device == target.device
                    && slot.action == "IA_UI_Confirm"
                    && bound.is_some()
            });
            return !other_confirm_bound;
        }
        let is_escape_action = target.action == "IA_Pause" || target.action == "IA_UI_Cancel";
        if !is_escape_action {
            return false;
        }
        let other_bound = self.bindings.iter().any(|(slot, bound)| {
            slot != target
                && slot.device == target.device
                && (slot.action == "IA_Pause" || slot.action == "IA_UI_Cancel")
                && !(slot.action == target.action
                    && AUTO_LINKED_GAMEPLAY_PHOTO_ACTIONS.contains(&target.action.as_str()))
                && bound.is_some()
        });
        !other_bound
    }
}
