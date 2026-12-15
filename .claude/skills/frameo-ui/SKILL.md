---
name: frameo-ui
description: Conventions for Frameo's renderer UI and IPC (plain HTML/CSS/JS, Tauri bridges, settings). Use when editing src/renderer/*, src-tauri/bridge/*, or adding settings/IPC channels.
---

# Renderer conventions

- No framework, no bundler: plain HTML + CSS + vanilla JS in `src/renderer/` (served by Tauri as `frontendDist`). Do not add a second styling system or packages.
- Palette: cream / olive / amber / charcoal. Reuse the CSS variables in `style.css`; no new raw colors without need. Light and dark themes (`settings.theme`) must both work.
- Windows: main (index.html), overlay (region select), toolbar (recording controls), countdown, editor and live ink (`paint/`), trim, onboard. Each gets a bridge script from `src-tauri/bridge/*.js`, injected with `initialization_script`, that defines the same globals the pages use (`window.frameo`, `ov`, `tb`, `ed`, `trim`, `live`, `lt`, `tour`) on top of `window.__TAURI_INTERNALS__.invoke` and `window.__TAURI__.event.listen` (`withGlobalTauri`). Pages never call Tauri directly.
- IPC: one `call` command in `src-tauri/src/main.rs` dispatches channel names (`state`, `settings:save`, `shot`, `rec:*`, `recents`, `item:*`, `compress:*`, `trim:*`, ...) and checks the calling window's label (a per-label channel allowlist). New channel = a match arm in `call` + the bridge method + the label allowlist; add the window to `capabilities/main.json` if it needs events. Raw binary payloads (editor image bytes) use dedicated commands (`editor_bytes/save/copy`). Backend -> page pushes are Tauri events (`emit_to`).
- CSP in each page must allow `connect-src 'self' ipc: http://ipc.localhost` (Tauri IPC) and, for media/images from disk, `asset: http://asset.localhost`.
- Settings: defaults and validation in `src-tauri/src/settings.rs` (nested keys shot/rec/audio/keys merge shallowly). Add new settings to `defaults()` and `sanitize` first.
- Accessibility: real buttons, visible focus, labels on inputs, icon-only controls get aria-label.
- Keep the toolbar's canary pixel intact (see frameo-capture).
