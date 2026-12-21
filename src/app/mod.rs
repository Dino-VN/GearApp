//! Application core layer: GPUI-free command write-queue & optimistic reconciliation,
//! input/keystroke mapping, core lifecycle & worker coordination, frame snapshot seam,
//! and the root [`GearAppView`] shell entity.

pub mod core;
pub mod input;
pub mod snapshot;
pub mod view;
pub mod write_queue;

gpui::actions!(
    gearapp,
    [
        Quit,
        CloseWindow,
        MinimizeWindow,
        ToggleFullScreen,
        ExitFullScreen,
        OpenSettings,
    ]
);

#[cfg(target_os = "macos")]
#[allow(unused_imports)]
pub use core::request_macos_notification_permission;
pub use core::{CoreGlobal, GearCore};
#[allow(unused_imports)]
pub use input::{
    ButtonTesterState, TestButton, button_binding_label, button_slot_label_for,
    hid_code_from_keystroke, hid_keycode_name, keystroke_to_hid_binding,
};
#[allow(unused_imports)]
pub use snapshot::{
    Snapshot, battery_text, display_name, firmware_label, format_duration_compact,
    format_hours_number, format_num_hz, link_label, open_locales_folder, stage_led,
};
#[allow(unused_imports)]
pub use view::{GearAppView, open_or_focus_main_window};
#[allow(unused_imports)]
pub use write_queue::{WriteKey, WriteQueue, apply_command_to_devices, command_matches_devices};
