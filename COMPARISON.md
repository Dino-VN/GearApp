# Rust to Blood comparison

Work in progress. `main` holds the complete Rust app and stays the reference.

| Area | Rust app | Blood port | State |
|---|---|---|---|
| Shell | GPUI | `src/ui/kit`, `src/ui/shell` | Compared screen by screen on Windows; own title bar on Windows (dragging and snapping not tested by hand) |
| Animations | Few | `src/ui/kit/controls.blood`, `src/ui/shell/shell.blood` | New here: pages, board size, dialogs, theme, selection and the 3D camera move with springs; hover colours change at once (the engine cannot fade them) |
| Mouse panels | 4 tools | `src/ui/mouse` | Compared with Rust in demo mode. New here: functions of buttons wait for "Apply" on that page (everything else is written at once), and shortcuts are picked on a picture of a keyboard |
| Keyboard panels | Lighting, keymap, hall effect, advanced, performance | `src/ui/keyboard` | Compared with Rust in demo mode; short windows use tighter gaps so nothing overlaps. New here: functions of keys wait for "Apply" on that page (everything else is written at once); new key picker and lighting page. Writing through "Apply" not tried on hardware |
| Settings, dialogs, tour | Full | `src/ui/settings.blood`, `src/ui/modals` | All tabs, explainers and tour steps ported |
| 3D mouse | Encrypted GM3D models, CPU renderer | `src/models`, `src/ui/mouse/orbit.blood` | Ported and compared |
| Mouse protocols | ATK, Logitech, MCHOSE | `src/devices` | Reworked with packet tests; not tested on hardware |
| Keyboard protocols | Akko, AULA, MCHOSE, Royal Kludge, Zuoya | `src/providers/keyboard` | Akko/MonsGeek: cable and receivers, reading checked on a MOD 007B V3 HE, writing only against a simulated keyboard. AULA F-series, S75 Pro and all 18 MCHOSE models: cable and receivers, key layouts, full read-back (the S75 Pro firmware only reports key colours, and those only on the cable); checked against simulated keyboards, not on hardware. Royal Kludge and Zuoya: first version, not tested on hardware |
| App services | Worker thread, settings, updater, autostart, tray | `src/app`, `native` | Windows: tray, battery strip on the taskbar (not in Rust; switches in Settings for showing it and for the left or right side; a "···" button and panel for the rest, devices dragged into order or put away, also by right-click; not tried on a real Windows 10 or with a taskbar that hides itself), guided first start on the desktop (not in Rust), bringing the running app to the front, notifications, background start and single instance checked in the running app; autostart checked against a test registry key, not by logging in. macOS: started on GitHub in demo mode and as a first start, on Apple silicon and Intel; the menu bar item shows, its panel and the later steps of the first start were never tried. Linux has no tray, so closing quits |
| Platforms | macOS, Windows | Linux, Windows | Windows runs with real devices; macOS starts, without devices so far |
