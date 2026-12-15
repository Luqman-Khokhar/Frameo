---
name: frameo-feat-trim
description: Video trim/split feature: Split (keep one range) and Trim (remove ranges), lossless vs frame-accurate export, the trim window and its channels. Use when editing src-tauri/src/videocut.rs, the trim half of windows.rs, src/renderer/trim/*, bridge/trim.js, or the trim entry points in main.rs and app.js.
---

# Trim & split

- Terminology (the user's): **Split** = keep ONE selected range, drop the rest. **Trim** = remove one or more ranges, join the rest.
- `videocut.rs` is pure Rust (no Tauri), sharing `ffjob.rs` with compress: `keep_segments(duration, mode, ranges)` (pure), `plan(info, keep, precise, keyframes)`, `plan_json`, `run(info, plan, mode, out_dir, cancel, on_progress)`, `preflight`, `keyframes(file)`. Tested by `cargo test` (`tests.rs`).
- Lossless = stream copy, each segment START snaps forward to the next keyframe (no unwanted pre-roll); precise = re-encode (x264/aac, or vp9/opus for webm). Seek placement matters: input seeking (`-ss` before `-i`) for mp4 copy and all re-encodes; **output seeking for webm/mkv stream copy**. Segments are joined with the concat demuxer. Never overwrites (`ffjob::unique_name`), never touches the source.
- Window: `windows::open_trim` (label `trim`, decorated, min 720x500, bridge `bridge/trim.js` = `window.trim`). The file path lives in Rust (`TR` state); the renderer never sends a path for export. Channels `trim:plan|export|cancel|reveal|open-result|close` are allowed only from the `trim` window label. Events to the window: `info` (with `path`; the bridge turns it into an asset URL), `keys`, `reset`, `progress`, `done`. Video plays over the asset protocol (GStreamer plugin bundled in release builds only; debug builds show a black player).
- `trim:open` (main window): path validated with `items::video_path`; output beside the source only if the user picked it or Frameo manages it (`picked` / `item_path`), else `compressDir`. Recording blocks opening; a running export blocks recording (`'compressing'`); quitting cancels it. `recents-changed` refreshes the list after an export. `windows::hide_others` keeps the window out of captures.
- Tests: `cargo test` covers the engine (lossless trim, frame-accurate split); the window and entry points are checked by hand on the real desktop.
