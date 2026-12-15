---
name: frameo-screen-countdown
description: Recording countdown screen (3/5 second circular number before recording). Use when editing src/renderer/countdown.html or countdown() in src-tauri/src/recording.rs.
---

# Countdown

`recording::countdown(n)` opens a 220x220 transparent always-on-top non-focusable window (`open_floating`, bridge `bridge/toolbar.js`, uses `tb.onCount`) centered on the chosen display, loads `countdown.html`. It emits `count` i each second from n to 1, then destroys the window and waits 300 ms so the WM finishes fading it before the clean base snapshot.

Setting: `cd` in settings (0 = off, 3, 5). When 0, start waits 450 ms instead. If the window is destroyed mid-count, `countdown` returns false and the start returns { cancelled: true } and shows the main window.

Visual: charcoal circle with large number, caption "Recording starts…". The countdown window must be gone before the base snapshot is taken, otherwise it would be baked into the clean base.
