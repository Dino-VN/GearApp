# GearApp Blood

GearApp is implemented in Blood on branch `rust-to-blood`. The native UI, HID enumeration, device providers, packet codecs, settings panels, mouse renderer, and keyboard editor live under [`blood/`](/mnt/data/Projects/GearApp/blood).

## Build

Install Blood 0.0.22 or newer, the Blood UI native prerequisites, `hidapi` development files, and `libsodium` development files. On Linux, use `blood build gearapp.main -o gearapp` from `blood/`.

Use `./gearapp --demo` for the checked-in demo fixture. Use `./gearapp` to enumerate real HID devices. The app calls `hid_enumerate`, `hid_open_path`, `hid_read_timeout`, feature reports, and provider-specific packets directly from Blood.

Run `blood check` and `blood test --engine vm` from `blood/`. Native UI tests need a window host.

## Layout

- `blood/app` contains state, routing, native HID dispatch, preferences, and window setup.
- `blood/devices` contains USB discovery and mouse protocol codecs.
- `blood/providers/keyboard` contains keyboard protocol providers.
- `blood/models` contains encrypted GM3D loading, mesh decoding, CPU rendering, and picking.
- `blood/ui/mouse` and `blood/ui/keyboard` contain the studio panels.
- `blood/tests` contains protocol and UI tests.
