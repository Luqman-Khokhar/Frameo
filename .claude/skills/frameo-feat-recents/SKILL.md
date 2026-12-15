---
name: frameo-feat-recents
description: Recent captures feature: listing, thumbnails, durations, open/reveal/copy/delete. Use when editing src-tauri/src/items.rs, the item:* channels in main.rs, or recentHtml in src/renderer/app.js.
---

# Recents

`items::recents`: reads `settings.saveDir`, keeps files matching `^(Screenshot|Recording) .*\.(png|jpg|webp|mp4|webm)$`, sorts by mtime desc, top 12, maps through `item_for` (concurrently, JoinSet).

`item_for(file)` -> { path, name, kind (rec if name starts "Recording "), mtime, bytes, dur, thumb }. Screenshot thumb: `image` crate resize to 112 px, data URL. Recording thumb: ffmpeg frame at 0.3 s scaled to 112 px cached in `~/.config/frameo/thumbs` (swept at startup by `sweep_thumbs`); duration via ffprobe. Thumbnails are optional (errors swallowed).

UI: rows with thumbnail button (opens preview), name, meta line ("Recording · mm:ss · Today, 3:04 PM" / "Screenshot · ..."), actions Open, Reveal, Delete. Header has "Compress a video…" and "Open folder". Recording rows have a Compress action. Empty state suggests the region shortcut. Refreshed on capture, folder change, delete, `recents-changed`, and window becoming visible.

Channels (`call` in main.rs): `item:delete` (`trash` crate, returns bool), `item:reveal`/`item:open` (opener plugin), `item:copy` (image -> clipboard plugin), `item:saveAs`, `item:copyPath`, `dir:choose`. Paths from the renderer are validated with `items::item_path`/`real_of` (must be a saved capture in saveDir). File naming must stay "Screenshot ..." / "Recording ..." or items disappear from the list.
