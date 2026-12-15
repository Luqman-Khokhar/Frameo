---
name: frameo-capture
description: Architecture and invariants of Frameo's capture pipeline (xcap helper, ffmpeg, toolbar exclusion canary). Use before editing src-tauri/src/capture.rs, recorder.rs, recording.rs, native/xcap.c, or toolbar/recording logic.
---

# Capture pipeline

- `native/xcap.c` grabs the X root window and rebuilds pixels under Frameo's own windows (matched by `--pid` / `--class frameo`) from a clean base snapshot (`--save-base`, `--base`). Modes: `--once <file>` (one raw bgr0 frame) and `--stream --fps N` (raw frames on stdout).
- `src-tauri/src/capture.rs`: `Rect`/`Geo`, `tmp()` (private 0700 per-process dir `frameo-<pid>-…`), `grab_once`, `screenshot` (raw -> ffmpeg -> png/jpg/webp), `excl_args`, `region_args`, `unique_path`, `sweep_stale_tmp`/`cleanup_tmp`.
- `src-tauri/src/recorder.rs`: segments; xcap `--stream` stdout is piped straight into ffmpeg stdin (no copy through Frameo); pause ends a segment, stop concat-copies them. `recording.rs` owns the flow (countdown, toolbar, ticker). Audio sources: `recording::audio_sources`.
- Rect sizes must be even (`Rect::even()`); encoders need even dimensions.
- Toolbar canary: pixel #252421 at left 117 / top 2 of the toolbar. `recording::toolbar_visible` scans a fresh frame for it; if found before recording, the toolbar closes and controls move to the tray. Never record with controls visible.
- Env overrides `FRAMEO_TEST_PID` / `FRAMEO_TEST_CLASS` (in `excl_args`) exist only for the negative-control test. Do not use otherwise.
- Live ink: the overlay window titled `capture::KEEP_TITLE` ("Frameo ink overlay", `live.rs`) is passed to xcap via `--keep-title`, so it is NOT excluded and is redrawn over repaired areas (toolbar/palette stay excluded). Never give another Frameo window that title.
- Helper death: the recorder's watcher thread watches both xcap and ffmpeg. If xcap dies, ffmpeg gets SIGINT (otherwise audio inputs keep it running over a frozen picture), the partial recording is saved and a notification is shown.

# Invariants
- Clean base snapshot is taken BEFORE any Frameo window is shown (other windows are hidden via `windows::hide_others`).
- Wayland: block capture, show banner.
- Keep ffmpeg args and stream piping order intact unless fixing a verified bug. `cargo test` covers only the compress/trim engines; verify capture changes on the real X11 desktop (screenshot, region, recording with pause/resume, toolbar camera, canary absent from the video).
