//! Stock Enhanced Input binding table across all 4 LUTT `UInputMappingContext` assets.

use crate::input_conflict::{ActionSlot, DeviceSlot, ImcContext};
use std::collections::BTreeMap;

pub(crate) fn seed_stock_defaults() -> BTreeMap<ActionSlot, Option<String>> {
    use DeviceSlot::{Gamepad, Kbm};
    use ImcContext::{DecorationUserAdjustment, HolidayDefault, PhotoMode, UserInterface};
    let mut bindings = BTreeMap::new();
    let mut add = |imc, action, slot, dev, key: Option<&str>| {
        bindings.insert(
            ActionSlot::new(imc, action, slot, dev),
            key.map(str::to_string),
        );
    };

    for imc in [HolidayDefault, PhotoMode] {
        add(imc, "IA_Move_H", "kbm_up", Kbm, Some("W"));
        add(imc, "IA_Move_H", "kbm_down", Kbm, Some("S"));
        add(imc, "IA_Move_H", "kbm_left", Kbm, Some("A"));
        add(imc, "IA_Move_H", "kbm_right", Kbm, Some("D"));
        add(imc, "IA_Jump_H", "kbm", Kbm, Some("SpaceBar"));
        add(imc, "IA_Jump_H", "gamepad", Gamepad, Some("Gamepad_FaceButton_Bottom"));
        add(imc, "IA_Run", "kbm", Kbm, Some("LeftShift"));
        add(imc, "IA_Run", "gamepad", Gamepad, Some("Gamepad_LeftThumbstick"));
        add(imc, "IA_ToggleAimMode", "kbm", Kbm, Some("RightMouseButton"));
        add(imc, "IA_ToggleAimMode", "gamepad", Gamepad, Some("Gamepad_LeftTrigger"));
        add(imc, "IA_OpenHelpMenu", "kbm", Kbm, Some("H"));
        add(imc, "IA_OpenHelpMenu", "gamepad", Gamepad, Some("Gamepad_Special_Left"));
        add(imc, "IA_TogglePhotoMode", "kbm", Kbm, Some("P"));
        add(imc, "IA_TogglePhotoMode", "gamepad", Gamepad, None);
        add(imc, "IA_TabForward", "kbm", Kbm, Some("Tab"));
        add(imc, "IA_TabForward", "gamepad", Gamepad, Some("Gamepad_RightShoulder"));
        add(imc, "IA_TabBackward", "kbm", Kbm, None);
        add(imc, "IA_TabBackward", "gamepad", Gamepad, Some("Gamepad_LeftShoulder"));
        add(imc, "IA_Pause", "kbm", Kbm, Some("Escape"));
        add(imc, "IA_Pause", "gamepad", Gamepad, Some("Gamepad_Special_Right"));
    }

    add(HolidayDefault, "IA_SwitchView", "kbm", Kbm, Some("Q"));
    add(HolidayDefault, "IA_SwitchView", "gamepad", Gamepad, Some("Gamepad_RightThumbstick"));
    add(HolidayDefault, "IA_ThrowDecoration", "kbm", Kbm, Some("LeftMouseButton"));
    add(HolidayDefault, "IA_ThrowDecoration", "gamepad", Gamepad, Some("Gamepad_RightTrigger"));
    add(HolidayDefault, "IA_Cut", "kbm", Kbm, Some("X"));
    add(HolidayDefault, "IA_Cut", "gamepad", Gamepad, Some("Gamepad_FaceButton_Right"));
    add(HolidayDefault, "IA_Undo", "kbm", Kbm, Some("Z"));
    add(HolidayDefault, "IA_Undo", "gamepad", Gamepad, Some("Gamepad_FaceButton_Top"));
    add(HolidayDefault, "IA_CloseDecPanel", "kbm", Kbm, Some("V"));
    add(HolidayDefault, "IA_CloseDecPanel", "gamepad", Gamepad, Some("Gamepad_FaceButton_Left"));
    add(HolidayDefault, "IA_Interact", "kbm", Kbm, Some("E"));
    add(HolidayDefault, "IA_Interact", "gamepad", Gamepad, Some("Gamepad_FaceButton_Left"));
    add(HolidayDefault, "IA_OpenMap", "kbm", Kbm, Some("M"));
    add(HolidayDefault, "IA_OpenMap", "gamepad", Gamepad, Some("Gamepad_Special_Left"));
    add(HolidayDefault, "IA_ToggleBikeMode", "kbm", Kbm, Some("B"));
    add(HolidayDefault, "IA_ToggleBikeMode", "gamepad", Gamepad, None);

    add(PhotoMode, "IA_PM_Ascend", "kbm_pos", Kbm, Some("E"));
    add(PhotoMode, "IA_PM_Ascend", "kbm_neg", Kbm, Some("Q"));
    add(PhotoMode, "IA_PM_Ascend", "gamepad_pos", Gamepad, Some("Gamepad_RightTriggerAxis"));
    add(PhotoMode, "IA_PM_Ascend", "gamepad_neg", Gamepad, Some("Gamepad_LeftTriggerAxis"));
    add(PhotoMode, "IA_PM_Zoom", "kbm_pos", Kbm, Some("LeftMouseButton"));
    add(PhotoMode, "IA_PM_Zoom", "kbm_neg", Kbm, Some("RightMouseButton"));
    add(PhotoMode, "IA_PM_Focus", "kbm", Kbm, Some("F"));
    add(PhotoMode, "IA_PM_Focus", "gamepad", Gamepad, Some("Gamepad_FaceButton_Left"));
    add(PhotoMode, "IA_PM_Capture", "kbm", Kbm, Some("SpaceBar"));
    add(PhotoMode, "IA_PM_Capture", "gamepad", Gamepad, Some("Gamepad_FaceButton_Bottom"));
    add(PhotoMode, "IA_PM_OpenGallery", "kbm", Kbm, Some("G"));
    add(PhotoMode, "IA_PM_OpenGallery", "gamepad", Gamepad, Some("Gamepad_Special_Left"));

    add(UserInterface, "IA_UI_Confirm", "kbm", Kbm, Some("Enter"));
    add(UserInterface, "IA_UI_Confirm", "gamepad", Gamepad, Some("Gamepad_FaceButton_Bottom"));
    add(UserInterface, "IA_UI_Cancel", "kbm", Kbm, Some("Escape"));
    add(UserInterface, "IA_UI_Cancel", "gamepad", Gamepad, Some("Gamepad_FaceButton_Right"));
    add(UserInterface, "IA_UI_Unpause", "gamepad", Gamepad, Some("Gamepad_Special_Right"));
    add(UserInterface, "IA_UI_TabLeft", "kbm", Kbm, None);
    add(UserInterface, "IA_UI_TabLeft", "gamepad", Gamepad, Some("Gamepad_LeftShoulder"));
    add(UserInterface, "IA_UI_TabRight", "kbm", Kbm, Some("Tab"));
    add(UserInterface, "IA_UI_TabRight", "gamepad", Gamepad, Some("Gamepad_RightShoulder"));

    add(
        DecorationUserAdjustment,
        "IA_UA_AdjustHangingMeshOrientation",
        "kbm",
        Kbm,
        Some("O"),
    );
    add(
        DecorationUserAdjustment,
        "IA_UA_AdjustHangingMeshOrientation",
        "gamepad",
        Gamepad,
        Some("Gamepad_FaceButton_Top"),
    );

    bindings
}
