//! Shared OS-level HID transport helpers reused across hardware providers.
//!
//! Layer 1 support module: depends only on `hidapi` and `super::BlockedDevice`.
//! Holds genuinely cross-provider HID utilities (permission-error classification,
//! blocked-device deduplication, zero-open topology fingerprinting, and macOS
//! Input Monitoring access request).

use hidapi::HidApi;

use super::BlockedDevice;

/// Return `true` when a `hidapi` / OS error message indicates missing HID / Input Monitoring
/// permissions rather than a transient I/O or protocol mismatch error.
pub fn is_permission_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("not permitted")
        || lower.contains("permission")
        || lower.contains("privilege")
        || lower.contains("denied")
        || lower.contains("0xe00002e2")
        || lower.contains("0xe00002c1")
        || lower.contains("0xe00002c5")
}

/// Remove entries from `blocked` whose `(vendor_id, product_id)` was cleanly opened by
/// at least one driver in `opened_vid_pids`.
pub fn retain_unopened_blocked(blocked: &mut Vec<BlockedDevice>, opened_vid_pids: &[(u16, u16)]) {
    blocked.retain(|b| !opened_vid_pids.contains(&(b.vendor_id, b.product_id)));
}

/// Lightweight sorted fingerprint of all currently enumerated HID interfaces whose
/// USB Vendor ID matches `include_vid`. Opens zero device handles and sends zero
/// USB packets, making hot-plug change detection safe and virtually free.
pub fn hid_topology_signature(
    api: &HidApi,
    mut include_vid: impl FnMut(u16) -> bool,
) -> Vec<(u16, u16, u16, u16, String)> {
    let mut sig: Vec<(u16, u16, u16, u16, String)> = api
        .device_list()
        .filter(|info| include_vid(info.vendor_id()))
        .map(|info| {
            (
                info.vendor_id(),
                info.product_id(),
                info.usage_page(),
                info.usage(),
                info.path().to_string_lossy().into_owned(),
            )
        })
        .collect();
    sig.sort();
    sig
}

/// Request macOS Input Monitoring permission via the official IOKit API and open
/// System Settings → Privacy & Security → Input Monitoring.
#[cfg(target_os = "macos")]
pub fn request_hid_permission_macos() {
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDRequestAccess(request_type: u32) -> bool;
    }
    // kIOHIDRequestTypeListenEvent = 1
    unsafe {
        let _ = IOHIDRequestAccess(1);
    }
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent")
        .spawn();
}

#[cfg(not(target_os = "macos"))]
pub fn request_hid_permission_macos() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_error_detector_covers_macos_and_windows_diagnostics() {
        assert!(is_permission_error("IOHIDDeviceOpen failed: 0xE00002E2"));
        assert!(is_permission_error("IOHIDDeviceOpen failed: 0xe00002c1"));
        assert!(is_permission_error("IOHIDDeviceOpen failed: 0xE00002C5"));
        assert!(is_permission_error("Operation not permitted"));
        assert!(is_permission_error("Access is denied."));
        assert!(is_permission_error("Insufficient privilege"));
        assert!(is_permission_error("Permission failure opening HID"));
        assert!(!is_permission_error(
            "Device timed out waiting for response"
        ));
        assert!(!is_permission_error("Invalid report descriptor"));
    }

    #[test]
    fn retain_unopened_blocked_drops_opened_vid_pid_pairs_only() {
        let mut blocked = vec![
            BlockedDevice {
                product_name: "Opened Mouse".into(),
                vendor_id: 0x373B,
                product_id: 0x11E4,
                protocol: "ATK COMPX HID",
                reason: "busy".into(),
                is_permission_error: false,
            },
            BlockedDevice {
                product_name: "Blocked Keyboard".into(),
                vendor_id: 0x3151,
                product_id: 0x5009,
                protocol: "Akko / MonsGeek HID",
                reason: "not permitted".into(),
                is_permission_error: true,
            },
        ];

        retain_unopened_blocked(&mut blocked, &[(0x373B, 0x11E4)]);
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].vendor_id, 0x3151);
        assert_eq!(blocked[0].product_id, 0x5009);
    }
}
