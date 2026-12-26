//! `QolHostBridge` implementation binding `lutt-qol` into the LUTT-Coop runtime.

use std::fs;
use std::path::Path;

use lutt_protocol::messages::{CheatAction, TimeOfDayPreset};
use lutt_protocol::{clamp_cheat_coins, clamp_jump_boost_pct, clamp_move_speed_pct};
use lutt_qol::bridge::{
    register_host_bridge, BridgeDecision, ModEdition, QolCreativeAction, QolDecoOp, QolHostBridge,
};
use lutt_qol_schema::config::{FlightMode as QolFlightMode, TimeOfDayPreset as QolTimeOfDayPreset};

use crate::logger;
use crate::sync;
use crate::ui;

/// Files imported once from `CommunityPatch\` to `CoopMod\` when absent at destination.
pub const IMPORTABLE_CONFIG_FILES: [&str; 4] = [
    "qol.toml",
    "creative.toml",
    "controls.toml",
    "deco_meta.json",
];

/// Host bridge implementation for LUTT-Coop v1.2.0.
pub struct CoopHostBridge;

static COOP_BRIDGE: CoopHostBridge = CoopHostBridge;

/// Register `CoopHostBridge` as the active `lutt-qol` host bridge.
pub fn register() -> bool {
    register_host_bridge(&COOP_BRIDGE)
}

/// Copy user QoL configs from `CommunityPatch` into `CoopMod` only when the destination
/// file does not already exist. Never overwrites `CoopMod` files or deletes `CommunityPatch`.
pub fn import_community_patch_configs_if_absent(
    community_patch_dir: &Path,
    coop_mod_dir: &Path,
) -> Vec<String> {
    let mut imported = Vec::new();
    if !community_patch_dir.is_dir() {
        return imported;
    }
    if fs::create_dir_all(coop_mod_dir).is_err() {
        return imported;
    }
    for name in IMPORTABLE_CONFIG_FILES {
        let src = community_patch_dir.join(name);
        let dst = coop_mod_dir.join(name);
        if !src.is_file() || dst.exists() {
            continue;
        }
        if let Ok(bytes) = fs::read(&src) {
            if fs::write(&dst, bytes).is_ok() {
                imported.push(name.to_string());
            }
        }
    }
    imported
}

/// Maps a `QolCreativeAction` into the corresponding Co-op `CheatAction` with safe clamping.
pub fn map_creative_action(action: QolCreativeAction) -> CheatAction {
    match action {
        QolCreativeAction::GrantCoins(amount) => CheatAction::GrantCoins {
            amount: clamp_cheat_coins(amount.max(0) as u32),
        },
        QolCreativeAction::FillCheer => CheatAction::FillCurrentZoneCheer,
        QolCreativeAction::UnlockAllDecorations => CheatAction::UnlockAllDecorations,
        QolCreativeAction::UnlockAllOutfits => CheatAction::UnlockAllOutfits,
        QolCreativeAction::UnlockAllLocations => CheatAction::UnlockAllLocations,
        QolCreativeAction::SetFreeShopping(enabled) => CheatAction::SetFreeShopping { enabled },
        QolCreativeAction::SetUnlimitedLights(enabled) => {
            CheatAction::SetUnlimitedLights { enabled }
        }
        QolCreativeAction::SetWalkSpeedPct(pct) => CheatAction::SetMoveSpeedMultiplier {
            scale_pct: clamp_move_speed_pct(pct),
        },
        QolCreativeAction::SetJumpBoostPct(pct) => {
            CheatAction::SetJumpBoostPct(clamp_jump_boost_pct(pct))
        }
    }
}

impl QolHostBridge for CoopHostBridge {
    fn edition(&self) -> ModEdition {
        ModEdition::Coop
    }

    fn mod_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn data_dir_name(&self) -> &'static str {
        "CoopMod"
    }

    fn log_file_name(&self) -> &'static str {
        "lutt_coop.log"
    }

    fn is_network_session_active(&self) -> bool {
        sync::is_in_session_fast()
    }

    fn is_session_authority(&self) -> bool {
        sync::is_host_or_mod_fast()
    }

    fn can_switch_solo_profiles(&self) -> bool {
        !sync::is_in_session_fast()
    }

    fn on_deco_mutation(&self, op: &QolDecoOp) -> BridgeDecision {
        if !sync::is_in_session_fast() {
            return BridgeDecision::ApplyLocally;
        }
        match op {
            QolDecoOp::ChangeSelection { .. } => BridgeDecision::ApplyLocally,
            QolDecoOp::PasteBlueprint { .. } | QolDecoOp::ClearZone => {
                if !self.is_session_authority() {
                    return BridgeDecision::Denied("Host or Moderator required");
                }
                if let Err(err) = sync::submit_qol_deco_op(op) {
                    logger::warn("COOP_BRIDGE", &format!("deco_op failed op={op:?} err={err}"));
                    return BridgeDecision::Denied("Co-op decoration sync failed");
                }
                BridgeDecision::HandledExternally
            }
            QolDecoOp::AdjustCableTension { .. }
            | QolDecoOp::RotateAbsolute { .. }
            | QolDecoOp::SetBulbColor { .. }
            | QolDecoOp::SetBulbDensity { .. }
            | QolDecoOp::DeleteTarget { .. }
            | QolDecoOp::Redo => {
                if let Err(err) = sync::submit_qol_deco_op(op) {
                    logger::warn("COOP_BRIDGE", &format!("deco_op failed op={op:?} err={err}"));
                    return BridgeDecision::Denied("Co-op decoration sync failed");
                }
                BridgeDecision::HandledExternally
            }
        }
    }

    fn on_time_of_day_request(&self, preset: QolTimeOfDayPreset) -> BridgeDecision {
        if !sync::is_in_session_fast() {
            return BridgeDecision::ApplyLocally;
        }
        if !self.is_session_authority() {
            return BridgeDecision::Denied("Host or Moderator required");
        }
        let wire_preset: TimeOfDayPreset = preset.into();
        if let Err(err) = ui::rpc_sandbox_action(CheatAction::SetTimeOfDay(wire_preset)) {
            logger::warn("COOP_BRIDGE", &format!("tod_sync failed: {err}"));
        }
        BridgeDecision::HandledExternally
    }

    fn on_creative_action(&self, action: QolCreativeAction) -> BridgeDecision {
        if !sync::is_in_session_fast() {
            return BridgeDecision::ApplyLocally;
        }
        if !self.is_session_authority() {
            return BridgeDecision::Denied("Host or Moderator required");
        }
        let cheat = map_creative_action(action);
        if let Err(err) = ui::rpc_sandbox_action(cheat) {
            logger::warn("COOP_BRIDGE", &format!("creative_sync failed: {err}"));
        }
        BridgeDecision::HandledExternally
    }

    fn on_flight_mode_changed(&self, mode: QolFlightMode) {
        if sync::is_in_session_fast() {
            let _ = ui::rpc_set_flight_mode(mode.into());
        }
    }

    fn on_cutscene_skip_input(&self) -> BridgeDecision {
        if !sync::is_in_session_fast() {
            return BridgeDecision::ApplyLocally;
        }
        if let Err(err) =
            ui::rpc_cutscene_vote_action("vote", None, None, Some(true), None, None, None)
        {
            logger::warn("COOP_BRIDGE", &format!("cutscene_vote failed: {err}"));
        }
        BridgeDecision::HandledExternally
    }

    fn extra_pause_buttons_ready(&self, pause_widget_ptr: usize) -> bool {
        ui::pause_config::is_pause_menu_multiplayer_injected_ptr(pause_widget_ptr)
    }

    fn log_line(&self, level: &str, tag: &str, msg: &str) {
        logger::write_line(level, tag, msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_creative_actions_with_clamping() {
        assert_eq!(
            map_creative_action(QolCreativeAction::GrantCoins(-5)),
            CheatAction::GrantCoins { amount: 0 }
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::GrantCoins(99_999)),
            CheatAction::GrantCoins { amount: 10_000 }
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::FillCheer),
            CheatAction::FillCurrentZoneCheer
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::UnlockAllDecorations),
            CheatAction::UnlockAllDecorations
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::UnlockAllOutfits),
            CheatAction::UnlockAllOutfits
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::UnlockAllLocations),
            CheatAction::UnlockAllLocations
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::SetFreeShopping(true)),
            CheatAction::SetFreeShopping { enabled: true }
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::SetUnlimitedLights(false)),
            CheatAction::SetUnlimitedLights { enabled: false }
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::SetWalkSpeedPct(999)),
            CheatAction::SetMoveSpeedMultiplier { scale_pct: 200 }
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::SetJumpBoostPct(50)),
            CheatAction::SetJumpBoostPct(100)
        );
        assert_eq!(
            map_creative_action(QolCreativeAction::SetJumpBoostPct(250)),
            CheatAction::SetJumpBoostPct(150)
        );
    }

    #[test]
    fn one_time_import_preserves_existing_coop_configs_and_source() {
        let base = std::env::temp_dir().join(format!(
            "lutt_coop_cfg_import_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let cp = base.join("CommunityPatch");
        let cm = base.join("CoopMod");
        fs::create_dir_all(&cp).unwrap();
        fs::create_dir_all(&cm).unwrap();

        fs::write(cp.join("qol.toml"), b"from_cp_qol").unwrap();
        fs::write(cp.join("creative.toml"), b"from_cp_creative").unwrap();
        fs::write(cp.join("controls.toml"), b"from_cp_controls").unwrap();
        fs::write(cp.join("deco_meta.json"), b"{\"favs\":[\"a\"]}").unwrap();
        fs::write(cm.join("qol.toml"), b"existing_coop_qol").unwrap();

        let imported = import_community_patch_configs_if_absent(&cp, &cm);
        assert_eq!(
            imported,
            vec!["creative.toml", "controls.toml", "deco_meta.json"]
        );
        assert_eq!(fs::read(cm.join("qol.toml")).unwrap(), b"existing_coop_qol");
        assert_eq!(fs::read(cm.join("creative.toml")).unwrap(), b"from_cp_creative");
        assert_eq!(fs::read(cp.join("qol.toml")).unwrap(), b"from_cp_qol");
        assert_eq!(fs::read(cp.join("creative.toml")).unwrap(), b"from_cp_creative");

        let imported_again = import_community_patch_configs_if_absent(&cp, &cm);
        assert!(imported_again.is_empty());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn bridge_identity_matches_coop_v120_contract() {
        let b = CoopHostBridge;
        assert_eq!(b.edition(), ModEdition::Coop);
        assert_eq!(b.mod_version(), "1.2.0");
        assert_eq!(b.data_dir_name(), "CoopMod");
        assert_eq!(b.log_file_name(), "lutt_coop.log");
    }

    #[test]
    fn modal_and_remapper_copy_never_leaks_standalone_in_coop_edition() {
        let b = CoopHostBridge;
        let coop_sub = lutt_qol::ui_qol::ue_mount::modal_subtitle_for_edition(b.edition());
        let coop_footer = lutt_qol::ui_qol::ue_mount::modal_footer_hint_for_dir(b.data_dir_name());
        let coop_remap_hint =
            lutt_qol::input::remap_ui::controls_footer_hint_for_dir(b.data_dir_name());
        for s in [coop_sub, coop_footer.as_str(), coop_remap_hint.as_str()] {
            assert!(!s.contains("Standalone"), "leaked Standalone in: {s}");
            assert!(
                !s.contains("CommunityPatch/"),
                "leaked CommunityPatch/ in: {s}"
            );
        }
        assert!(coop_footer.contains("CoopMod/qol.toml"));
        assert!(coop_remap_hint.contains("CoopMod/controls.toml"));

        let solo_sub =
            lutt_qol::ui_qol::ue_mount::modal_subtitle_for_edition(ModEdition::CommunityPatch);
        let solo_footer =
            lutt_qol::ui_qol::ue_mount::modal_footer_hint_for_dir("CommunityPatch");
        let solo_remap_hint =
            lutt_qol::input::remap_ui::controls_footer_hint_for_dir("CommunityPatch");
        assert!(solo_sub.starts_with("Standalone "));
        assert!(solo_footer.contains("CommunityPatch/qol.toml"));
        assert!(solo_remap_hint.contains("CommunityPatch/controls.toml"));
    }
}
