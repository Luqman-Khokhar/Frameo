---
name: frameo-feat-compress
description: Video compression feature: Medium/Low copies via two-pass x264, compress modal, entry points, output folder. Use when editing src-tauri/src/compress.rs, ffjob.rs, the compress channels in main.rs, or the compress modal in src/renderer/app.js.
---

# Video compression

Goal: make big recordings (or any video) small enough to send. Options: Original, Medium (~50% size, max 1080p, 30 fps, AAC 96k), Low (~20% size, max 720p, 24 fps, AAC 64k mono). Output is always H.264 + AAC MP4 with faststart. No trim, no hardware encoders.

## Engine (`compress.rs` + shared `ffjob.rs`)
- `probe(file)`: ffprobe -> `Info` (duration, bytes, w/h, fps, has_audio).
- `plan(info, key)`: target bytes = bytes x factor; video kbps = target*8/duration*0.96 - audio kbps. Walks resolution down 1080/720/480/360 until bitrate >= floor (600/350/200/120 kbps). Err(reason) when too short/small or too long to fit.
- `run(info, plan, out_dir, cancel, on_progress)`: two-pass x264 (preset medium) into a temp dir; pass 1 = 40% of progress, pass 2 = 60%, parsed from `-progress`. If the result is >5% over target, redo once at a lower bitrate. Output moved into out_dir (copy+rename fallback), temp dir always removed. Both passes use `-fps_mode cfr` (mismatched frame counts hang pass 2). `ffjob::ff` has a 30 s no-progress watchdog that kills a stuck ffmpeg; any two-pass failure also falls back to single-pass once (test hook: `FRAMEO_TEST_FAIL_2PASS`). `ffjob::Cancel` = SIGTERM then hard kill.
- `ffjob::preflight` checks free disk (statvfs); `ffjob::unique_name`/`place` never overwrite. Name: `<name> (medium|low).mp4`, strips an old suffix.

## Channels (`call` in main.rs)
`compress:probe` (info + plans for medium/low), `compress:start(file, key, replaceOriginal)`, `compress:cancel`, `compress:pick` (file dialog). Events to main: `compress:progress`, `compress:done`. One job at a time (`AppState.compress_job`); refused while recording; starting a recording is refused while compressing or a trim export runs (`error:'compressing'`). Quitting cancels the job.

## Rules
- Never overwrite the source. A fresh recording (preview opened right after stopping) + Medium/Low = compressed copy saved and the original moved to Trash (`replaceOriginal`, only if Frameo manages or the user picked the file); anything else keeps the original.
- Output folder = `settings.compressDir` (default ~/Downloads), changeable in the modal and Settings -> Capture. Recents only scans saveDir, so compressed files are not listed there.
- UI: `#compress` modal (probing, idle, running, done, error). Entry points: preview "Compress", recents row icon, "Compress a video…" in the Recent header, drag and drop a video onto the window (native drop paths mapped by bridge/main.js `pathFor`).
- Tests: `cargo test` (`tests.rs::compress_and_cut`: size within band, cancel, cleanup).
