# GearApp Blood

GearApp is implemented in Blood on branch `v2`; the Rust version before it is on branch `v1`. The native UI, HID enumeration, device providers, packet codecs, settings panels, mouse renderer, and keyboard editor live under [`src/`](src).

## Build

Install Blood 0.0.22 or newer, the Blood UI native prerequisites, `hidapi` development files, and `libsodium` development files. On Linux, use `blood build gearapp.main -o gearapp`.

Use `./gearapp --demo` for the checked-in demo fixture. Use `./gearapp` to enumerate real HID devices. The app calls `hid_enumerate`, `hid_open_path`, `hid_read_timeout`, feature reports, and provider-specific packets directly from Blood.

Run `blood check` and `blood test --engine vm`. Native UI tests need a window host.

## Layout

- `src/app` contains state, routing, native HID dispatch, preferences, and window setup.
- `src/devices` contains USB discovery and mouse protocol codecs.
- `src/providers/keyboard` contains keyboard protocol providers.
- `src/models` contains encrypted GM3D loading, mesh decoding, CPU rendering, and picking.
- `src/ui/mouse` and `src/ui/keyboard` contain the studio panels.
- `native` contains the small C parts: title bar, tray, taskbar strip and first start.
- `tests` contains protocol and UI tests; some sit beside the code they test.
- `packaging` contains the installers. `packaging/windows/build-setup.ps1` builds the Windows one.
