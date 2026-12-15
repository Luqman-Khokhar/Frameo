---
name: frameo-linux-build
description: Build, verify, install and troubleshoot Frameo release packages (.deb and AppImage) for Linux Mint. Use when asked to make a new build, package, release, version bump, or install the latest build.
---

# Linux Mint build (Tauri 2, tauri-cli 2.13)

Targets: `.deb` (preferred, ~3 MB) and `AppImage` (~80 MB, bundles WebKit), x64, X11 only. Output goes to `src-tauri/target/release/bundle/` (gitignored, never commit).

## 1. Pre-flight
```
cd ~/Projects/frameo-linux
git status --short          # must be clean; commit work first
git pull
sudo apt install ffmpeg pulseaudio-utils build-essential libx11-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev patchelf   # once
cd src-tauri && cargo test  # compress/trim/split engines, ~15 s, must pass
```

## 2. Version
Bump so installs upgrade cleanly (same version needs `--reinstall`). Edit `version` in BOTH `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, then:
```
git commit -am "chore: bump version to 0.7.0"
```
Use semver: patch = fixes, minor = new feature.

## 3. Build
```
cd src-tauri && cargo tauri build                   # deb + AppImage
cd src-tauri && cargo tauri build --bundles deb     # deb only
```
`beforeBuildCommand` runs `make -C native` so the capture helper is always fresh. Release build is LTO (6-9 min). First run downloads the GStreamer asset plugin (needed for video playback) and AppImage tooling, so it needs internet. Output:
- `target/release/bundle/deb/Frameo_<version>_amd64.deb`
- `target/release/bundle/appimage/Frameo_<version>_amd64.AppImage`

## 4. Verify the artifacts
```
dpkg -I src-tauri/target/release/bundle/deb/Frameo_*.deb   # Depends: ffmpeg, pulseaudio-utils, libx11-6 + webkit2gtk/gtk/appindicator
dpkg -c src-tauri/target/release/bundle/deb/Frameo_*.deb | grep -E "bin/frameo|bin/xcap|libgsttauriasset|Frameo.desktop"
```
The packaged capture helper is `/usr/lib/Frameo/bin/xcap` (`system::helper_path` reads the resource dir). If it is missing the app shows "Capture helper not built". Tray icons and window icons are embedded in the binary (`include_bytes!` of `assets/*.png`), so a release binary must be rebuilt after changing them.

## 5. Install / upgrade / remove
```
pkill ffmpeg                                   # stuck encoder, if any
sudo apt install ./src-tauri/target/release/bundle/deb/Frameo_<version>_amd64.deb
sudo apt install --reinstall ./src-tauri/target/release/bundle/deb/Frameo_*.deb   # unchanged version
sudo apt remove frameo
```
Installing does NOT restart a running Frameo: closing the window only hides it in the tray, so choose Quit from the tray menu (or `kill <pid>`), then open Frameo again. Confirm the new build is the one running by comparing `ps -o lstart= -p <pid>` with the install time.
AppImage: `chmod +x Frameo_*.AppImage && ./Frameo_*.AppImage`. It does not bundle ffmpeg or pulseaudio-utils.
After upgrading, toggle "Launch at login" off and on once so the autostart entry points at the new binary. User must log into the Cinnamon (X11) session.

## 6. Troubleshooting
- AppImage fails with `patchelf not found`: `sudo apt install patchelf`.
- `xcap.c` compile errors or `X11/Xlib.h` missing: `sudo apt install libx11-dev build-essential`.
- `downloading ... failed`: the first bundle needs internet; retry.
- Video does not play in the preview/trimmer: only the bundled build has the asset plugin; debug builds cannot play video.
- Meters flat right after install/launch: the PipeWire connection can time out at startup; relaunch.

## 7. After the build
Do not commit build output. Tagging (`git tag v0.7.0`), pushing, or uploading a GitHub release are outward-facing: ask the user first. Git identity and one-line commit rules are in the personal git-commit skill.
