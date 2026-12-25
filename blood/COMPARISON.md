# Rust to Blood comparison

Work in progress. `main` holds the complete Rust app and stays the reference.

| Area | Rust app | Blood port | State |
|---|---|---|---|
| Shell | GPUI | `ui/kit`, `ui/shell` | Rewritten to match the Rust layout; not yet compared screen by screen |
| Mouse panels | 4 tools | `ui/mouse` | Simplified first version |
| Keyboard panels | Lighting, keymap, hall effect, advanced, performance | `ui/keyboard` | Simplified first version |
| Settings, dialogs, tour | Full | `ui/settings.blood`, `ui/modals` | Simplified; explainers and several dialogs are missing |
| 3D mouse | Encrypted GM3D models, CPU renderer | `models`, `ui/mouse/orbit.blood` | Ported; visual check pending |
| Mouse protocols | ATK, Logitech, MCHOSE | `devices` | Reworked with packet tests; not tested on hardware |
| Keyboard protocols | Akko, AULA, MCHOSE, Royal Kludge, Zuoya | `providers/keyboard` | First version; review against Rust pending; not tested on hardware |
| App services | Worker thread, settings, updater, autostart, tray | `app` | Mostly present; integration check pending, no tray |
| Platforms | macOS, Windows | Linux build only so far | macOS and Windows untested |
