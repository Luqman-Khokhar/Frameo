---
name: frameo-feat-recording
description: Screen recording feature: start with countdown, clean base snapshot, toolbar check, pause/resume segments, stop and concat, formats and quality, quit while recording. Use when editing src-tauri/src/recording.rs, recorder.rs, or quit() in main.rs.
---

# Recording

`recording::start(rect)`: blocked check -> hide main (and editor/trim/onboard via `windows::hide_others`) -> countdown (`cd`) -> clean base snapshot (all Frameo windows hidden) -> create toolbar, wait for page load + ~120 ms, `toolbar_visible` canary check (fallback to tray mode with notice) -> `recorder::start` with rect, base, fps, quality, vid, dir, audio sources -> tray icon becomes recording, 500 ms ticker (`start_ticker`).

`recorder.rs`: each segment = xcap `--stream --fps N` piped into ffmpeg stdin (rawvideo bgr0). Video: mp4 libx264 veryfast crf by quality (Low 28, Medium 23, High 19), pix_fmt yuv420p, fragmented mp4 (a keyframe every 2 s) so a killed ffmpeg still leaves a playable file; webm libvpx-vp9 crf+10 realtime. Audio via pulse inputs, multiple sources mixed with amix (normalize=0), aac 160k or opus 128k. Pause ends the segment (helper SIGTERM, then ffmpeg SIGINT, SIGKILL after 6 s); resume starts a new one. Stop remuxes a single segment to a faststart mp4 or concatenates several with the concat demuxer `-c copy` into `Recording <stamp>.<ext>`. Elapsed time sums segment durations.

Controls: toolbar, tray menu (Pause/Resume, Stop), shortcuts rec (toggle) and pause. `recording::stop` (single-flight via `stop_lock`) closes the toolbar, restores the tray, removes the base file, shows main with a preview of the new file.

Failure/quit paths: a dead capture helper ends the recording and saves what exists (see frameo-capture). Tray **Quit** calls `main::quit`, which stops and saves the recording BEFORE exiting (`app.exit()` cannot be held back from `ExitRequested`, and stopping closes the toolbar, the last window, so `ExitRequested` is held off while the save runs).

Rules: rect must be even-sized; never start recording if the toolbar is visible in the capture without moving controls to the tray; clean temp files (`capture::tmp()` under a private per-pid dir).

- Screenshots taken while recording never call `notify()` (a shell notification would be drawn into the video); feedback goes to the toolbar tick (`shot_feedback`) or a tray menu label in tray mode.
- Multi-screen: `displays.rs` resolves the Screen setting to a display and a full-screen rect (None = whole X root). Toolbar, countdown, overlay and live ink follow the chosen display.
- Live drawing while recording: `recording::paint_toggle` (see frameo-screen-toolbar) and `live.rs`.
