//! Native `UI_QuickMessage_C` toast queue with Night-Sky fallback pill.

//! and pooled 2..8-player `UI_PlayerHUD_C` world-projected nametag badges.

use std::collections::VecDeque;

use lutt_ue5::{slate_visibility, text_justify, EngineGlobals, FLinearColor, FWeakObjectPtr};
use serde::Serialize;

use crate::ui_core::registry::{
    color_coral, color_mint, ue_ui, COLOR_SKY_BLUE,
    COLOR_TEXT_STARLIGHT, COLOR_TEXT_WARM_GOLD, COLOR_TWILIGHT_CARD,
    PATH_MAT_BORDER_TEXTBG, SFX_POP,
};

pub const MAX_TOAST_QUEUE: usize = 16;
/// Maximum queued toasts retained when rapid Sandbox/Summon actions fire so stale alerts never
/// linger sequentially for 20+ seconds.
pub const MAX_SANDBOX_QUEUED_TOASTS: usize = 3;
pub const DEFAULT_TOAST_SECS: f32 = 3.5;
pub const MAX_NAMETAG_SLOTS: usize = 8;
pub const MAX_NAMETAG_NAME_CHARS: usize = 24;
pub const MAX_TOAST_NAME_CHARS: usize = 32;
pub const MAX_TOAST_MESSAGE_CHARS: usize = 180;
pub const NAMETAG_MIN_WIDTH: f64 = 140.0;
pub const NAMETAG_MAX_WIDTH: f64 = 260.0;
pub const NAMETAG_HEIGHT: f64 = 32.0;
pub const NAMETAG_EDGE_MARGIN: f64 = 16.0;
pub const NAMETAG_OVERLAP_PAD_X: f64 = 4.0;
pub const NAMETAG_OVERLAP_PAD_Y: f64 = 4.0;
pub const TOAST_MIN_WIDTH: f64 = 380.0;
pub const TOAST_MAX_WIDTH: f64 = 1140.0;

#[inline]
fn is_bidi_or_control(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{061C}'
                | '\u{FEFF}'
                | '\u{2028}'
                | '\u{2029}'
        )
}

/// Sanitizes a Steam / LAN display name against control characters, Unicode bidirectional
/// override/isolate spoofing (`U+202A..202E`, `U+2066..2069`, `U+200E`, `U+200F`, `U+061C`),
/// and unbounded lengths while truncating cleanly on UTF-8 `char` boundaries.
pub fn sanitize_display_name(raw: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut cleaned = String::with_capacity(raw.len().min(max_chars * 4));
    let mut prev_space = true;
    for c in raw.chars() {
        if matches!(c, '\r' | '\n' | '\t') || c.is_whitespace() {
            if !prev_space {
                cleaned.push(' ');
                prev_space = true;
            }
            continue;
        }
        if is_bidi_or_control(c) {
            continue;
        }
        cleaned.push(c);
        prev_space = false;
    }
    let trimmed = cleaned.trim();
    let mut out: String = trimmed.chars().take(max_chars).collect();
    while out.ends_with('\u{200D}') || out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Sanitizes general HUD toast text (stripping bidi overrides and control characters and bounding
/// total visible length cleanly on UTF-8 `char` boundaries).
pub fn sanitize_toast_text(raw: &str) -> String {
    sanitize_display_name(raw, MAX_TOAST_MESSAGE_CHARS)
}

/// Computes the sanitized nametag badge label and clamped logical width (`140..=260 px`) so
/// long, CJK, ZWJ-emoji, or bidi-spoofed Steam names cannot overflow the HUD badge.
pub fn compute_nametag_badge_layout(display_name: &str, is_host: bool) -> (String, f64) {
    let clean = sanitize_display_name(display_name, MAX_NAMETAG_NAME_CHARS);
    let shown = if clean.is_empty() {
        if is_host {
            "Host".to_string()
        } else {
            "Player".to_string()
        }
    } else {
        clean
    };
    let badge_text = if is_host {
        format!("[HOST] {shown}")
    } else {
        shown
    };
    let visual_units: f64 = badge_text
        .chars()
        .map(|c| if (c as u32) >= 0x1100 { 1.6 } else { 1.0 })
        .sum();
    let badge_w = (visual_units * 9.5 + 32.0).clamp(NAMETAG_MIN_WIDTH, NAMETAG_MAX_WIDTH);
    (badge_text, badge_w)
}

/// Axis-aligned logical-canvas rectangle for a single world-projected HUD nametag pill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NametagRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[inline]
fn nametag_rects_collide(a: &NametagRect, b: &NametagRect, pad_x: f64, pad_y: f64) -> bool {
    const EPS: f64 = 1e-6;
    a.x + EPS < b.x + b.w + pad_x
        && b.x + EPS < a.x + a.w + pad_x
        && a.y + EPS < b.y + b.h + pad_y
        && b.y + EPS < a.y + a.h + pad_y
}

/// Resolves 2D screen-space overlaps among visible world-projected nametag pills (`<= 8` slots).
///
/// Pills are processed bottom-up (`y` descending, so closer foreground players stay anchored over
/// their heads) with deterministic tie-breaking (`x` ascending, then original index). Colliding
/// pills are nudged upward above their blocker (`blocker.y - h - 4.0`) while remaining clamped
/// within `[16.0, canvas_h - h - 16.0]`. If upward stacking hits the top edge margin (`16.0`),
/// it falls back to stacking cleanly downward below placed blockers so dense 4P-8P clusters near
/// the top edge still never occlude one another.
pub fn resolve_nametag_overlaps(rects: &mut [NametagRect], canvas_w: f64, canvas_h: f64) {
    if rects.is_empty() {
        return;
    }
    let safe_w = if canvas_w.is_finite() {
        canvas_w.max(NAMETAG_EDGE_MARGIN * 2.0)
    } else {
        1920.0
    };
    let safe_h = if canvas_h.is_finite() {
        canvas_h.max(NAMETAG_EDGE_MARGIN * 2.0)
    } else {
        1080.0
    };

    for r in rects.iter_mut() {
        let w = if r.w.is_finite() && r.w > 0.0 {
            r.w
        } else {
            NAMETAG_MIN_WIDTH
        };
        let h = if r.h.is_finite() && r.h > 0.0 {
            r.h
        } else {
            NAMETAG_HEIGHT
        };
        let max_x = (safe_w - w - NAMETAG_EDGE_MARGIN).max(NAMETAG_EDGE_MARGIN);
        let max_y = (safe_h - h - NAMETAG_EDGE_MARGIN).max(NAMETAG_EDGE_MARGIN);
        r.w = w;
        r.h = h;
        r.x = if r.x.is_finite() {
            r.x
        } else {
            NAMETAG_EDGE_MARGIN
        }
        .clamp(NAMETAG_EDGE_MARGIN, max_x);
        r.y = if r.y.is_finite() {
            r.y
        } else {
            NAMETAG_EDGE_MARGIN
        }
        .clamp(NAMETAG_EDGE_MARGIN, max_y);
    }

    if rects.len() <= 1 {
        return;
    }

    let mut order: Vec<usize> = (0..rects.len()).collect();
    order.sort_by(|&ia, &ib| {
        rects[ib]
            .y
            .total_cmp(&rects[ia].y)
            .then_with(|| rects[ia].x.total_cmp(&rects[ib].x))
            .then_with(|| ia.cmp(&ib))
    });

    let mut placed: Vec<NametagRect> = Vec::with_capacity(rects.len());
    for idx in order {
        let orig = rects[idx];
        let min_y = NAMETAG_EDGE_MARGIN;
        let max_y = (safe_h - orig.h - NAMETAG_EDGE_MARGIN).max(min_y);

        // 1. Primary pass: nudge colliding pill upward above the highest overlapping blocker.
        let mut up_cand = orig;
        let mut up_ok = true;
        for _ in 0..=placed.len() {
            let mut min_blocker_y: Option<f64> = None;
            for p in &placed {
                if nametag_rects_collide(
                    &up_cand,
                    p,
                    NAMETAG_OVERLAP_PAD_X,
                    NAMETAG_OVERLAP_PAD_Y,
                ) {
                    min_blocker_y = Some(match min_blocker_y {
                        Some(cur) => cur.min(p.y),
                        None => p.y,
                    });
                }
            }
            let Some(blocker_y) = min_blocker_y else {
                break;
            };
            let next_y = blocker_y - up_cand.h - NAMETAG_OVERLAP_PAD_Y;
            if next_y < min_y {
                up_ok = false;
                break;
            }
            up_cand.y = next_y;
        }
        if up_ok
            && placed.iter().any(|p| {
                nametag_rects_collide(&up_cand, p, NAMETAG_OVERLAP_PAD_X, NAMETAG_OVERLAP_PAD_Y)
            })
        {
            up_ok = false;
        }

        let resolved = if up_ok {
            up_cand
        } else {
            // 2. Ceiling fallback: stack downward below placed blockers when near top edge.
            let mut down_cand = orig;
            let mut down_ok = true;
            for _ in 0..=placed.len() {
                let mut max_blocker_bottom: Option<f64> = None;
                for p in &placed {
                    if nametag_rects_collide(
                        &down_cand,
                        p,
                        NAMETAG_OVERLAP_PAD_X,
                        NAMETAG_OVERLAP_PAD_Y,
                    ) {
                        let bottom = p.y + p.h;
                        max_blocker_bottom = Some(match max_blocker_bottom {
                            Some(cur) => cur.max(bottom),
                            None => bottom,
                        });
                    }
                }
                let Some(blocker_bottom) = max_blocker_bottom else {
                    break;
                };
                let next_y = blocker_bottom + NAMETAG_OVERLAP_PAD_Y;
                if next_y > max_y {
                    down_ok = false;
                    break;
                }
                down_cand.y = next_y;
            }
            if down_ok
                && placed.iter().any(|p| {
                    nametag_rects_collide(
                        &down_cand,
                        p,
                        NAMETAG_OVERLAP_PAD_X,
                        NAMETAG_OVERLAP_PAD_Y,
                    )
                })
            {
                down_ok = false;
            }

            if down_ok {
                down_cand
            } else {
                NametagRect {
                    y: up_cand.y.clamp(min_y, max_y),
                    ..orig
                }
            }
        };

        rects[idx] = resolved;
        placed.push(resolved);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Vote,
}

impl ToastKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "success" | "ok" | "mint" => Self::Success,
            "warn" | "warning" | "error" | "coral" => Self::Warning,
            "vote" | "cutscene" => Self::Vote,
            _ => Self::Info,
        }
    }

    pub fn accent_color(self) -> FLinearColor {
        match self {
            Self::Info => COLOR_TEXT_WARM_GOLD,
            Self::Success => color_mint(1.0),
            Self::Warning => color_coral(1.0),
            Self::Vote => COLOR_SKY_BLUE,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ActiveToast {
    pub message: String,
    pub kind: ToastKind,
    pub remaining_secs: f32,
    pub total_secs: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToastsSnapshot {
    pub active: Option<ActiveToast>,
    pub queued_count: usize,
    pub total_shown: u64,
    pub native_quick_message_calls: u64,
    pub fallback_pill_mounted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToastPillLayout {
    pub bg_x: f64,
    pub bg_y: f64,
    pub bg_w: f64,
    pub bg_h: f64,
    pub accent_x: f64,
    pub accent_y: f64,
    pub accent_w: f64,
    pub accent_h: f64,
    pub label_x: f64,
    pub label_y: f64,
    pub label_w: f64,
    pub label_h: f64,
}

/// Computes centered dynamic toast pill geometry in logical `1920x1080` UMG canvas coordinates so
/// short messages stay compact and long messages expand cleanly (and wrap to 2 lines if >84 chars)
/// without ever overflowing left/right pill borders.
pub fn compute_toast_pill_layout(message: &str) -> ToastPillLayout {
    let clean = sanitize_toast_text(message);
    let visual_units: f64 = clean
        .chars()
        .map(|c| if (c as u32) >= 0x1100 { 1.6 } else { 1.0 })
        .sum();
    let est_text_w = visual_units * 10.6 + 24.0;
    let bg_w = (est_text_w + 52.0).clamp(TOAST_MIN_WIDTH, TOAST_MAX_WIDTH);
    let two_line = est_text_w > (bg_w - 52.0);
    let bg_h = if two_line { 76.0 } else { 52.0 };
    let bg_x = (1920.0 - bg_w) * 0.5;
    let bg_y = 24.0;
    let accent_x = bg_x + 20.0;
    let accent_y = bg_y + 10.0;
    let accent_w = 5.0;
    let accent_h = bg_h - 20.0;
    let label_x = bg_x + 34.0;
    let label_w = (bg_w - 54.0).max(200.0);
    let label_h = if two_line { 56.0 } else { 32.0 };
    let label_y = bg_y + (bg_h - label_h) * 0.5;
    ToastPillLayout {
        bg_x,
        bg_y,
        bg_w,
        bg_h,
        accent_x,
        accent_y,
        accent_w,
        accent_h,
        label_x,
        label_y,
        label_w,
        label_h,
    }
}

/// Computes the screen-space `(x, y, w, h)` rect of the Top-Center anchored Toast Pill
/// (`Anchors(0.5, 0.0)-(0.5, 0.0)`, `Alignment(0.5, 0.0)`, `Position(0.0, layout.bg_y)`)
/// inside any logical viewport width (`1728`, `1920`, `2580`, `3840`, etc.).
pub fn toast_pill_rect_in_viewport(layout: ToastPillLayout, logical_w: f64) -> (f64, f64, f64, f64) {
    (
        logical_w * 0.5 - layout.bg_w * 0.5,
        layout.bg_y,
        layout.bg_w,
        layout.bg_h,
    )
}

/// Converts physical viewport coordinates (from `ProjectWorldLocationToScreen`) into logical
/// UMG Canvas coordinates using `UWidgetLayoutLibrary::GetViewportScale`.
#[inline]
pub fn physical_to_umg_canvas(phys: [f32; 2], dpi_scale: f32) -> [f32; 2] {
    let s = if dpi_scale.is_finite() && dpi_scale > 0.1 {
        dpi_scale
    } else {
        1.0
    };
    [phys[0] / s, phys[1] / s]
}


/// Returns `true` for in-flight travel progress toasts (`"Traveling to ..."`,
/// `"Following Host to ..."`) that become stale once the destination zone settles.
pub fn is_travel_progress_toast(msg: &str) -> bool {
    let lower = msg.trim().to_ascii_lowercase();
    lower.starts_with("traveling to ") || lower.starts_with("following host to ")
}

/// Returns `true` for Sandbox, Moderator, or Summon HUD toasts that should coalesce/supersede
/// older queued Sandbox/Summon alerts during rapid multi-button bursts.
pub fn is_sandbox_or_summon_toast(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("granted +")
        || lower.contains("unlocked all ")
        || lower.contains("all 66 decorations")
        || lower.contains("all 65 decorations")
        || lower.contains("all 36 outfits")
        || lower.contains("all 21 neighborhoods")
        || lower.contains("free decorating")
        || lower.contains("unlimited lights")
        || lower.contains("walk speed")
        || lower.contains("time of day")
        || lower.contains("zone cheer")
        || lower.contains("summoned everyone")
        || lower.starts_with("summoned to ")
        || lower.contains("moderator")
        || lower.contains("sandbox requires")
}

#[derive(Default)]
pub struct ToastManager {
    queue: VecDeque<(String, ToastKind, f32)>,
    active: Option<ActiveToast>,
    total_shown: u64,
    native_quick_message_calls: u64,
    needs_present: bool,
    root_widget: FWeakObjectPtr,
    panel_slot: FWeakObjectPtr,
    bg_slot: FWeakObjectPtr,
    accent_border: FWeakObjectPtr,
    accent_slot: FWeakObjectPtr,
    label_widget: FWeakObjectPtr,
    label_slot: FWeakObjectPtr,
    last_laid_out_msg: String,
}

impl ToastManager {
    pub fn push(&mut self, message: impl Into<String>, kind: ToastKind) {
        self.push_with_duration(message, kind, DEFAULT_TOAST_SECS);
    }

    /// Immediately displays a toast (used by explicit RPC/action alerts so visual verification
    /// and urgent prompts never sit behind an older 3.5s toast).
    pub fn push_immediate(&mut self, message: impl Into<String>, kind: ToastKind) {
        let msg = sanitize_toast_text(&message.into());
        if msg.is_empty() {
            return;
        }
        self.active = Some(ActiveToast {
            message: msg,
            kind,
            remaining_secs: DEFAULT_TOAST_SECS,
            total_secs: DEFAULT_TOAST_SECS,
        });
        self.total_shown = self.total_shown.saturating_add(1);
        self.needs_present = true;
    }

    /// Removes any queued toasts matching `supersede` and immediately presents `message` as the
    /// active toast (replacing stale active join/leave/vote notifications without FIFO lag).
    pub fn push_superseding<F>(&mut self, message: impl Into<String>, kind: ToastKind, supersede: F)
    where
        F: Fn(&str, ToastKind) -> bool,
    {
        let msg = sanitize_toast_text(&message.into());
        if msg.is_empty() {
            return;
        }
        self.queue.retain(|(m, k, _)| !supersede(m, *k) && m != &msg);
        if self.active.as_ref().is_some_and(|a| a.message == msg && a.kind == kind) {
            if let Some(a) = self.active.as_mut() {
                a.remaining_secs = DEFAULT_TOAST_SECS;
                a.total_secs = DEFAULT_TOAST_SECS;
            }
            return;
        }
        self.active = Some(ActiveToast {
            message: msg,
            kind,
            remaining_secs: DEFAULT_TOAST_SECS,
            total_secs: DEFAULT_TOAST_SECS,
        });
        self.total_shown = self.total_shown.saturating_add(1);
        self.needs_present = true;
    }

    /// Drops any active or queued toasts matching `pred` (e.g. clearing stale Vote toasts on
    /// loading screens or transient toasts on teardown).
    pub fn clear_matching<F>(&mut self, pred: F)
    where
        F: Fn(&str, ToastKind) -> bool,
    {
        self.queue.retain(|(m, k, _)| !pred(m, *k));
        if self
            .active
            .as_ref()
            .is_some_and(|a| pred(&a.message, a.kind))
        {
            self.active = None;
            self.needs_present = false;
        }
    }

    /// Clears the currently active toast and all queued toasts (e.g. on world unload).
    pub fn clear_all(&mut self) {
        self.active = None;
        self.queue.clear();
        self.needs_present = false;
    }

    pub fn push_with_duration(&mut self, message: impl Into<String>, kind: ToastKind, secs: f32) {
        let msg = sanitize_toast_text(&message.into());
        if msg.is_empty() {
            return;
        }
        let dur = if secs.is_finite() {
            secs.clamp(0.8, 15.0)
        } else {
            DEFAULT_TOAST_SECS
        };
        // Coalesce identical back-to-back toast messages.
        if self.active.as_ref().is_some_and(|a| a.message == msg) {
            if let Some(a) = self.active.as_mut() {
                a.remaining_secs = dur;
                a.total_secs = dur;
            }
            return;
        }
        if self.queue.back().is_some_and(|(m, _, _)| m == &msg) {
            return;
        }
        // Coalesce rapid Sandbox / Summon / Moderator bursts: supersede older queued sandbox
        // alerts (and replace an active sandbox toast directly) so clicking several Sandbox
        // buttons in sequence does not build up a long toast backlog.
        if is_sandbox_or_summon_toast(&msg) {
            self.queue.retain(|(m, _, _)| !is_sandbox_or_summon_toast(m));
            if self
                .active
                .as_ref()
                .is_some_and(|a| is_sandbox_or_summon_toast(&a.message))
            {
                self.active = Some(ActiveToast {
                    message: msg,
                    kind,
                    remaining_secs: dur,
                    total_secs: dur,
                });
                self.total_shown = self.total_shown.saturating_add(1);
                self.needs_present = true;
                return;
            }
            while self.queue.len() >= MAX_SANDBOX_QUEUED_TOASTS {
                self.queue.pop_front();
            }
            self.queue.push_back((msg, kind, dur));
            return;
        }
        if self.queue.len() >= MAX_TOAST_QUEUE {
            self.queue.pop_front();
        }
        self.queue.push_back((msg, kind, dur));
    }

    pub fn tick(&mut self, g: Option<&EngineGlobals>, dt: f32, suppress_for_loading: bool) {
        let dt = crate::world_state::sanitize_dt(dt, 0.25);
        if let Some(active) = self.active.as_mut() {
            active.remaining_secs -= dt;
            if active.remaining_secs <= 0.0 {
                self.active = None;
            }
        }
        if !suppress_for_loading && self.active.is_none() {
            if let Some((message, kind, total_secs)) = self.queue.pop_front() {
                self.active = Some(ActiveToast {
                    message,
                    kind,
                    remaining_secs: total_secs,
                    total_secs,
                });
                self.total_shown = self.total_shown.saturating_add(1);
                self.needs_present = true;
            }
        }

        let Some(g) = g else {
            if !suppress_for_loading {
                self.needs_present = false;
            }
            return;
        };

        unsafe {
            self.sync_live_widgets(g, suppress_for_loading);
        }
    }

    unsafe fn teardown_live_widgets(&mut self, g: &EngineGlobals) {
        if let Some(root) = ue_ui::resolve_weak(g, self.root_widget) {
            ue_ui::set_widget_visibility(g, root, slate_visibility::COLLAPSED);
            let _ = ue_ui::remove_from_parent(g, root);
        }
        self.root_widget = FWeakObjectPtr::INVALID;
        self.bg_slot = FWeakObjectPtr::INVALID;
        self.accent_border = FWeakObjectPtr::INVALID;
        self.accent_slot = FWeakObjectPtr::INVALID;
        self.label_widget = FWeakObjectPtr::INVALID;
        self.label_slot = FWeakObjectPtr::INVALID;
        self.last_laid_out_msg.clear();
    }

    unsafe fn sync_live_widgets(&mut self, g: &EngineGlobals, suppress_for_loading: bool) {
        if suppress_for_loading {
            self.teardown_live_widgets(g);
            return;
        }
        let Some(active) = self.active.clone() else {
            self.teardown_live_widgets(g);
            return;
        };

        if self.needs_present {
            self.needs_present = false;
            if let Some(world) = ue_ui::get_live_gworld(g) {
                ue_ui::play_wwise_sfx(g, world, SFX_POP);
                // Prefer invoking LUTT's live `UI_QuickMessage_C` when present in world.
                for qm in ue_ui::find_live_objects_by_class(g, "UI_QuickMessage_C") {
                    if let Some(set_fn) = ue_ui::find_fn_on_obj(g, qm, "SetText") {
                        if let Some(ft) = ue_ui::make_ftext(g, &active.message) {
                            let mut p = ue_ui::DynParams::new();
                            let wrote = p.write_prop(g, set_fn, "In Text", ft)
                                || p.write_prop(g, set_fn, "InText", ft)
                                || p.write_prop(g, set_fn, "Text", ft);
                            if wrote && p.call(g, qm, set_fn).is_ok() {
                                self.native_quick_message_calls =
                                    self.native_quick_message_calls.saturating_add(1);
                                break;
                            }
                        }
                    }
                }
            }
        }

        let display_msg = {
            let formatted = crate::ui_core::registry::format_slate_display_text(&active.message);
            if formatted.is_empty() {
                active.message.clone()
            } else {
                formatted
            }
        };
        let layout = compute_toast_pill_layout(&display_msg);

        // Always maintain a crisp dynamically-sized Night-Sky midnight-glass toast pill at top-center (Z=140)
        // so toasts are visible on both Title Screen, Pause Menu, and In-World HUD without overflow.
        if ue_ui::resolve_weak(g, self.root_widget).is_none() {
            if let Some(world) = ue_ui::get_live_gworld(g) {
                if let Some(pc) = ue_ui::get_primary_player_controller(g, world) {
                    let cls = ue_ui::find_or_load_class(g, "/Script/UMG.UserWidget");
                    if let Some(root) = ue_ui::create_user_widget(g, world, cls, pc) {
                        if let Some(wt) = ue_ui::ensure_widget_tree(g, root) {
                            if let Some(canvas) =
                                ue_ui::construct_widget_in_tree(g, wt, "/Script/UMG.CanvasPanel")
                            {
                                let _ = ue_ui::write_obj_prop(g, wt, "RootWidget", canvas);
                                ue_ui::set_widget_visibility(
                                    g,
                                    canvas,
                                    slate_visibility::HIT_TEST_INVISIBLE,
                                );

                                // Child wrapper CanvasPanel anchored Top-Center `(0.5, 0.0)` with
                                // alignment `(0.5, 0.0)` and pos `(0.0, 24.0)` so the toast stays
                                // dead-center on 16:9, 16:10, 21:9, and 32:9 viewports.
                                let local_accent_x = layout.accent_x - layout.bg_x;
                                let local_accent_y = layout.accent_y - layout.bg_y;
                                let local_label_x = layout.label_x - layout.bg_x;
                                let local_label_y = layout.label_y - layout.bg_y;
                                let toast_parent = ue_ui::construct_widget_in_tree(
                                    g,
                                    wt,
                                    "/Script/UMG.CanvasPanel",
                                )
                                .and_then(|panel| {
                                    ue_ui::set_widget_visibility(
                                        g,
                                        panel,
                                        slate_visibility::HIT_TEST_INVISIBLE,
                                    );
                                    let pslot = ue_ui::add_child_to_canvas(
                                        g,
                                        canvas,
                                        panel,
                                        0.0,
                                        layout.bg_y,
                                        layout.bg_w,
                                        layout.bg_h,
                                    )?;
                                    let _ = ue_ui::set_canvas_slot_anchors_offsets(
                                        g,
                                        pslot,
                                        0.5,
                                        0.0,
                                        0.5,
                                        0.0,
                                        0.0,
                                        layout.bg_y as f32,
                                        layout.bg_w as f32,
                                        layout.bg_h as f32,
                                    );
                                    let _ = ue_ui::set_canvas_slot_alignment(g, pslot, 0.5, 0.0);
                                    self.panel_slot = ue_ui::make_weak(g, pslot);
                                    Some(panel)
                                })
                                .unwrap_or(canvas);
                                let use_local = toast_parent != canvas;
                                let (bg_x, bg_y, acc_x, acc_y, lbl_x, lbl_y) = if use_local {
                                    (0.0, 0.0, local_accent_x, local_accent_y, local_label_x, local_label_y)
                                } else {
                                    (
                                        layout.bg_x,
                                        layout.bg_y,
                                        layout.accent_x,
                                        layout.accent_y,
                                        layout.label_x,
                                        layout.label_y,
                                    )
                                };

                                if let Some(bg) =
                                    ue_ui::construct_widget_in_tree(g, wt, "/Script/UMG.Border")
                                {
                                    ue_ui::set_border_material(g, bg, PATH_MAT_BORDER_TEXTBG);
                                    ue_ui::set_border_color(g, bg, COLOR_TWILIGHT_CARD);
                                    ue_ui::set_widget_visibility(
                                        g,
                                        bg,
                                        slate_visibility::HIT_TEST_INVISIBLE,
                                    );
                                    if let Some(slot) = ue_ui::add_child_to_canvas(
                                        g,
                                        toast_parent,
                                        bg,
                                        bg_x,
                                        bg_y,
                                        layout.bg_w,
                                        layout.bg_h,
                                    ) {
                                        self.bg_slot = ue_ui::make_weak(g, slot);
                                    }
                                }
                                if let Some(accent) =
                                    ue_ui::construct_widget_in_tree(g, wt, "/Script/UMG.Border")
                                {
                                    ue_ui::set_border_color(g, accent, active.kind.accent_color());
                                    ue_ui::set_widget_visibility(
                                        g,
                                        accent,
                                        slate_visibility::HIT_TEST_INVISIBLE,
                                    );
                                    if let Some(slot) = ue_ui::add_child_to_canvas(
                                        g,
                                        toast_parent,
                                        accent,
                                        acc_x,
                                        acc_y,
                                        layout.accent_w,
                                        layout.accent_h,
                                    ) {
                                        self.accent_slot = ue_ui::make_weak(g, slot);
                                    }
                                    self.accent_border = ue_ui::make_weak(g, accent);
                                }
                                if let Some(tb) = ue_ui::construct_widget_in_tree(
                                    g,
                                    wt,
                                    "/Script/UMG.TextBlock",
                                ) {
                                    ue_ui::style_text_block(
                                        g,
                                        tb,
                                        &display_msg,
                                        COLOR_TEXT_STARLIGHT,
                                        16.0,
                                        true,
                                        text_justify::CENTER,
                                        true,
                                    );
                                    ue_ui::set_widget_visibility(
                                        g,
                                        tb,
                                        slate_visibility::HIT_TEST_INVISIBLE,
                                    );
                                    if let Some(slot) = ue_ui::add_child_to_canvas(
                                        g,
                                        toast_parent,
                                        tb,
                                        lbl_x,
                                        lbl_y,
                                        layout.label_w,
                                        layout.label_h,
                                    ) {
                                        self.label_slot = ue_ui::make_weak(g, slot);
                                    }
                                    self.label_widget = ue_ui::make_weak(g, tb);
                                }
                                let _ = ue_ui::add_to_viewport(g, root, 140);
                                self.root_widget = ue_ui::make_weak(g, root);
                                self.last_laid_out_msg = active.message.clone();
                            }
                        }
                    }
                }
            }
        }

        let msg_changed = self.last_laid_out_msg != active.message;
        if msg_changed {
            self.last_laid_out_msg = active.message.clone();
            let has_panel = if let Some(ps) = ue_ui::resolve_weak(g, self.panel_slot) {
                ue_ui::set_canvas_slot_pos_size(g, ps, 0.0, layout.bg_y, layout.bg_w, layout.bg_h);
                true
            } else {
                false
            };
            let (bg_x, bg_y, acc_x, acc_y, lbl_x, lbl_y) = if has_panel {
                (
                    0.0,
                    0.0,
                    layout.accent_x - layout.bg_x,
                    layout.accent_y - layout.bg_y,
                    layout.label_x - layout.bg_x,
                    layout.label_y - layout.bg_y,
                )
            } else {
                (
                    layout.bg_x,
                    layout.bg_y,
                    layout.accent_x,
                    layout.accent_y,
                    layout.label_x,
                    layout.label_y,
                )
            };
            if let Some(s) = ue_ui::resolve_weak(g, self.bg_slot) {
                ue_ui::set_canvas_slot_pos_size(g, s, bg_x, bg_y, layout.bg_w, layout.bg_h);
            }
            if let Some(s) = ue_ui::resolve_weak(g, self.accent_slot) {
                ue_ui::set_canvas_slot_pos_size(
                    g,
                    s,
                    acc_x,
                    acc_y,
                    layout.accent_w,
                    layout.accent_h,
                );
            }
            if let Some(s) = ue_ui::resolve_weak(g, self.label_slot) {
                ue_ui::set_canvas_slot_pos_size(
                    g,
                    s,
                    lbl_x,
                    lbl_y,
                    layout.label_w,
                    layout.label_h,
                );
            }
        }

        if let Some(root) = ue_ui::resolve_weak(g, self.root_widget) {
            let fade = if active.remaining_secs < 0.60 {
                (active.remaining_secs / 0.60).clamp(0.0, 1.0)
            } else {
                1.0
            };
            ue_ui::set_widget_render_opacity(g, root, fade);
        }
        if let Some(accent) = ue_ui::resolve_weak(g, self.accent_border) {
            ue_ui::set_border_color(g, accent, active.kind.accent_color());
        }
        if let Some(lbl) = ue_ui::resolve_weak(g, self.label_widget) {
            if msg_changed {
                ue_ui::set_text_font_for_text(g, lbl, &display_msg, 16.0, true);
            }
            let _ = ue_ui::set_text_block(g, lbl, &display_msg);
        }
    }

    pub fn shutdown(&mut self, g: Option<&EngineGlobals>) {
        if let Some(g) = g {
            unsafe {
                if let Some(root) = ue_ui::resolve_weak(g, self.root_widget) {
                    let _ = ue_ui::remove_from_parent(g, root);
                }
            }
        }
        self.active = None;
        self.queue.clear();
        self.root_widget = FWeakObjectPtr::INVALID;
        self.panel_slot = FWeakObjectPtr::INVALID;
        self.bg_slot = FWeakObjectPtr::INVALID;
        self.accent_border = FWeakObjectPtr::INVALID;
        self.accent_slot = FWeakObjectPtr::INVALID;
        self.label_widget = FWeakObjectPtr::INVALID;
        self.label_slot = FWeakObjectPtr::INVALID;
        self.last_laid_out_msg.clear();
    }

    pub fn snapshot(&self, g: Option<&EngineGlobals>) -> ToastsSnapshot {
        let mounted = g
            .and_then(|gg| unsafe { ue_ui::resolve_weak(gg, self.root_widget) })
            .is_some();
        ToastsSnapshot {
            active: self.active.clone(),
            queued_count: self.queue.len(),
            total_shown: self.total_shown,
            native_quick_message_calls: self.native_quick_message_calls,
            fallback_pill_mounted: mounted,
        }
    }
}

// ---------------------------------------------------------------------------
// Global Toast Queue Accessors
// ---------------------------------------------------------------------------

static GLOBAL_TOASTS: std::sync::OnceLock<std::sync::Mutex<ToastManager>> = std::sync::OnceLock::new();

fn global_toasts() -> &'static std::sync::Mutex<ToastManager> {
    GLOBAL_TOASTS.get_or_init(|| std::sync::Mutex::new(ToastManager::default()))
}

pub fn push(msg: impl Into<String>, kind: ToastKind) {
    if let Ok(mut mgr) = global_toasts().lock() {
        mgr.push(msg, kind);
    }
}

pub fn on_engine_tick(dt: f32) {
    let safe = crate::world_state::sanitize_dt(dt, 0.25);
    let suppress = crate::world_state::is_local_loading_screen();
    let g = crate::runtime::current_globals();
    if let Ok(mut mgr) = global_toasts().try_lock() {
        mgr.tick(g, safe, suppress);
    }
}

pub fn clear() {
    if let Ok(mut mgr) = global_toasts().lock() {
        mgr.clear_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_queue_push_and_clear() {
        let mut mgr = ToastManager::default();
        mgr.push("Saved!", ToastKind::Success);
        mgr.tick(None, 0.016, false);
        assert_eq!(mgr.active.as_ref().map(|a| a.message.as_str()), Some("Saved!"));
        mgr.clear_all();
        assert!(mgr.active.is_none());
    }
}
