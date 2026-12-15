---
name: frameo-feat-screenshot
description: Screenshot feature: full screen, region, custom size capture, file naming and formats. Use when editing do_screenshot/region_screenshot in src-tauri/src/actions.rs or screenshot() in capture.rs.
---

# Screenshot

Entry points: main window Go button (`shot` channel), tray "Capture screen" / "Capture region…", global shortcuts shotFull / shotRegion, touchpad tap (`gestures.rs`, quiet mode: no window, path copied to clipboard, tray green dot via `tray::saved`).

Flow (`actions::do_screenshot(rect, quiet)`): check `blocked()` (wayland/helper/ffmpeg/busy) -> hide main and other Frameo windows and wait 450 ms (WM fade) unless a recording is active -> `capture::screenshot`: xcap `--once` raw frame (with `--base` if recording) -> ffmpeg converts bgr0 raw to png/jpg (q 2)/webp (quality 92) -> file `Screenshot YYYY-MM-DD HH-MM-SS.ext` (`unique_path` adds " (2)") in `settings.saveDir` -> `items::item_for` builds the item -> show main + emit `captured` (or a desktop notification when not recording). `editAfterShot` opens the annotate editor on the new file.

Region flow: `region_screenshot` opens the overlay with confirm "Capture", then `do_screenshot(rect)`. Cancel restores the main window.

During a recording, screenshots reuse that recording's clean base snapshot (`rec_base`); the main window stays untouched.

Errors: `err_info` classifies save errors (EACCES, EROFS, ENOSPC...) vs capture errors; the main window shows a banner. The `busy` flag blocks concurrent captures.

- "Full screen" means the display chosen in the Screen picker (`displays::current`), or the whole desktop for All screens. Verify by hand on the real desktop (full, region, Esc-cancel) after changing this flow.
