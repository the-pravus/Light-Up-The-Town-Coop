//! Binary-verified UE 5.4.4 camera, projection, spring-arm, and player cursor helpers.
//!
//! All calls must run on the UE game thread. Helpers prefer live `FProperty` lookup and verify
//! against the UHT offsets extracted from `LightUpTheTown-Win64-Shipping.exe`.

use crate::aob::EngineGlobals;
use crate::fname::global_name_pool;
use crate::memory::is_readable_range;
use crate::reflection::{read_bool_property, resolve_property_offset, write_bool_property};
use crate::uobject::UObject;
use core::mem::size_of;

/// Verified UHT `FProperty` byte offsets and bitfield masks (UE 5.4.4).
pub mod offsets {
    pub const ULOCAL_PLAYER_ASPECT_RATIO_AXIS_CONSTRAINT: usize = 0xB8;
    pub const UCAMERA_FIELD_OF_VIEW: usize = 0x230;
    pub const UCAMERA_ASPECT_RATIO: usize = 0x24C;
    pub const UCAMERA_ASPECT_RATIO_AXIS_CONSTRAINT: usize = 0x250;
    pub const UCAMERA_CONSTRAIN_ASPECT_RATIO_BYTE: usize = 0x251;
    pub const UCAMERA_CONSTRAIN_ASPECT_RATIO_MASK: u8 = 0x01;
    pub const UCAMERA_POST_PROCESS_SETTINGS: usize = 0x2F0;
    pub const USCENE_CAPTURE_2D_POST_PROCESS_SETTINGS: usize = 0x310;
    pub const APLAYER_CAMERA_MANAGER_DEFAULT_FOV: usize = 0x2A8;
    pub const USPRING_ARM_TARGET_ARM_LENGTH: usize = 0x230;
    pub const USPRING_ARM_ENABLE_CAMERA_LAG_BYTE: usize = 0x270;
    pub const USPRING_ARM_ENABLE_CAMERA_LAG_MASK: u8 = 0x20;
    pub const USPRING_ARM_CAMERA_LAG_SPEED: usize = 0x274;
    pub const APLAYER_CONTROLLER_SHOW_MOUSE_CURSOR_BYTE: usize = 0x544;
    pub const APLAYER_CONTROLLER_SHOW_MOUSE_CURSOR_MASK: u8 = 0x01;
}

/// UE `EAspectRatioAxisConstraint` byte values (`ULocalPlayer::AspectRatioAxisConstraint`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectRatioAxisConstraint {
    MaintainXFOV = 0,
    MaintainYFOV = 1,
    MajorAxisFOV = 2,
}

impl AspectRatioAxisConstraint {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::MaintainXFOV),
            1 => Some(Self::MaintainYFOV),
            2 => Some(Self::MajorAxisFOV),
            _ => None,
        }
    }
}

unsafe fn prop_offset_or_fallback(
    g: &EngineGlobals,
    obj: *mut UObject,
    prop_name: &str,
    fallback: usize,
) -> usize {
    if let (Some(pool), false) = (global_name_pool(g), obj.is_null() || (*obj).class_private.is_null()) {
        if let Some(info) = resolve_property_offset(&(*(*obj).class_private).base, pool, prop_name) {
            return info.offset;
        }
    }
    fallback
}

/// Read `ULocalPlayer::AspectRatioAxisConstraint`.
///
/// # Safety
/// Must be called on the UE game thread with a valid `ULocalPlayer*`.
pub unsafe fn get_local_player_aspect_constraint(
    g: &EngineGlobals,
    local_player: *mut UObject,
) -> Option<AspectRatioAxisConstraint> {
    if local_player.is_null() {
        return None;
    }
    let off = prop_offset_or_fallback(
        g,
        local_player,
        "AspectRatioAxisConstraint",
        offsets::ULOCAL_PLAYER_ASPECT_RATIO_AXIS_CONSTRAINT,
    );
    let addr = (local_player as usize).checked_add(off)?;
    if !is_readable_range(addr, 1) {
        return None;
    }
    AspectRatioAxisConstraint::from_u8(*(addr as *const u8))
}

/// Write `ULocalPlayer::AspectRatioAxisConstraint` (use `MaintainYFOV` for Vert+ ultrawide).
///
/// # Safety
/// Must be called on the UE game thread with a valid `ULocalPlayer*`.
pub unsafe fn set_local_player_aspect_constraint(
    g: &EngineGlobals,
    local_player: *mut UObject,
    constraint: AspectRatioAxisConstraint,
) -> bool {
    if local_player.is_null() {
        return false;
    }
    let off = prop_offset_or_fallback(
        g,
        local_player,
        "AspectRatioAxisConstraint",
        offsets::ULOCAL_PLAYER_ASPECT_RATIO_AXIS_CONSTRAINT,
    );
    let addr = (local_player as usize).saturating_add(off);
    if !is_readable_range(addr, 1) {
        return false;
    }
    *(addr as *mut u8) = constraint as u8;
    true
}

/// Read `UCameraComponent::FieldOfView`.
///
/// # Safety
/// Must be called on the UE game thread with a valid `UCameraComponent*`.
pub unsafe fn get_camera_fov(g: &EngineGlobals, camera: *mut UObject) -> Option<f32> {
    if camera.is_null() {
        return None;
    }
    let off = prop_offset_or_fallback(g, camera, "FieldOfView", offsets::UCAMERA_FIELD_OF_VIEW);
    let addr = (camera as usize).checked_add(off)?;
    if !is_readable_range(addr, size_of::<f32>()) {
        return None;
    }
    Some(*(addr as *const f32))
}

/// Write `UCameraComponent::FieldOfView`.
///
/// # Safety
/// Must be called on the UE game thread with a valid `UCameraComponent*`.
pub unsafe fn set_camera_fov(g: &EngineGlobals, camera: *mut UObject, fov_deg: f32) -> bool {
    if camera.is_null() || !fov_deg.is_finite() {
        return false;
    }
    let off = prop_offset_or_fallback(g, camera, "FieldOfView", offsets::UCAMERA_FIELD_OF_VIEW);
    let addr = (camera as usize).saturating_add(off);
    if !is_readable_range(addr, size_of::<f32>()) {
        return false;
    }
    *(addr as *mut f32) = fov_deg.clamp(10.0, 170.0);
    true
}

/// Toggle `UCameraComponent::bConstrainAspectRatio` (`+0x251:0`).
///
/// # Safety
/// Must be called on the UE game thread with a valid `UCameraComponent*`.
pub unsafe fn set_camera_constrain_aspect_ratio(
    g: &EngineGlobals,
    camera: *mut UObject,
    constrain: bool,
) -> bool {
    set_bool_or_bitfield(
        g,
        camera,
        "bConstrainAspectRatio",
        offsets::UCAMERA_CONSTRAIN_ASPECT_RATIO_BYTE,
        offsets::UCAMERA_CONSTRAIN_ASPECT_RATIO_MASK,
        constrain,
    )
}

/// Toggle `USpringArmComponent::bEnableCameraLag` (`+0x270:5`) and optionally update `CameraLagSpeed` (`+0x274`).
///
/// # Safety
/// Must be called on the UE game thread with a valid `USpringArmComponent*`.
pub unsafe fn set_spring_arm_camera_lag(
    g: &EngineGlobals,
    spring_arm: *mut UObject,
    enabled: bool,
    speed: Option<f32>,
) -> bool {
    let ok = set_bool_or_bitfield(
        g,
        spring_arm,
        "bEnableCameraLag",
        offsets::USPRING_ARM_ENABLE_CAMERA_LAG_BYTE,
        offsets::USPRING_ARM_ENABLE_CAMERA_LAG_MASK,
        enabled,
    );
    if let Some(s) = speed {
        if s.is_finite() && !spring_arm.is_null() {
            let off = prop_offset_or_fallback(
                g,
                spring_arm,
                "CameraLagSpeed",
                offsets::USPRING_ARM_CAMERA_LAG_SPEED,
            );
            let addr = (spring_arm as usize).saturating_add(off);
            if is_readable_range(addr, size_of::<f32>()) {
                *(addr as *mut f32) = s.max(0.0);
            }
        }
    }
    ok
}

/// Read `USpringArmComponent::TargetArmLength` (`+0x230`).
///
/// # Safety
/// Must be called on the UE game thread with a valid `USpringArmComponent*`.
pub unsafe fn get_spring_arm_target_length(g: &EngineGlobals, spring_arm: *mut UObject) -> Option<f32> {
    if spring_arm.is_null() {
        return None;
    }
    let off = prop_offset_or_fallback(g, spring_arm, "TargetArmLength", offsets::USPRING_ARM_TARGET_ARM_LENGTH);
    let addr = (spring_arm as usize).checked_add(off)?;
    if !is_readable_range(addr, size_of::<f32>()) {
        return None;
    }
    Some(*(addr as *const f32))
}

/// Write `USpringArmComponent::TargetArmLength` (`+0x230`).
///
/// # Safety
/// Must be called on the UE game thread with a valid `USpringArmComponent*`.
pub unsafe fn set_spring_arm_target_length(g: &EngineGlobals, spring_arm: *mut UObject, len: f32) -> bool {
    if spring_arm.is_null() || !len.is_finite() {
        return false;
    }
    let off = prop_offset_or_fallback(g, spring_arm, "TargetArmLength", offsets::USPRING_ARM_TARGET_ARM_LENGTH);
    let addr = (spring_arm as usize).saturating_add(off);
    if !is_readable_range(addr, size_of::<f32>()) {
        return false;
    }
    *(addr as *mut f32) = len.max(0.0);
    true
}

/// Read `APlayerController::bShowMouseCursor` (`+0x544:0`).
///
/// # Safety
/// Must be called on the UE game thread with a valid `APlayerController*`.
pub unsafe fn get_player_controller_show_mouse_cursor(
    g: &EngineGlobals,
    player_controller: *mut UObject,
) -> Option<bool> {
    if player_controller.is_null() {
        return None;
    }
    if let (Some(pool), false) = (global_name_pool(g), (*player_controller).class_private.is_null()) {
        if let Some(info) = resolve_property_offset(&(*(*player_controller).class_private).base, pool, "bShowMouseCursor") {
            return read_bool_property(player_controller as *const u8, &info);
        }
    }
    let addr = (player_controller as usize).checked_add(offsets::APLAYER_CONTROLLER_SHOW_MOUSE_CURSOR_BYTE)?;
    if !is_readable_range(addr, 1) {
        return None;
    }
    Some((*(addr as *const u8) & offsets::APLAYER_CONTROLLER_SHOW_MOUSE_CURSOR_MASK) != 0)
}

/// Set `APlayerController::bShowMouseCursor` (`+0x544:0`).
///
/// # Safety
/// Must be called on the UE game thread with a valid `APlayerController*`.
pub unsafe fn set_player_controller_show_mouse_cursor(
    g: &EngineGlobals,
    player_controller: *mut UObject,
    show: bool,
) -> bool {
    set_bool_or_bitfield(
        g,
        player_controller,
        "bShowMouseCursor",
        offsets::APLAYER_CONTROLLER_SHOW_MOUSE_CURSOR_BYTE,
        offsets::APLAYER_CONTROLLER_SHOW_MOUSE_CURSOR_MASK,
        show,
    )
}

/// Pointer to `UCameraComponent::PostProcessSettings` (`+0x2F0`).
///
/// # Safety
/// Must be called on the UE game thread with a valid `UCameraComponent*`.
pub unsafe fn camera_post_process_ptr(g: &EngineGlobals, camera: *mut UObject) -> Option<*mut u8> {
    if camera.is_null() {
        return None;
    }
    let off = prop_offset_or_fallback(g, camera, "PostProcessSettings", offsets::UCAMERA_POST_PROCESS_SETTINGS);
    let addr = (camera as usize).checked_add(off)?;
    is_readable_range(addr, 16).then_some(addr as *mut u8)
}

/// Pointer to `USceneCaptureComponent2D::PostProcessSettings` (`+0x310`).
///
/// # Safety
/// Must be called on the UE game thread with a valid `USceneCaptureComponent2D*`.
pub unsafe fn scene_capture_post_process_ptr(g: &EngineGlobals, capture: *mut UObject) -> Option<*mut u8> {
    if capture.is_null() {
        return None;
    }
    let off = prop_offset_or_fallback(g, capture, "PostProcessSettings", offsets::USCENE_CAPTURE_2D_POST_PROCESS_SETTINGS);
    let addr = (capture as usize).checked_add(off)?;
    is_readable_range(addr, 16).then_some(addr as *mut u8)
}

unsafe fn set_bool_or_bitfield(
    g: &EngineGlobals,
    obj: *mut UObject,
    prop_name: &str,
    fallback_byte: usize,
    fallback_mask: u8,
    value: bool,
) -> bool {
    if obj.is_null() {
        return false;
    }
    if let (Some(pool), false) = (global_name_pool(g), (*obj).class_private.is_null()) {
        if let Some(info) = resolve_property_offset(&(*(*obj).class_private).base, pool, prop_name) {
            return write_bool_property(obj as *mut u8, &info, value);
        }
    }
    let addr = (obj as usize).saturating_add(fallback_byte);
    if !is_readable_range(addr, 1) {
        return false;
    }
    let cur = *(addr as *const u8);
    *(addr as *mut u8) = (cur & !fallback_mask) | if value { fallback_mask } else { 0 };
    true
}
