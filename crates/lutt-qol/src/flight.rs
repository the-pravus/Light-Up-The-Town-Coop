//! Local Starlight Flight controller with subtle 4-point sparkle pool and per-zone usage tracking.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use lutt_qol_schema::game_data::clamp_move_speed_pct;
use lutt_qol_schema::FlightMode;
use lutt_ue5::{
    fname_from_str, global_name_pool, is_readable_range, resolve_property_offset,
    static_find_object, static_load_object, with_mod_call_guard, EFindName, EngineGlobals,
    FLinearColor, FName, FQuat, FRotator, FTransform, FVector, FWeakObjectPtr, UObject,
};

use crate::bridge::host_bridge;
use crate::config_store;
use crate::runtime::logger;
use crate::ui_core::registry::ue_ui;
use crate::world_state;

pub const MOVE_FALLING: u8 = 3;
pub const MOVE_FLYING: u8 = 5;

pub const DOUBLE_TAP_WINDOW_SECS: f32 = 0.32;
pub const AUTO_LAND_HOLD_SECS: f32 = 0.25;
pub const BASE_FLIGHT_SPEED_CM_S: f32 = 550.0;
pub const FLIGHT_BOOST_MULTIPLIER: f32 = 2.1;
pub const BASE_ASCEND_SPEED_CM_S: f32 = 380.0;
pub const BASE_DESCEND_SPEED_CM_S: f32 = 380.0;
pub const BOOST_ASCEND_MULTIPLIER: f32 = 1.35;

pub const HOVER_BOB_AMP_CM: f32 = 3.5;
pub const HOVER_BOB_FREQ_RAD_S: f32 = 2.2;
pub const HOVER_BOB_FADE_SPEED_CM_S: f32 = 180.0;
pub const FLIGHT_VEL_SMOOTH_RATE: f32 = 7.0;
pub const FLIGHT_TILT_SMOOTH_RATE: f32 = 8.0;
pub const FLIGHT_AURA_BLEND_RATE: f32 = 8.0;

pub const SPARKLE_POOL_SIZE: usize = 4;
const SPARKLE_LIFETIME_SECS: f32 = 0.45;
const SPARKLE_CADENCE_SECS: f32 = 0.14;
const SPARKLE_SCATTER_CM: f32 = 22.0;

pub const PATH_FLIGHT_JUMP_LOOP_ANIM: &str =
    "/Game/Blueprints/Player/Animation/Movement/JumpingFalling/Player_JumpLoop_01.Player_JumpLoop_01";
const FLIGHT_ANIM_SLOT_NAME: &str = "DefaultSlot";
const PATH_SPARKLE_STATIC_MESH_ACTOR_CLASS: &str = "/Script/Engine.StaticMeshActor";
const PATH_SPARKLE_PLANE_MESH: &str = "/Engine/BasicShapes/Plane.Plane";
const PATH_SPARKLE_MATERIAL: &str =
    "/Game/Vefects/Free_Fire/Shared/Materials/MI_VFX_FireQuad_01.MI_VFX_FireQuad_01";
const PATH_FLIGHT_POINT_LIGHT_CLASS: &str = "/Script/Engine.PointLight";
const PATH_BP_LIB_CPP_CDO: &str = "/Script/LightUpTheTown.Default__BlueprintFunctionLibrary_CPP";

static GLOBALS: OnceLock<&'static EngineGlobals> = OnceLock::new();
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static LAST_CREATIVE_REV: AtomicU64 = AtomicU64::new(0);
static FLIGHT_USED_IN_ZONE: AtomicBool = AtomicBool::new(false);
static CONTROLLER: OnceLock<Mutex<FlightRuntime>> = OnceLock::new();

fn ctrl_lock() -> &'static Mutex<FlightRuntime> {
    CONTROLLER.get_or_init(|| Mutex::new(FlightRuntime::default()))
}

#[inline]
fn sanitize_finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[inline]
fn exp_alpha(rate: f32, dt: f32) -> f32 {
    if dt <= 0.0 { 0.0 } else { 1.0 - (-rate * dt).exp() }
}

/// Desired PointLight aura color/radius/intensity for the active flight trail mode.
pub fn aura_spec_for_mode(mode: FlightMode, boost_blend: f32) -> ([f32; 3], f32, f32) {
    let t = sanitize_finite(boost_blend).clamp(0.0, 1.0);
    let base = match mode {
        FlightMode::Gold => [1.0, 0.82, 0.38],
        FlightMode::Silver => [0.85, 0.90, 0.98],
        FlightMode::Rgb => [0.35 + 0.55 * t, 0.78, 0.96 - 0.35 * t],
        FlightMode::Plain | FlightMode::Off => [1.0, 0.92, 0.78],
    };
    let radius = 240.0 + 80.0 * t;
    let intensity = if matches!(mode, FlightMode::Plain | FlightMode::Off) { 0.0 } else { 2.2 + 1.4 * t };
    (base, radius, intensity)
}

pub fn compute_flight_bank_deg(vel_cm_s: [f32; 3], yaw_deg: f32, boosting: bool) -> (f32, f32) {
    let vx = sanitize_finite(vel_cm_s[0]);
    let vy = sanitize_finite(vel_cm_s[1]);
    let (sy, cy) = sanitize_finite(yaw_deg).to_radians().sin_cos();
    let fwd = vx * cy + vy * sy;
    let right = vx * (-sy) + vy * cy;
    let ref_spd = if boosting { BASE_FLIGHT_SPEED_CM_S * FLIGHT_BOOST_MULTIPLIER } else { BASE_FLIGHT_SPEED_CM_S };
    let max_pitch = if boosting { 16.0 } else { 6.0 };
    ((fwd / ref_spd).clamp(-1.0, 1.0) * max_pitch, (right / ref_spd).clamp(-1.0, 1.0) * 14.0)
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FlightInput {
    pub move_forward: f32,
    pub move_right: f32,
    pub camera_pitch_deg: f32,
    pub camera_yaw_deg: f32,
    pub jump_kbm: bool,
    pub toggle_key: bool,
    pub descend_kbm: bool,
    pub boost_kbm: bool,
    pub on_ground: bool,
    pub paused: bool,
    pub in_bike: bool,
    pub flight_mode_enabled: bool,
    pub move_speed_pct: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightStepAction {
    None,
    Engaged,
    Disengaged,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlightStepOutput {
    pub action: FlightStepAction,
    pub flying: bool,
    pub boosting: bool,
    pub desired_velocity_cm_s: [f32; 3],
    pub target_movement_mode: Option<u8>,
    pub mesh_bob_z_cm: f32,
    pub mesh_pitch_deg: f32,
    pub mesh_roll_deg: f32,
    pub boost_blend: f32,
}

#[derive(Debug, Clone, Default)]
pub struct StarlightFlightController {
    active: bool,
    boosting: bool,
    velocity: [f32; 3],
    bob_phase: f32,
    mesh_pitch_deg: f32,
    mesh_roll_deg: f32,
    boost_blend: f32,
    auto_land_timer: f32,
    jump_tap_age: Option<f32>,
    prev_jump: bool,
    prev_toggle: bool,
}

impl StarlightFlightController {
    pub fn is_active(&self) -> bool { self.active }

    pub fn force_disengage(&mut self) {
        self.active = false;
        self.boosting = false;
        self.velocity = [0.0; 3];
        self.bob_phase = 0.0;
        self.mesh_pitch_deg = 0.0;
        self.mesh_roll_deg = 0.0;
        self.boost_blend = 0.0;
        self.auto_land_timer = 0.0;
    }

    pub fn step(&mut self, input: FlightInput, dt_raw: f32) -> FlightStepOutput {
        let dt = world_state::sanitize_dt(dt_raw, 0.25);
        if !input.flight_mode_enabled || input.in_bike {
            let was = self.active;
            self.force_disengage();
            self.prev_jump = input.jump_kbm;
            self.prev_toggle = input.toggle_key;
            return FlightStepOutput {
                action: if was { FlightStepAction::Disengaged } else { FlightStepAction::None },
                flying: false,
                boosting: false,
                desired_velocity_cm_s: [0.0; 3],
                target_movement_mode: was.then_some(MOVE_FALLING),
                mesh_bob_z_cm: 0.0,
                mesh_pitch_deg: 0.0,
                mesh_roll_deg: 0.0,
                boost_blend: 0.0,
            };
        }

        let jump_edge = input.jump_kbm && !self.prev_jump;
        let toggle_edge = input.toggle_key && !self.prev_toggle;
        self.prev_jump = input.jump_kbm;
        self.prev_toggle = input.toggle_key;

        let mut action = FlightStepAction::None;
        let mut target_mode = None;
        if !input.paused {
            if let Some(age) = self.jump_tap_age.as_mut() {
                *age += dt;
                if *age > DOUBLE_TAP_WINDOW_SECS {
                    self.jump_tap_age = None;
                }
            }
            let double_tap = jump_edge && self.jump_tap_age.is_some();
            if jump_edge {
                self.jump_tap_age = if double_tap { None } else { Some(0.0) };
            }
            if double_tap || toggle_edge {
                if self.active {
                    self.force_disengage();
                    action = FlightStepAction::Disengaged;
                    target_mode = Some(MOVE_FALLING);
                } else {
                    self.active = true;
                    action = FlightStepAction::Engaged;
                    target_mode = Some(MOVE_FLYING);
                }
            }
        }

        if !self.active {
            return FlightStepOutput {
                action,
                flying: false,
                boosting: false,
                desired_velocity_cm_s: [0.0; 3],
                target_movement_mode: target_mode,
                mesh_bob_z_cm: 0.0,
                mesh_pitch_deg: 0.0,
                mesh_roll_deg: 0.0,
                boost_blend: 0.0,
            };
        }

        if input.on_ground && input.descend_kbm && !input.paused {
            self.auto_land_timer += dt;
            if self.auto_land_timer >= AUTO_LAND_HOLD_SECS {
                self.force_disengage();
                return FlightStepOutput {
                    action: FlightStepAction::Disengaged,
                    flying: false,
                    boosting: false,
                    desired_velocity_cm_s: [0.0; 3],
                    target_movement_mode: Some(MOVE_FALLING),
                    mesh_bob_z_cm: 0.0,
                    mesh_pitch_deg: 0.0,
                    mesh_roll_deg: 0.0,
                    boost_blend: 0.0,
                };
            }
        } else {
            self.auto_land_timer = 0.0;
        }

        let speed_mul = clamp_move_speed_pct(input.move_speed_pct) as f32 / 100.0;
        self.boosting = !input.paused && input.boost_kbm;
        let horiz_speed = BASE_FLIGHT_SPEED_CM_S * speed_mul * if self.boosting { FLIGHT_BOOST_MULTIPLIER } else { 1.0 };
        let vert_speed = BASE_ASCEND_SPEED_CM_S * speed_mul * if self.boosting { BOOST_ASCEND_MULTIPLIER } else { 1.0 };
        let (sy, cy) = sanitize_finite(input.camera_yaw_deg).to_radians().sin_cos();
        let fwd = if input.paused { 0.0 } else { sanitize_finite(input.move_forward).clamp(-1.0, 1.0) };
        let right = if input.paused { 0.0 } else { sanitize_finite(input.move_right).clamp(-1.0, 1.0) };
        let mut target_vel = [
            (cy * fwd - sy * right) * horiz_speed,
            (sy * fwd + cy * right) * horiz_speed,
            0.0,
        ];
        if !input.paused {
            if input.jump_kbm {
                target_vel[2] += vert_speed;
            }
            if input.descend_kbm {
                target_vel[2] -= BASE_DESCEND_SPEED_CM_S * speed_mul;
            }
        }
        let va = exp_alpha(FLIGHT_VEL_SMOOTH_RATE, dt);
        for i in 0..3 {
            self.velocity[i] += (target_vel[i] - self.velocity[i]) * va;
        }
        let (tp, tr) = compute_flight_bank_deg(self.velocity, input.camera_yaw_deg, self.boosting);
        let ta = exp_alpha(FLIGHT_TILT_SMOOTH_RATE, dt);
        self.mesh_pitch_deg += (tp - self.mesh_pitch_deg) * ta;
        self.mesh_roll_deg += (tr - self.mesh_roll_deg) * ta;
        let ba = exp_alpha(FLIGHT_AURA_BLEND_RATE, dt);
        self.boost_blend += ((if self.boosting { 1.0 } else { 0.0 }) - self.boost_blend) * ba;
        self.bob_phase = (self.bob_phase + dt * HOVER_BOB_FREQ_RAD_S) % core::f32::consts::TAU;
        let h_spd = (self.velocity[0] * self.velocity[0] + self.velocity[1] * self.velocity[1]).sqrt();
        let bob_fade = (1.0 - (h_spd / HOVER_BOB_FADE_SPEED_CM_S)).clamp(0.0, 1.0);
        FlightStepOutput {
            action,
            flying: true,
            boosting: self.boosting,
            desired_velocity_cm_s: self.velocity,
            target_movement_mode: Some(MOVE_FLYING),
            mesh_bob_z_cm: self.bob_phase.sin() * HOVER_BOB_AMP_CM * bob_fade,
            mesh_pitch_deg: self.mesh_pitch_deg,
            mesh_roll_deg: self.mesh_roll_deg,
            boost_blend: self.boost_blend,
        }
    }
}

struct SparkleSlot {
    actor: FWeakObjectPtr,
    age: f32,
    active: bool,
}

impl Default for SparkleSlot {
    fn default() -> Self {
        Self { actor: FWeakObjectPtr::INVALID, age: 0.0, active: false }
    }
}

struct FlightRuntime {
    mode: FlightMode,
    active_zone: String,
    ctrl: StarlightFlightController,
    montage: FWeakObjectPtr,
    aura_light: FWeakObjectPtr,
    sparkles: [SparkleSlot; SPARKLE_POOL_SIZE],
    sparkle_timer: f32,
    sparkle_cursor: usize,
    rng_state: u32,
}

impl Default for FlightRuntime {
    fn default() -> Self {
        Self {
            mode: FlightMode::Off,
            active_zone: String::new(),
            ctrl: StarlightFlightController::default(),
            montage: FWeakObjectPtr::INVALID,
            aura_light: FWeakObjectPtr::INVALID,
            sparkles: Default::default(),
            sparkle_timer: 0.0,
            sparkle_cursor: 0,
            rng_state: 0x51a7_1f09,
        }
    }
}

impl FlightRuntime {
    fn next_rand_signed(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        ((x & 0xFFFF) as f32 / 32767.5) - 1.0
    }

    fn reset(&mut self) {
        self.ctrl.force_disengage();
        self.montage = FWeakObjectPtr::INVALID;
        self.aura_light = FWeakObjectPtr::INVALID;
        self.sparkles = Default::default();
        self.sparkle_timer = 0.0;
    }
}

pub fn init(globals: &'static EngineGlobals) {
    let _ = GLOBALS.set(globals);
    let mode = config_store::creative_snapshot().flight_mode;
    LAST_CREATIVE_REV.store(config_store::creative_revision(), Ordering::Release);
    FLIGHT_USED_IN_ZONE.store(false, Ordering::Release);
    if let Ok(mut rt) = ctrl_lock().lock() {
        rt.reset();
        rt.mode = mode;
        rt.active_zone = world_state::current_location_id();
    }
    INITIALIZED.store(true, Ordering::Release);
}

pub fn on_engine_tick(dt: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !INITIALIZED.load(Ordering::Acquire) {
            return;
        }
        if host_bridge().is_network_session_active() {
            if let Ok(mut rt) = ctrl_lock().lock() {
                if rt.ctrl.is_active() {
                    rt.ctrl.force_disengage();
                    if let Some(g) = GLOBALS.get().copied() {
                        unsafe { cleanup_visuals_ue(g, &mut rt) };
                    }
                }
            }
            return;
        }
        let safe_dt = world_state::sanitize_dt(dt, 0.25);
        let rev = config_store::creative_revision();
        let mode_update = if rev != LAST_CREATIVE_REV.swap(rev, Ordering::AcqRel) {
            Some(config_store::creative_snapshot().flight_mode)
        } else {
            None
        };
        let zone = world_state::current_location_id();
        let Some(g) = GLOBALS.get().copied() else { return };
        let Ok(mut rt) = ctrl_lock().lock() else { return };
        if let Some(m) = mode_update {
            rt.mode = m;
        }
        if rt.active_zone != zone {
            rt.active_zone = zone;
            FLIGHT_USED_IN_ZONE.store(false, Ordering::Release);
            unsafe { cleanup_visuals_ue(g, &mut rt) };
            rt.ctrl.force_disengage();
        }
        if !world_state::is_in_playable_world() {
            return;
        }
        if !rt.mode.is_enabled() && !rt.ctrl.is_active() {
            return;
        }
        unsafe { tick_flight_ue(g, &mut rt, safe_dt) };
    }));
}

pub fn on_process_event(_obj: *mut c_void, _func: *mut c_void, _parms: *mut c_void) -> bool {
    false
}

pub fn shutdown() {
    INITIALIZED.store(false, Ordering::Release);
    if let Some(g) = GLOBALS.get().copied() {
        if let Ok(mut rt) = ctrl_lock().lock() {
            unsafe { cleanup_visuals_ue(g, &mut rt) };
            rt.reset();
        }
    }
}

pub fn set_flight_mode(mode: FlightMode) -> Result<(), String> {
    config_store::update_creative(|c| {
        c.flight_mode = mode;
    })?;
    if let Ok(mut rt) = ctrl_lock().lock() {
        rt.mode = mode;
        if !mode.is_enabled() {
            rt.ctrl.force_disengage();
            if let Some(g) = GLOBALS.get().copied() {
                unsafe { cleanup_visuals_ue(g, &mut rt) };
            }
        }
    }
    host_bridge().on_flight_mode_changed(mode);
    Ok(())
}

pub fn current_flight_mode() -> FlightMode {
    ctrl_lock()
        .lock()
        .map(|rt| rt.mode)
        .unwrap_or_else(|_| config_store::creative_snapshot().flight_mode)
}

pub fn was_flight_used_in_current_zone() -> bool {
    FLIGHT_USED_IN_ZONE.load(Ordering::Acquire)
}

unsafe fn tick_flight_ue(g: &EngineGlobals, rt: &mut FlightRuntime, dt: f32) {
    let pc = ue_ui::get_live_gworld(g).and_then(|w| ue_ui::get_primary_player_controller(g, w));
    let pawn = pc
        .and_then(|c| ue_ui::read_obj_prop(g, c, "AcknowledgedPawn"))
        .or_else(|| ue_ui::find_live_objects_by_class(g, "BP_HolidayCharacter_C").into_iter().next());
    let Some(pawn) = pawn else {
        return;
    };
    let input = FlightInput {
        move_forward: pc.map(|c| read_key_down_f32(g, c, "W") - read_key_down_f32(g, c, "S")).unwrap_or(0.0),
        move_right: pc.map(|c| read_key_down_f32(g, c, "D") - read_key_down_f32(g, c, "A")).unwrap_or(0.0),
        camera_pitch_deg: 0.0,
        camera_yaw_deg: read_control_yaw_deg(g, pc).unwrap_or(0.0),
        jump_kbm: pc.is_some_and(|c| read_key_down_f32(g, c, "SpaceBar") > 0.5),
        toggle_key: pc.is_some_and(|c| read_key_down_f32(g, c, "F") > 0.5),
        descend_kbm: pc.is_some_and(|c| read_key_down_f32(g, c, "LeftControl") > 0.5),
        boost_kbm: pc.is_some_and(|c| read_key_down_f32(g, c, "LeftShift") > 0.5),
        on_ground: read_is_moving_on_ground(g, pawn),
        paused: world_state::is_pause_menu_open() || world_state::is_cinematic_playing(),
        in_bike: world_state::is_in_bike(),
        flight_mode_enabled: rt.mode.is_enabled(),
        move_speed_pct: config_store::creative_snapshot().solo_walk_speed_pct,
    };
    let out = rt.ctrl.step(input, dt);
    if out.action == FlightStepAction::Engaged {
        FLIGHT_USED_IN_ZONE.store(true, Ordering::Release);
        logger::info("FLIGHT", &format!("engaged mode={:?}", rt.mode));
        ensure_flight_montage(g, pawn, &mut rt.montage);
    } else if out.action == FlightStepAction::Disengaged {
        cleanup_visuals_ue(g, rt);
        stop_flight_montage(g, pawn, rt.montage);
        rt.montage = FWeakObjectPtr::INVALID;
        if let Some(mode) = out.target_movement_mode {
            set_character_movement_mode(g, pawn, mode);
        }
        return;
    }
    if out.flying {
        set_character_movement_mode(g, pawn, MOVE_FLYING);
        write_character_velocity(g, pawn, out.desired_velocity_cm_s);
        apply_mesh_tilt_and_bob(g, pawn, out.mesh_bob_z_cm, out.mesh_pitch_deg, out.mesh_roll_deg);
        if rt.mode.has_sparkles() {
            update_sparkle_pool_ue(g, pawn, rt, dt, out.boost_blend);
        }
    }
}

unsafe fn read_key_down_f32(g: &EngineGlobals, pc: *mut UObject, key_name: &str) -> f32 {
    if ue_ui::is_input_key_down(g, pc, key_name) { 1.0 } else { 0.0 }
}

unsafe fn read_control_yaw_deg(g: &EngineGlobals, pc: Option<*mut UObject>) -> Option<f32> {
    let c = pc?;
    let f = ue_ui::find_fn_on_obj(g, c, "GetControlRotation")?;
    let mut p = ue_ui::DynParams::new();
    p.call(g, c, f).ok()?;
    p.read_prop::<FRotator>(g, f, "ReturnValue").map(|r| r.yaw as f32)
}

unsafe fn set_character_movement_mode(g: &EngineGlobals, pawn: *mut UObject, mode: u8) {
    let Some(comp) = ue_ui::read_obj_prop(g, pawn, "CharMoveComp")
        .or_else(|| ue_ui::read_obj_prop(g, pawn, "CharacterMovement")) else { return };
    if let Some(f) = ue_ui::find_fn_on_obj(g, comp, "SetMovementMode") {
        let mut p = ue_ui::DynParams::new();
        let _ = p.write_prop::<u8>(g, f, "NewMovementMode", mode);
        let _ = p.write_prop::<u8>(g, f, "NewCustomMode", 0u8);
        let _ = p.call(g, comp, f);
    }
}

unsafe fn write_character_velocity(g: &EngineGlobals, pawn: *mut UObject, vel: [f32; 3]) {
    let Some(comp) = ue_ui::read_obj_prop(g, pawn, "CharMoveComp")
        .or_else(|| ue_ui::read_obj_prop(g, pawn, "CharacterMovement")) else { return };
    let Some(pool) = global_name_pool(g) else { return };
    if let Some(info) = resolve_property_offset(&(*(*comp).class_private).base, pool, "Velocity") {
        let v = FVector { x: vel[0] as f64, y: vel[1] as f64, z: vel[2] as f64 };
        core::ptr::write_unaligned((comp as *mut u8).add(info.offset) as *mut FVector, v);
    }
}

unsafe fn read_is_moving_on_ground(g: &EngineGlobals, pawn: *mut UObject) -> bool {
    let Some(comp) = ue_ui::read_obj_prop(g, pawn, "CharMoveComp")
        .or_else(|| ue_ui::read_obj_prop(g, pawn, "CharacterMovement")) else { return false };
    if let Some(f) = ue_ui::find_fn_on_obj(g, comp, "IsMovingOnGround") {
        let mut p = ue_ui::DynParams::new();
        if p.call(g, comp, f).is_ok() {
            return p.read_bool(g, f, "ReturnValue").unwrap_or(false);
        }
    }
    false
}

unsafe fn apply_mesh_tilt_and_bob(g: &EngineGlobals, pawn: *mut UObject, bob_z: f32, pitch: f32, roll: f32) {
    let Some(mesh) = ue_ui::read_obj_prop(g, pawn, "Mesh") else { return };
    with_mod_call_guard(|| {
        if let Some(f) = ue_ui::find_fn_on_obj(g, mesh, "K2_SetRelativeRotation") {
            let rot = FRotator { pitch: pitch as f64, yaw: -90.0, roll: roll as f64 };
            let mut p = ue_ui::DynParams::new();
            let _ = p.write_prop::<FRotator>(g, f, "NewRotation", rot);
            let _ = p.write_bool(g, f, "bSweep", false);
            let _ = p.write_bool(g, f, "bTeleport", true);
            let _ = p.call(g, mesh, f);
        }
        if let Some(f) = ue_ui::find_fn_on_obj(g, mesh, "K2_SetRelativeLocation") {
            let loc = FVector { x: 0.0, y: 0.0, z: -90.0 + bob_z as f64 };
            let mut p = ue_ui::DynParams::new();
            let _ = p.write_prop::<FVector>(g, f, "NewLocation", loc);
            let _ = p.write_bool(g, f, "bSweep", false);
            let _ = p.write_bool(g, f, "bTeleport", true);
            let _ = p.call(g, mesh, f);
        }
    });
}

unsafe fn ensure_flight_montage(g: &EngineGlobals, pawn: *mut UObject, slot: &mut FWeakObjectPtr) {
    let Some(mesh) = ue_ui::read_obj_prop(g, pawn, "Mesh") else { return };
    let anim_inst = with_mod_call_guard(|| {
        let f = ue_ui::find_fn_on_obj(g, mesh, "GetAnimInstance")?;
        let mut p = ue_ui::DynParams::new();
        p.call(g, mesh, f).ok()?;
        p.read_prop::<*mut UObject>(g, f, "ReturnValue").filter(|ptr| !ptr.is_null())
    });
    let Some(ai) = anim_inst else { return };
    let anim = static_load_object(g, core::ptr::null_mut(), core::ptr::null_mut(), PATH_FLIGHT_JUMP_LOOP_ANIM);
    if anim.is_null() { return };
    let Ok(slot_fnm) = fname_from_str(g, FLIGHT_ANIM_SLOT_NAME, EFindName::Add) else { return };
    let played = with_mod_call_guard(|| {
        let play_fn = ue_ui::find_fn_on_obj(g, ai, "PlaySlotAnimationAsDynamicMontage")?;
        let mut p = ue_ui::DynParams::new();
        let _ = p.write_prop::<*mut UObject>(g, play_fn, "Asset", anim);
        let _ = p.write_prop::<FName>(g, play_fn, "SlotNodeName", slot_fnm);
        let _ = p.write_prop::<f32>(g, play_fn, "BlendInTime", 0.18);
        let _ = p.write_prop::<f32>(g, play_fn, "BlendOutTime", 0.22);
        let _ = p.write_prop::<f32>(g, play_fn, "InPlayRate", 0.72);
        let _ = p.write_prop::<i32>(g, play_fn, "LoopCount", 999);
        p.call(g, ai, play_fn).ok()?;
        p.read_prop::<*mut UObject>(g, play_fn, "ReturnValue")
            .filter(|ptr| is_readable_range(*ptr as usize, size_of::<UObject>()))
    });
    if let Some(m) = played {
        *slot = ue_ui::make_weak(g, m);
    }
}

unsafe fn stop_flight_montage(g: &EngineGlobals, pawn: *mut UObject, montage_weak: FWeakObjectPtr) {
    let Some(mesh) = ue_ui::read_obj_prop(g, pawn, "Mesh") else { return };
    let Some(ai) = with_mod_call_guard(|| {
        let f = ue_ui::find_fn_on_obj(g, mesh, "GetAnimInstance")?;
        let mut p = ue_ui::DynParams::new();
        p.call(g, mesh, f).ok()?;
        p.read_prop::<*mut UObject>(g, f, "ReturnValue").filter(|ptr| !ptr.is_null())
    }) else { return };
    with_mod_call_guard(|| {
        let m = ue_ui::resolve_weak(g, montage_weak).unwrap_or(core::ptr::null_mut());
        if !m.is_null() {
            if let Some(f) = ue_ui::find_fn_on_obj(g, ai, "Montage_Stop") {
                let mut p = ue_ui::DynParams::new();
                let _ = p.write_prop::<f32>(g, f, "InBlendOutTime", 0.22);
                let _ = p.write_prop::<*mut UObject>(g, f, "Montage", m);
                let _ = p.call(g, ai, f);
                return;
            }
        }
        if let Some(f) = ue_ui::find_fn_on_obj(g, ai, "StopSlotAnimation") {
            if let Ok(slot_fnm) = fname_from_str(g, FLIGHT_ANIM_SLOT_NAME, EFindName::Add) {
                let mut p = ue_ui::DynParams::new();
                let _ = p.write_prop::<f32>(g, f, "InBlendOutTime", 0.22);
                let _ = p.write_prop::<FName>(g, f, "SlotNodeName", slot_fnm);
                let _ = p.call(g, ai, f);
            }
        }
    });
}

unsafe fn update_sparkle_pool_ue(g: &EngineGlobals, pawn: *mut UObject, rt: &mut FlightRuntime, dt: f32, boost_blend: f32) {
    let (rgb, radius, intensity) = aura_spec_for_mode(rt.mode, boost_blend);
    let color = FLinearColor { r: rgb[0], g: rgb[1], b: rgb[2], a: 1.0 };
    if ue_ui::resolve_weak(g, rt.aura_light).is_none() {
        let light = spawn_deferred_actor(g, pawn, PATH_FLIGHT_POINT_LIGHT_CLASS);
        if let Some(la) = light {
            rt.aura_light = ue_ui::make_weak(g, la);
        }
    }
    if let Some(la) = ue_ui::resolve_weak(g, rt.aura_light) {
        with_mod_call_guard(|| {
            if let Some(comp) = ue_ui::read_obj_prop(g, la, "LightComponent") {
                if let Some(f) = ue_ui::find_fn_on_obj(g, comp, "SetLightColor") {
                    let mut p = ue_ui::DynParams::new();
                    let _ = p.write_prop::<FLinearColor>(g, f, "NewLightColor", color);
                    let _ = p.call(g, comp, f);
                }
                if let Some(f) = ue_ui::find_fn_on_obj(g, comp, "SetIntensity") {
                    let mut p = ue_ui::DynParams::new();
                    let _ = p.write_prop::<f32>(g, f, "NewIntensity", intensity);
                    let _ = p.call(g, comp, f);
                }
                if let Some(f) = ue_ui::find_fn_on_obj(g, comp, "SetAttenuationRadius") {
                    let mut p = ue_ui::DynParams::new();
                    let _ = p.write_prop::<f32>(g, f, "NewRadius", radius);
                    let _ = p.call(g, comp, f);
                }
            }
        });
    }
    for s in &mut rt.sparkles {
        if s.active {
            s.age += dt;
            if s.age >= SPARKLE_LIFETIME_SECS {
                s.active = false;
                if let Some(a) = ue_ui::resolve_weak(g, s.actor) {
                    hide_actor_ue(g, a, true);
                }
            }
        }
    }
    rt.sparkle_timer += dt;
    if rt.sparkle_timer < SPARKLE_CADENCE_SECS {
        return;
    }
    rt.sparkle_timer = 0.0;
    let idx = rt.sparkle_cursor % SPARKLE_POOL_SIZE;
    rt.sparkle_cursor = rt.sparkle_cursor.wrapping_add(1);
    let ox = rt.next_rand_signed() * SPARKLE_SCATTER_CM;
    let oy = rt.next_rand_signed() * SPARKLE_SCATTER_CM;
    let oz = rt.next_rand_signed() * 14.0 - 20.0;
    let existing = ue_ui::resolve_weak(g, rt.sparkles[idx].actor);
    let actor = match existing {
        Some(a) => Some(a),
        None => {
            let spawned = spawn_deferred_actor(g, pawn, PATH_SPARKLE_STATIC_MESH_ACTOR_CLASS);
            if let Some(a) = spawned {
                let _ = static_load_object(g, core::ptr::null_mut(), core::ptr::null_mut(), PATH_SPARKLE_PLANE_MESH);
                let _ = static_load_object(g, core::ptr::null_mut(), core::ptr::null_mut(), PATH_SPARKLE_MATERIAL);
                rt.sparkles[idx].actor = ue_ui::make_weak(g, a);
            }
            spawned
        }
    };
    if let Some(a) = actor {
        if let Some(loc) = read_actor_location(g, pawn) {
            set_actor_location(g, a, FVector { x: loc.x + ox as f64, y: loc.y + oy as f64, z: loc.z + oz as f64 });
        }
        hide_actor_ue(g, a, false);
        rt.sparkles[idx].active = true;
        rt.sparkles[idx].age = 0.0;
    }
}

unsafe fn cleanup_visuals_ue(g: &EngineGlobals, rt: &mut FlightRuntime) {
    if let Some(la) = ue_ui::resolve_weak(g, rt.aura_light) {
        destroy_actor_ue(g, la);
    }
    rt.aura_light = FWeakObjectPtr::INVALID;
    for s in &mut rt.sparkles {
        if let Some(a) = ue_ui::resolve_weak(g, s.actor) {
            destroy_actor_ue(g, a);
        }
        *s = SparkleSlot::default();
    }
}

unsafe fn spawn_deferred_actor(g: &EngineGlobals, world_ctx: *mut UObject, class_path: &str) -> Option<*mut UObject> {
    let cls = static_find_object(g, core::ptr::null_mut(), core::ptr::null_mut(), class_path, false);
    let lib = static_find_object(g, core::ptr::null_mut(), core::ptr::null_mut(), PATH_BP_LIB_CPP_CDO, false);
    if cls.is_null() || lib.is_null() {
        return None;
    }
    with_mod_call_guard(|| {
        let begin_fn = ue_ui::find_fn_on_obj(g, lib, "BeginDeferredActorSpawnFromClass")?;
        let finish_fn = ue_ui::find_fn_on_obj(g, lib, "FinishSpawningActor")?;
        let tr = FTransform {
            rotation: FQuat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
            translation: FVector { x: 0.0, y: 0.0, z: 0.0 },
            _pad0: 0.0,
            scale3d: FVector { x: 0.25, y: 0.25, z: 0.25 },
            _pad1: 0.0,
        };
        let mut bp = ue_ui::DynParams::new();
        let _ = bp.write_prop::<*mut UObject>(g, begin_fn, "WorldContextObject", world_ctx);
        let _ = bp.write_prop::<*mut UObject>(g, begin_fn, "ActorClass", cls);
        let _ = bp.write_prop::<FTransform>(g, begin_fn, "SpawnTransform", tr);
        bp.call(g, lib, begin_fn).ok()?;
        let actor = bp.read_prop::<*mut UObject>(g, begin_fn, "ReturnValue")?;
        if actor.is_null() { return None; }
        let mut fp = ue_ui::DynParams::new();
        let _ = fp.write_prop::<*mut UObject>(g, finish_fn, "Actor", actor);
        let _ = fp.write_prop::<FTransform>(g, finish_fn, "SpawnTransform", tr);
        fp.call(g, lib, finish_fn).ok()?;
        Some(actor)
    })
}

unsafe fn read_actor_location(g: &EngineGlobals, actor: *mut UObject) -> Option<FVector> {
    let f = ue_ui::find_fn_on_obj(g, actor, "K2_GetActorLocation")?;
    let mut p = ue_ui::DynParams::new();
    p.call(g, actor, f).ok()?;
    p.read_prop::<FVector>(g, f, "ReturnValue")
}

unsafe fn set_actor_location(g: &EngineGlobals, actor: *mut UObject, loc: FVector) {
    with_mod_call_guard(|| {
        if let Some(f) = ue_ui::find_fn_on_obj(g, actor, "K2_SetActorLocation") {
            let mut p = ue_ui::DynParams::new();
            let _ = p.write_prop::<FVector>(g, f, "NewLocation", loc);
            let _ = p.write_bool(g, f, "bSweep", false);
            let _ = p.write_bool(g, f, "bTeleport", true);
            let _ = p.call(g, actor, f);
        }
    });
}

unsafe fn hide_actor_ue(g: &EngineGlobals, actor: *mut UObject, hidden: bool) {
    with_mod_call_guard(|| {
        if let Some(f) = ue_ui::find_fn_on_obj(g, actor, "SetActorHiddenInGame") {
            let mut p = ue_ui::DynParams::new();
            let _ = p.write_bool(g, f, "bNewHidden", hidden);
            let _ = p.call(g, actor, f);
        }
    });
}

unsafe fn destroy_actor_ue(g: &EngineGlobals, actor: *mut UObject) {
    with_mod_call_guard(|| {
        if let Some(f) = ue_ui::find_fn_on_obj(g, actor, "K2_DestroyActor") {
            let mut p = ue_ui::DynParams::new();
            let _ = p.call(g, actor, f);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_controller_double_tap_autoland_and_sparkle_pool() {
        assert_eq!(SPARKLE_POOL_SIZE, 4);
        let mut ctrl = StarlightFlightController::default();
        let base = FlightInput { flight_mode_enabled: true, move_speed_pct: 100, ..Default::default() };

        let out = ctrl.step(FlightInput { jump_kbm: true, ..base }, 0.016);
        assert_eq!(out.action, FlightStepAction::None);
        let _ = ctrl.step(FlightInput { jump_kbm: false, ..base }, 0.05);
        let out = ctrl.step(FlightInput { jump_kbm: true, ..base }, 0.05);
        assert_eq!(out.action, FlightStepAction::Engaged);
        assert!(out.flying);
        assert_eq!(out.target_movement_mode, Some(MOVE_FLYING));

        let out = ctrl.step(FlightInput { on_ground: true, descend_kbm: true, ..base }, 0.10);
        assert!(out.flying);
        let out = ctrl.step(FlightInput { on_ground: true, descend_kbm: true, ..base }, 0.20);
        assert_eq!(out.action, FlightStepAction::Disengaged);
        assert!(!out.flying);

        let (gold, _, gi) = aura_spec_for_mode(FlightMode::Gold, 0.0);
        assert!(gi > 0.0 && gold[0] > gold[2]);
        let (_, _, pi) = aura_spec_for_mode(FlightMode::Plain, 0.0);
        assert_eq!(pi, 0.0);

        let (pitch, roll) = compute_flight_bank_deg([550.0, 0.0, 0.0], 0.0, false);
        assert!(pitch > 5.0 && roll.abs() < 0.1);
    }
}
