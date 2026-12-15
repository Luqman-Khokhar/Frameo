---
name: frameo-feat-tray
description: System tray feature: tray icon states, context menu, close-to-tray, single instance, hidden launch, quit. Use when editing tray.rs or lifecycle code (run loop, show_entry, quit) in src-tauri/src/main.rs.
---

# Tray

`tray.rs`. Icons are `assets/tray-*.png` embedded with `include_bytes!` (rebuild the binary after changing them): idle `tray-{white,black}`, recording `tray-rec-*`, saved `tray-saved-*` (green centre dot, shown 4 s after a quiet touchpad-tap screenshot via `tray::saved`). White glyph on a dark GTK theme, black on light (`tray::set_dark`, refreshed when the theme changes). Left click opens the menu (SNI/appindicator; object `tray_icon_tray_app_main`).

Menu (`menu()`, rebuilt on state change and every 500 ms while recording; item ids change each rebuild): idle = Capture screen, Capture region…, Record screen; recording = status line "Recording/Paused mm:ss" (disabled), Pause/Resume, Stop recording; a "Screenshot saved" line for 2.5 s after quiet shots; always Open Frameo (`show_entry`) and Quit (`main::quit`, which saves a running recording first).

Close behaviour: closing the main window hides it when `settings.tray` is true (run-loop `CloseRequested`), otherwise the last window closing exits. `--hidden` argv starts without a window (autostart). tauri-plugin-single-instance (registered first): a second launch calls `show_entry`. `QUITTING` stops close-to-tray during quit. Tray mode is also the fallback control surface when the toolbar cannot be hidden from capture. Installing a new .deb does not restart a running instance: Quit from the tray, then reopen.
