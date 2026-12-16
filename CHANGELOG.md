# Changelog

## 0.8.0 (2026-12-16)
- New: annotate directly on the region overlay. Tools appear beside the selection; Ctrl+S, Enter or Save writes the file. **Mark up** (M) saves and opens the editor.
- New: click a window in the region overlay to select it.
- New: highlighter, numbered steps, pixelate and crop in the editor. The editor saves a copy, so the original (unpixelated) file stays in your folder.
- New: optional 3 or 5 second screenshot delay (Settings → Capture).
- Changed: region screenshots freeze the screen when the overlay opens; with a delay set, the countdown runs before you select.
- Fixed: the Annotate and Trim buttons in the main window did nothing.
- Fixed: the overlay's resize handles could appear in region screenshots.
- Fixed: screenshots with an odd width or height lost one pixel row or column.

## 0.7.0 (2026-12-15)
- Frameo now runs on Tauri (Rust + the system WebKitGTK) instead of Electron. Same features and settings file. Installed size drops from about 275 MB to 8.5 MB (3.2 MB .deb) and idle memory from about 246 MB to 173 MB.
- New: an AppImage build (about 149 MB, bundles WebKit and GStreamer) next to the .deb.
- New: first-run tour; touchpad-tap screenshots with a green dot in the tray icon when one is saved.
- Fixed: if the screen capture helper dies mid-recording, Frameo now stops and saves what was captured instead of recording a frozen picture over live audio.
- Fixed: quitting from the tray during a recording saves the video first.
- Fixed: live drawing no longer drifts down from where you draw.
- Fixed: audio level meters work for microphone, system audio and speaker output.
- Removed: Node/npm tooling and the Electron end-to-end tests. `cargo test` covers the compress, trim and split engines; capture is checked by hand on a real X11 desktop.

## 0.4.0 (2026-11-26)
- Trim & split videos: a new editor window with a video preview and a timeline. **Split** keeps one selected part; **Trim** removes one or more marked parts and joins the rest. Lossless and near-instant by default (cuts start on keyframes, roughly every 2 s for Frameo recordings); a Frame-accurate switch re-encodes for exact cut points. The original is never changed. Open it from the recording preview, the scissors icon on each recording in Recent, or "Trim a video…" for any video file. Keyboard: Space play/pause, arrows step a frame, I/O set start/end, R add a part, Delete remove it.
- One-click screenshot while recording: a camera button on the recording toolbar saves a screenshot of the recorded area instantly and silently (no preview, no notification, nothing drawn into the video); the button shows a green tick. The screenshot shortcut during a recording is silent too.
- Multi-screen: with 2+ displays a Screen picker appears (each display, plus All screens for full-screen captures). Full screen, region overlay, countdown, recording toolbar, live ink, and the editor window follow the chosen display; unplugging a display falls back to the primary. Single-display systems are unchanged.
- Recording: segments are written as fragmented mp4 (keyframe every 2 s, flushed to disk), so a crash or killed ffmpeg leaves a playable file missing at most the last ~2 s; stop remuxes to a normal faststart mp4.
- `npm run test:real`: end-to-end check on a real X11 desktop (screenshots, recording with audio, toolbar exclusion, live ink, annotate editor).

## 0.3.0 (2026-11-26)
- UI refinement: shared design tokens (accent, chrome, spacing, radii), yellow reserved for primary actions and the selected editor tool, consistent hover/pressed/disabled/focus states, thin themed scrollbars.
- Main window: denser Recording view so Recent gets more room, one-line recent rows with a clickable name, shorter times, `~` in the save path.
- Annotation editor: canvas now fills the available stage exactly (it left a gap before), no scrollbar feedback, grouped tool buttons, accent for the selected tool and Save.
- Settings: grouped rows with hairline separators; shortcuts show keycap badges, an editing state, in-app conflict detection and a confirmation toast.
- Compression is easier to find: one-click Medium / Low buttons with real size estimates in the recording preview, a visible Compress button and file size on every recording in Recent, a clearer "Compress a video…" button, and a drop hint in the empty state.
- Security: private 0700 temp dir for capture files; settings validated and written atomically; IPC restricted to the main window and to files Frameo manages.
- Recording: a dead ffmpeg or capture helper is detected and what was recorded is saved; quitting mid-recording stops and saves first.
- Electron 33 to 45.5.0; electron-builder 25 to 26.
- Microphone permission limited to the main window (audio only).
- Recent captures: recordings are probed once, thumbnails keyed by modification time and swept after 30 days, vanished files tolerated.
- Autostart entry works from a dev checkout.
- Tests: `npm test` runs everything; CI on GitHub Actions.

## 0.2.0
- Screenshot annotation editor (pen, line, arrow, rectangle, ellipse, text, pixel eraser, undo/redo).
- Draw on screen while recording; the ink stays in the recording.

## 0.1.0
- Screenshots (full, region, custom size), screen recording with pause/resume, system/mic/speaker audio, region overlay, recording toolbar kept out of captures, tray, global shortcuts, video compression.
