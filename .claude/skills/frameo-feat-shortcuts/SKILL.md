---
name: frameo-feat-shortcuts
description: Global keyboard shortcuts feature: defaults, registration, rebinding UI, conflict handling. Use when editing keys.rs, keys in settings.rs, or the Shortcuts tab/keydown handler in src/renderer/app.js.
---

# Shortcuts

Defaults (`settings::defaults().keys`): shotFull Control+Alt+1, shotRegion Control+Alt+2, rec Control+Alt+3 (toggle start/stop), pause Control+Alt+P, plus the live-drawing key `paint` (check `defaults()` for the current value).

`keys::register(app)` (tauri-plugin-global-shortcut): unregisters all, registers each key, returns the labels that failed (taken by another app). Called on startup and after any `keys` patch in `settings:save`, which returns `failedKeys` to the renderer. `settings::key_ok` validates accelerator strings (modifier required).

Rebind UI: Settings -> Shortcuts, `key-edit` sets `S.editKey`; document keydown builds the accelerator (Control/Alt/Shift/Super + key; arrows trimmed, Space named). Requires at least one modifier. Esc cancels. After save, if `failedKeys` is non-empty show "already used by another app".

The tray menu shows the accelerators as display-only labels. Shortcuts stay active while hidden in the tray and during recording. New shortcut = add default + `key_ok`, register in `keys.rs`, route in `actions::key`, add a row in the keys list, add a tray label.
