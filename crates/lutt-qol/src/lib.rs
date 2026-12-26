//! Shared runtime, save routing, Night-Sky UI primitives, input remapping,
//! and subsystem hooks for Light Up The Town.

pub mod bridge;
pub mod catalog;
pub mod config_store;
pub mod input;
pub mod runtime;
pub mod save_router;
pub mod ui_core;
pub mod world_state;

// Feature subsystem modules populated in the next implementation stage.
pub mod audio_mixer;
pub mod bugfixes;
pub mod camera_photo;
pub mod creative_tools;
pub mod cutscene_skip;
pub mod deco_qol;
pub mod flight;
pub mod graphics;
pub mod hud_reticle;
pub mod saves;
pub mod time_of_day;
pub mod ui_qol;

pub use bridge::{
    host_bridge, register_host_bridge, BridgeDecision, ModEdition, QolCreativeAction, QolDecoOp,
    QolHostBridge, StandalonePatchBridge,
};
