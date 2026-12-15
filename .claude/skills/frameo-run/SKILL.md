---
name: frameo-run
description: Build, run, test and package Frameo (Tauri screenshot/recorder for Linux X11). Use when asked to start the app, compile the native helper, run the tests, or build .deb/AppImage.
---

# Frameo build / run / test

System deps: `ffmpeg pulseaudio-utils build-essential libx11-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev patchelf`. Rust stable via rustup (`~/.cargo/bin/cargo`) and `cargo install tauri-cli --version "^2"`. X11 session only (Wayland blocked).

```
make -C native                     # native/xcap (gitignored); debug builds find it via CARGO_MANIFEST_DIR/../native/xcap
cd src-tauri && cargo build        # debug, ~30 s incremental -> target/debug/frameo
cd src-tauri && cargo test         # compress/trim/split engines on a generated clip (src/tests.rs, needs ffmpeg)
cd src-tauri && cargo tauri build  # release (LTO, 6-9 min) + bundles in target/release/bundle/
```

Run a test copy beside an installed Frameo: the single-instance plugin hands off to the running one, so use an isolated session and profile:
`dbus-run-session -- env HOME=<tmpdir> src-tauri/target/debug/frameo` (starts slowly, ~20 s). A temp HOME also keeps the user's `~/.config/frameo/settings.json` untouched and shows the first-run tour.

Debug builds cannot play video over `asset://` (the GStreamer asset plugin is only bundled by `cargo tauri build`); the installed .deb plays video fine.

The tray menu can be driven from a script over dbusmenu: object `/org/ayatana/NotificationItem/tray_icon_tray_app_main/Menu` on Frameo's unique bus name. Item ids change every recording tick, so read `GetLayout` and send `Event <id> clicked` in one go.

Notes: never commit `native/xcap` or `src-tauri/target/`.
