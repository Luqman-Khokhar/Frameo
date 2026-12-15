---
name: frameo-screen-toolbar
description: Floating recording toolbar screen (timer, pause/resume, stop, hidden canary pixel). Use when editing src/renderer/toolbar.html, bridge/toolbar.js, or create_toolbar/close_toolbar/paint_toggle/start_ticker in src-tauri/src/recording.rs.
---

# Recording toolbar

308x44 pill window (`TB_W`/`TB_H` in recording.rs), built by `open_floating`: frameless, transparent, always-on-top, non-focusable, skip taskbar, size pinned with `lock_size` before page load. Placed bottom-center of the work area (-28 px). Bridge `src-tauri/bridge/toolbar.js` exposes `tb.pause`, `tb.shot`, `tb.ink`, `tb.paint`, `tb.stop`, `tb.onTick`, `tb.onShot`, `tb.onPaint`, `tb.onCount`.

Contents: drag grip, pulsing amber dot (hollow when paused), timer mm:ss (h:mm:ss over an hour), "PAUSED" label, pause/resume button (icon + aria-label swap), stop button. Dragging uses the window manager: the bridge captures pointerdown on `.bar` (not on buttons) and sends `toolbar:drag` -> `start_dragging` (WebKit's screenX/Y are off by the GTK frame extents, so manual moves jump). `tb.move` is a no-op.

Updates: Rust emits `tick` {ms, paused} every 500 ms while recording and immediately on pause/resume. Buttons send `toolbar:pause` / `toolbar:stop` / `toolbar:shot`; the pencil sends `paint:toggle` (`paint_toggle` grows the window by the palette height 88 + 6 px, up or down depending on screen half, and `live.rs` draws on screen).

## Canary (critical)
`.canary` 4x4 px, color #252421 at left 117 / top 2. `recording::toolbar_visible` scans for that exact color in a test frame. Do not move, recolor, or remove it; if bar background changes keep canary exactly 1 unit off. If found in capture, toolbar is destroyed and controls fall back to tray (`rec_mode = tray`).

- Toolbar width is 308 px (`TB_W` in recording.rs and the .bar/.panel widths in toolbar.html). It has a camera button (`#shot`, IPC `toolbar:shot`): saves a screenshot of the recorded area via `do_screenshot(rec_rect)` and shows a green tick (`shot` event from Rust). The canary pixel stays at left:117px;top:2px.
