//! Low-level runtime services shared by all `lutt-qol` subsystems.

pub mod bg_playtest;
pub mod boot_core;
pub mod logger;
pub mod tick_perf;
pub mod win32;
pub mod zip_backup;

pub use bg_playtest::{apply_unfocused_keepalive, config as bg_config, init_config as init_bg_config, resolve_data_dir, BgPlaytestConfig};
pub use boot_core::{
    current_globals, init_runtime, is_shutting_down, mod_version, request_shutdown, runtime_status_snapshot,
    BootConfig, RuntimeStatus,
};
pub use tick_perf::{
    compute_percentile_sorted, record_tick_delta, record_tick_perf_sample, reset_tick_perf,
    sanitize_dt, snapshot_tick_perf, TickPerfSnapshot, TICK_PERF_RING_CAP,
};
pub use zip_backup::{crc32, dos_time_date, ZipStoreWriter};
