---
name: frameo-feat-audio
description: Audio feature: system audio, microphone, speaker output sources, device probing via pactl, live level meters. Use when editing audioRows/meters in src/renderer/app.js, audio_sources in src-tauri/src/recording.rs, probe in system.rs, or meters.rs.
---

# Audio

Probe (`system::probe`): `pactl -f json list sinks|sources` (fallback to `list short`), default sink via `pactl get-default-sink`. Mics = sources that are not monitors. `audioOk` = at least one sink.

Toggles (settings.audio): `sys`, `mic`, `spk`. Shown only in Recording mode (`audioRows`); unavailable rows are disabled with reason text. `sys` and `spk` on the same device are captured once ("Same device as System audio").

`recording::audio_sources`: sys -> `<defaultSink>.monitor`; spk -> `<chosen sink || default>.monitor` (deduped); mic -> chosen mic if still present else first mic. The list feeds ffmpeg pulse inputs (`recorder.rs`).

Devices chosen in Settings -> Audio (`mic`, `sink`). Names persisted are pulse source/sink names.

Live meters (`syncMeters`/`tickMeters` in app.js, 10-bar meter): the page calls getUserMedia for each switched-on row and matches the device by label ("Monitor of <sink description>"). WebKitGTK ships media streams off and lists microphones only, so:
- `allow_mic_meters` (main.rs) enables media streams on the main webview and grants audio-only requests; camera requests are denied.
- Sink monitors are not listed by WebKit: `bridge/main.js` overrides `enumerateDevices`/`getUserMedia` to add synthetic "Monitor of <description>" inputs. `meters.rs` runs `parec -d <sink>.monitor` (8 kHz mono, max 4 at once) and emits `meter` {id, v} peaks that drive a gain on a silent oscillator stream. Channels `meter:monitors|start|stop`; `meters::stop_all` on exit.
Meters follow system volume, like Chromium's. If the PipeWire connection times out right after launch, meters can stay flat until a relaunch.
