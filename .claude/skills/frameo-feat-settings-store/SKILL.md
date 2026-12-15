---
name: frameo-feat-settings-store
description: Settings persistence feature: settings.json, defaults, merge rules, autostart desktop entry, theme. Use when adding or changing settings in src-tauri/src/settings.rs or settings:save in main.rs.
---

# Settings store

`src-tauri/src/settings.rs`: file `~/.config/frameo/settings.json` (the same file the old Electron build used). `load()` merges `defaults()` with the file (nested shot/rec/audio/keys merged one level); `sanitize` validates every key by type/range (unknown keys dropped); `save(patch)` merges, writes atomically, and keeps a `.bad` backup of an unreadable file. Defaults: saveDir ~/Pictures/Frameo, theme light, img png, vid mp4, quality High, fps 30, dim 42, cd 3, badge/ratios/tray on, launch off, tapShot 4, onboarded false, shot/rec 1280x720, audio sys on, keys (see frameo-feat-shortcuts).

Channel `settings:save` (`call` in main.rs) returns { settings, failedKeys, gesture }. Side effects: `launch` change writes/removes `~/.config/autostart/frameo.desktop` (`set_autostart`: Exec uses APPIMAGE or current_exe with `--hidden`); `keys` change re-registers shortcuts and rebuilds the tray; `tapShot` change restarts the gesture listener.

Theme: body class light/dark set in `render()`; both themes must work. The tray and window icons follow the GTK theme, not this setting. To test without touching the real profile, run with a temp `HOME` (also shows the first-run tour).
