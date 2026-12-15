# GearApp

A native cross-platform **Rust + GPUI** control center for **ATK / VXE / MAD R** gaming mice (macOS & Windows), inspired by Logitech G HUB and [ATK HUB](https://hub.atk.pro/).

## Features

- **Real HID Mouse Detection & Control** (`hidapi` + ATK COMPX protocol):
  - Auto-discovers connected ATK / VXE / MAD R mice & 1K/2K/4K/8K dongles (`VID 0x373B` / `0x3554`).
  - Resolves exact mouse model & sensor (`PAW3955 Master`, `PAW3950 Ultra`, `PAW3950`, `PAW3395`, `PAW3395 SE`, `Core 26K`, etc.) via `GetMouseCIDMID` (166 models included).
  - Live **Battery %**, **Voltage (V)**, **Charging status**, **Mouse / Receiver firmware versions**, and **Wireless sleep/wake** state.
  - Real EEPROM read/write controls:
    - **DPI Stages**: switch active stage & tune DPI (`±50`, `±200`, presets) per stage with sensor-accurate encoding.
    - **Polling Rate**: `125 / 250 / 500 / 1000 / 2000 / 4000 / 8000 Hz`.
    - **Onboard Profiles**: switch Profile 1–4 stored in mouse EEPROM.
    - **Motion Tuning**: Motion Sync, Ripple Control, Angle Snapping.
    - **Sensor & Power**: Lift-off Distance (LOD `0.7 / 1.0 / 2.0 mm`), Key Debounce (`0–12 ms`), Smart Sleep toggle & timeout.
  - Real-time listener for physical mouse DPI / polling / profile button presses (`ReportMouseStatus` `0x0A`).
- **Square-Tile Device Switcher**:
  - Clean 2-column square device cards with live battery badge, active DPI stage accent color, and connection type.
- **Background Tray Mode & Launch at Boot** (configurable in **Settings**):
  - Runs in the **macOS Menu Bar** or **Windows System Tray** when the window is closed so battery/charging/DPI notifications stay active 24/7.
  - Toggle **Launch at Boot** (macOS `LaunchAgents` / Windows `HKCU\...\Run`) and **Start minimized in tray on boot** (`--background`).
- **Native OS Notifications (macOS & Windows)**:
  - Automatic low-battery alerts at **20%**, **15%**, **10%**, and **1%**.
  - Charging transitions (**Charging started**, **Fully charged 100%**, **Unplugged**).
  - **DPI change notifications** (both in-app and via physical mouse DPI button).
- **GitHub Releases Auto-Update & Installers**:
  - Automatically checks `Dino-VN/GearApp` GitHub Releases and supports 1-click download, install & restart.
  - Automated GitHub Actions builds macOS `.dmg` (Apple Silicon + Intel) and Windows Inno Setup `.exe` installers on every `v*` tag.

## Run Locally

Install Rust 1.92+, then run:

```bash
# macOS (recommended when repo is on an NTFS/external volume)
sh run-local.sh

# Windows / standard APFS
cargo run
```

### CLI Options

```bash
# Inspect connected ATK HID mice, battery, firmware, and DPI stages
sh run-local.sh -- --probe

# Start silently in the Menu Bar / System Tray
sh run-local.sh -- --background
```

## Release & Auto-Update

Push a version tag to build installers for macOS (`.dmg`) and Windows (`setup.exe`) plus auto-updater archives automatically via GitHub Actions:

```bash
git tag v0.1.0
git push origin v0.1.0
```

## macOS Permission Note (Input Monitoring)

ATK 8K dongles expose a composite HID interface (`0xFF04` vendor control + mouse/consumer usages). On macOS, opening that HID interface requires **Input Monitoring** permission (`0xE00002E2` if disabled):

1. Open **System Settings → Privacy & Security → Input Monitoring** (or click **Grant Input Monitoring** inside GearApp).
2. Enable **GearApp** (or your Terminal app when running via `cargo run`).
3. Restart GearApp — your ATK mouse connects automatically.

## Architecture

- `src/main.rs` — GPUI UI, app-level `GearCore` state, square-tile device switcher, and Settings screen.
- `src/hid_worker.rs` — Non-blocking background HID polling, hot-plug rescan, and command worker.
- `src/drivers/mod.rs` — Extensible `MouseDriver` trait and discovery registry.
- `src/drivers/compx.rs` — Real ATK / VXE COMPX HID protocol (`Report ID 0x08`, checksum, EEPROM read-modify-write, `0x0A` live events).
- `src/models.rs` — 166 ATK / VXE / MAD R CID/MID model specs and per-sensor DPI codecs.
- `src/settings.rs` — Persistent JSON settings store.
- `src/autostart.rs` — Native macOS `LaunchAgents` & Windows `HKCU\...\Run` startup registration.
- `src/tray.rs` — Native Menu Bar (macOS) & System Tray (Windows) icon and menu.
- `src/updater.rs` — GitHub Releases auto-updater (`Dino-VN/GearApp`).
- `packaging/` — macOS `.dmg` bundler and Windows Inno Setup `.iss` installer.
