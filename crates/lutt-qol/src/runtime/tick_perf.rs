//! Delta-time sanitization and bounded ring-buffer frame-time telemetry.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use serde::Serialize;

use crate::runtime::win32;

pub const TICK_PERF_RING_CAP: usize = 4096;

static TICK_PERF: OnceLock<Mutex<TickPerfTracker>> = OnceLock::new();

/// Clamp non-finite or excessive frame deltas to a safe range.
pub fn sanitize_dt(dt: f32) -> f32 {
    if dt.is_finite() && dt > 0.0 {
        dt.min(0.25)
    } else {
        1.0 / 60.0
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TickPerfSnapshot {
    pub sample_count: u64,
    pub ring_len: usize,
    pub window_secs: f64,
    pub avg_fps: f64,
    pub wall_fps: f64,
    pub tick_ms_avg: f64,
    pub tick_ms_min: f64,
    pub tick_ms_p50: f64,
    pub tick_ms_p95: f64,
    pub tick_ms_p99: f64,
    pub tick_ms_max: f64,
    pub mod_tick_ms_avg: f64,
    pub mod_tick_ms_p50: f64,
    pub mod_tick_ms_p95: f64,
    pub mod_tick_ms_p99: f64,
    pub mod_tick_ms_max: f64,
    pub hitches_over_16_7ms: u64,
    pub hitches_over_33_3ms: u64,
    pub hitches_over_50ms: u64,
    pub hitches_over_100ms: u64,
    pub working_set_bytes: u64,
    pub working_set_mb: f64,
    pub tick_calls: u64,
    pub cb_ticks: u64,
}

struct TickPerfTracker {
    frame_ring: Vec<f32>,
    mod_ring: Vec<f32>,
    write_idx: usize,
    ring_len: usize,
    sample_count: u64,
    sum_frame_ms: f64,
    min_frame_ms: f64,
    max_frame_ms: f64,
    sum_mod_ms: f64,
    max_mod_ms: f64,
    hitches_over_16_7ms: u64,
    hitches_over_33_3ms: u64,
    hitches_over_50ms: u64,
    hitches_over_100ms: u64,
    window_start: Instant,
    last_tick: Option<Instant>,
}

impl TickPerfTracker {
    fn new() -> Self {
        Self {
            frame_ring: vec![0.0; TICK_PERF_RING_CAP],
            mod_ring: vec![0.0; TICK_PERF_RING_CAP],
            write_idx: 0,
            ring_len: 0,
            sample_count: 0,
            sum_frame_ms: 0.0,
            min_frame_ms: f64::INFINITY,
            max_frame_ms: 0.0,
            sum_mod_ms: 0.0,
            max_mod_ms: 0.0,
            hitches_over_16_7ms: 0,
            hitches_over_33_3ms: 0,
            hitches_over_50ms: 0,
            hitches_over_100ms: 0,
            window_start: Instant::now(),
            last_tick: None,
        }
    }

    fn reset(&mut self) {
        self.write_idx = 0;
        self.ring_len = 0;
        self.sample_count = 0;
        self.sum_frame_ms = 0.0;
        self.min_frame_ms = f64::INFINITY;
        self.max_frame_ms = 0.0;
        self.sum_mod_ms = 0.0;
        self.max_mod_ms = 0.0;
        self.hitches_over_16_7ms = 0;
        self.hitches_over_33_3ms = 0;
        self.hitches_over_50ms = 0;
        self.hitches_over_100ms = 0;
        self.window_start = Instant::now();
        self.last_tick = None;
    }

    fn push_sample(&mut self, frame_ms: f32, mod_ms: f32) {
        if !frame_ms.is_finite() || frame_ms < 0.0 {
            return;
        }
        let mod_clean = if mod_ms.is_finite() && mod_ms >= 0.0 { mod_ms } else { 0.0 };
        self.frame_ring[self.write_idx] = frame_ms;
        self.mod_ring[self.write_idx] = mod_clean;
        self.write_idx = (self.write_idx + 1) % TICK_PERF_RING_CAP;
        if self.ring_len < TICK_PERF_RING_CAP {
            self.ring_len += 1;
        }
        let f64_frame = frame_ms as f64;
        let f64_mod = mod_clean as f64;
        self.sample_count = self.sample_count.saturating_add(1);
        self.sum_frame_ms += f64_frame;
        self.min_frame_ms = self.min_frame_ms.min(f64_frame);
        self.max_frame_ms = self.max_frame_ms.max(f64_frame);
        self.sum_mod_ms += f64_mod;
        self.max_mod_ms = self.max_mod_ms.max(f64_mod);
        if f64_frame > 16.7 { self.hitches_over_16_7ms = self.hitches_over_16_7ms.saturating_add(1); }
        if f64_frame > 33.3 { self.hitches_over_33_3ms = self.hitches_over_33_3ms.saturating_add(1); }
        if f64_frame > 50.0 { self.hitches_over_50ms = self.hitches_over_50ms.saturating_add(1); }
        if f64_frame > 100.0 { self.hitches_over_100ms = self.hitches_over_100ms.saturating_add(1); }
    }

    fn snapshot(&self, tick_calls: u64, cb_ticks: u64) -> TickPerfSnapshot {
        let mut frames = self.frame_ring[..self.ring_len].to_vec();
        let mut mods = self.mod_ring[..self.ring_len].to_vec();
        frames.sort_by(|a, b| a.total_cmp(b));
        mods.sort_by(|a, b| a.total_cmp(b));

        let window_secs = self.window_start.elapsed().as_secs_f64().max(0.0);
        let tick_ms_avg = if self.sample_count > 0 { self.sum_frame_ms / (self.sample_count as f64) } else { 0.0 };
        let mod_tick_ms_avg = if self.sample_count > 0 { self.sum_mod_ms / (self.sample_count as f64) } else { 0.0 };
        let avg_fps = if tick_ms_avg > 1e-6 { 1000.0 / tick_ms_avg } else { 0.0 };
        let wall_fps = if window_secs > 1e-6 && self.sample_count > 0 { (self.sample_count as f64) / window_secs } else { 0.0 };
        let working_set_bytes = win32::current_working_set_bytes();

        TickPerfSnapshot {
            sample_count: self.sample_count,
            ring_len: self.ring_len,
            window_secs,
            avg_fps,
            wall_fps,
            tick_ms_avg,
            tick_ms_min: if self.min_frame_ms.is_finite() { self.min_frame_ms } else { 0.0 },
            tick_ms_p50: compute_percentile_sorted(&frames, 50.0),
            tick_ms_p95: compute_percentile_sorted(&frames, 95.0),
            tick_ms_p99: compute_percentile_sorted(&frames, 99.0),
            tick_ms_max: self.max_frame_ms,
            mod_tick_ms_avg,
            mod_tick_ms_p50: compute_percentile_sorted(&mods, 50.0),
            mod_tick_ms_p95: compute_percentile_sorted(&mods, 95.0),
            mod_tick_ms_p99: compute_percentile_sorted(&mods, 99.0),
            mod_tick_ms_max: self.max_mod_ms,
            hitches_over_16_7ms: self.hitches_over_16_7ms,
            hitches_over_33_3ms: self.hitches_over_33_3ms,
            hitches_over_50ms: self.hitches_over_50ms,
            hitches_over_100ms: self.hitches_over_100ms,
            working_set_bytes,
            working_set_mb: (working_set_bytes as f64) / (1024.0 * 1024.0),
            tick_calls,
            cb_ticks,
        }
    }
}

fn tick_perf_lock() -> &'static Mutex<TickPerfTracker> {
    TICK_PERF.get_or_init(|| Mutex::new(TickPerfTracker::new()))
}

pub fn compute_percentile_sorted(sorted: &[f32], pct: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let p = if pct.is_finite() { pct.clamp(0.0, 100.0) / 100.0 } else { 0.0 };
    let rank = ((sorted.len() as f64) * p).ceil().max(1.0) as usize;
    let val = sorted[rank.saturating_sub(1).min(sorted.len() - 1)] as f64;
    if val.is_finite() { val } else { 0.0 }
}

pub fn record_tick_perf_sample(frame_ms: f32, mod_ms: f32) {
    if let Ok(mut tr) = tick_perf_lock().lock() {
        tr.push_sample(frame_ms, mod_ms);
    }
}

pub fn record_tick_delta(mod_ms: f32) {
    let now = Instant::now();
    if let Ok(mut tr) = tick_perf_lock().lock() {
        if let Some(prev) = tr.last_tick {
            let frame_ms = now.saturating_duration_since(prev).as_secs_f32() * 1000.0;
            tr.push_sample(frame_ms, mod_ms);
        }
        tr.last_tick = Some(now);
    }
}

pub fn snapshot_tick_perf(tick_calls: u64, cb_ticks: u64) -> TickPerfSnapshot {
    tick_perf_lock()
        .lock()
        .map(|tr| tr.snapshot(tick_calls, cb_ticks))
        .unwrap_or_else(|_| TickPerfTracker::new().snapshot(tick_calls, cb_ticks))
}

pub fn reset_tick_perf() {
    if let Ok(mut tr) = tick_perf_lock().lock() {
        tr.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_dt_and_percentiles() {
        assert_eq!(sanitize_dt(0.016), 0.016);
        assert_eq!(sanitize_dt(2.0), 0.25);
        assert!((sanitize_dt(f32::NAN) - 1.0 / 60.0).abs() < 1e-6);
        assert!((sanitize_dt(-0.5) - 1.0 / 60.0).abs() < 1e-6);
        let data = [10.0, 20.0, 30.0, 40.0];
        assert_eq!(compute_percentile_sorted(&data, 50.0), 20.0);
        assert_eq!(compute_percentile_sorted(&data, 100.0), 40.0);
        assert_eq!(compute_percentile_sorted(&[], 50.0), 0.0);
    }
}
