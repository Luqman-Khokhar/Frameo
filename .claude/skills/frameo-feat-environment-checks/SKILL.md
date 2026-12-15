---
name: frameo-feat-environment-checks
description: Environment detection and blocking feature: Wayland block, missing helper, missing ffmpeg, banners, status footer. Use when editing blocked()/err_info in src-tauri/src/actions.rs, probe in system.rs, or blockedReason in src/renderer/app.js.
---

# Environment checks

`system::probe` returns session, wayland (XDG_SESSION_TYPE), ffmpeg (spawn -version), helper (xcap found: packaged `<resource dir>/bin/xcap`, i.e. `/usr/lib/Frameo/bin/xcap` in the .deb, or dev `native/xcap` via CARGO_MANIFEST_DIR), audio devices. Cached in `AppState.env`, refreshed on the `state` channel and when the main window becomes visible.

`actions::blocked()`: wayland, helper, ffmpeg, busy (priority in that order). Capture actions return { error: reason }. `show_entry` skips the first-run tour when the system is blocked so the banner shows first.

Renderer `blockedReason()` builds banner text: Wayland (log out, pick Cinnamon X11), helper missing (run `make -C native`, needs libx11-dev), ffmpeg missing (apt install ffmpeg). The Go button is disabled and the footer shows "Capture unavailable" with a red dot.

Never loosen the Wayland block: Wayland cannot hide Frameo's windows from capture. Keep install instructions in banner text in sync with README.
