//! Host bridge seam decoupling `lutt-qol` from standalone or hosted editions.

use core::ffi::c_void;
use std::sync::OnceLock;

use lutt_qol_schema::config::{FlightMode, TimeOfDayPreset};
use lutt_ue5::EngineGlobals;

/// Identifies which DLL edition hosts `lutt-qol`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModEdition {
    CommunityPatch,
    Coop,
}

impl core::fmt::Debug for ModEdition {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::CommunityPatch => f.write_str("CommunityPatch"),
            Self::Coop => f.write_str("HostedSession"),
        }
    }
}

/// Decision returned by the host bridge for actions that may require authority or forwarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDecision {
    ApplyLocally,
    HandledExternally,
    Denied(&'static str),
}

/// Decoration mutation events routed through the host bridge.
#[derive(Debug, Clone, PartialEq)]
pub enum QolDecoOp {
    ChangeSelection { style_path: String },
    AdjustCableTension { guid: String, delta: f32 },
    RotateAbsolute { guid: String, pitch: f32, yaw: f32, roll: f32 },
    SetBulbColor { guid: String, r: f32, g: f32, b: f32 },
    SetBulbDensity { guid: String, density: f32 },
    Redo,
    DeleteTarget { guid: String },
    PasteBlueprint { name: String, item_count: usize },
    ClearZone,
}

/// Opt-in creative tool actions routed through the host bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QolCreativeAction {
    GrantCoins(i32),
    FillCheer,
    UnlockAllDecorations,
    UnlockAllOutfits,
    UnlockAllLocations,
    SetFreeShopping(bool),
    SetUnlimitedLights(bool),
    SetWalkSpeedPct(u16),
    SetJumpBoostPct(u16),
}

/// Trait implemented by the hosting `cdylib` and registered before core hooks install.
pub trait QolHostBridge: Send + Sync {
    fn edition(&self) -> ModEdition;
    fn mod_version(&self) -> &'static str;
    fn data_dir_name(&self) -> &'static str;
    fn log_file_name(&self) -> &'static str;

    fn is_network_session_active(&self) -> bool {
        false
    }

    fn is_session_authority(&self) -> bool {
        true
    }

    fn can_switch_solo_profiles(&self) -> bool {
        true
    }

    fn on_deco_mutation(&self, _op: &QolDecoOp) -> BridgeDecision {
        BridgeDecision::ApplyLocally
    }

    fn on_time_of_day_request(&self, _preset: TimeOfDayPreset) -> BridgeDecision {
        BridgeDecision::ApplyLocally
    }

    fn on_creative_action(&self, _action: QolCreativeAction) -> BridgeDecision {
        BridgeDecision::ApplyLocally
    }

    fn on_flight_mode_changed(&self, _mode: FlightMode) {}

    fn on_cutscene_skip_input(&self) -> BridgeDecision {
        BridgeDecision::ApplyLocally
    }

    /// Returns `true` when any host-owned pause buttons have finished mounting (or none exist).
    fn extra_pause_buttons_ready(&self, _pause_widget_ptr: usize) -> bool {
        true
    }

    fn on_extra_tick(&self, _globals: &EngineGlobals, _dt: f32) {}

    /// Returns `true` to short-circuit original `ProcessEvent` execution.
    fn on_extra_process_event(
        &self,
        _globals: &EngineGlobals,
        _obj: *mut c_void,
        _func: *mut c_void,
        _params: *mut c_void,
    ) -> bool {
        false
    }

    fn on_shutdown(&self) {}

    /// Optional host logger sink used when `lutt-qol`'s standalone logger is uninitialized.
    fn log_line(&self, _level: &str, _tag: &str, _msg: &str) {}
}

/// Default standalone host bridge for `LUTT Community Patch`.
pub struct StandalonePatchBridge;

impl QolHostBridge for StandalonePatchBridge {
    fn edition(&self) -> ModEdition {
        ModEdition::CommunityPatch
    }

    fn mod_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn data_dir_name(&self) -> &'static str {
        "CommunityPatch"
    }

    fn log_file_name(&self) -> &'static str {
        "lutt_patch.log"
    }
}

static DEFAULT_BRIDGE: StandalonePatchBridge = StandalonePatchBridge;
static HOST_BRIDGE: OnceLock<&'static dyn QolHostBridge> = OnceLock::new();

/// Register the hosting edition bridge. Subsequent calls leave the first registration intact.
pub fn register_host_bridge(bridge: &'static dyn QolHostBridge) -> bool {
    HOST_BRIDGE.set(bridge).is_ok()
}

/// Access the active host bridge, falling back to `StandalonePatchBridge` if unregistered.
pub fn host_bridge() -> &'static dyn QolHostBridge {
    HOST_BRIDGE.get().copied().unwrap_or(&DEFAULT_BRIDGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bridge_is_standalone_patch() {
        let b = host_bridge();
        assert_eq!(b.edition(), ModEdition::CommunityPatch);
        assert_eq!(b.data_dir_name(), "CommunityPatch");
        assert_eq!(b.log_file_name(), "lutt_patch.log");
        assert!(!b.is_network_session_active());
        assert!(b.is_session_authority());
        assert!(b.can_switch_solo_profiles());
        assert_eq!(b.on_time_of_day_request(TimeOfDayPreset::Day), BridgeDecision::ApplyLocally);
        assert_eq!(b.on_creative_action(QolCreativeAction::FillCheer), BridgeDecision::ApplyLocally);
        assert_eq!(b.on_cutscene_skip_input(), BridgeDecision::ApplyLocally);
        assert!(b.extra_pause_buttons_ready(0));
    }
}
