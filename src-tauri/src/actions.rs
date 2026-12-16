// Capture actions shared by the main window, tray, global shortcuts and the touchpad gesture. Port of the capture section of src/main.js.
// Recording lands in phase 4; the editor (edit after shot) in phase 5.
use crate::{capture::{self, Rect}, displays, items, settings, show_main, tray, AppState};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::atomic::Ordering, time::Duration};
use tauri::{webview::PageLoadEvent, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;

const BRIDGE_OVERLAY: &str = include_str!("../bridge/overlay.js");

/* (active, paused, elapsed ms) of the current recording. */
pub fn rec_status(_app: &AppHandle) -> (bool, bool, u64) { crate::recorder::status() }

pub fn notify(title: &str, body: &str) { let _ = std::process::Command::new("notify-send").args(["-a", "Frameo", "-i", "frameo", title, body]).spawn(); }
pub fn to_main(app: &AppHandle, ch: &str, payload: Value) { let _ = app.emit_to("main", ch, payload); }
fn main_visible(app: &AppHandle) -> bool { app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false)) }
pub fn hide_main(app: &AppHandle) { if let Some(w) = app.get_webview_window("main") { let _ = w.hide(); } }

/* A blocked system (Wayland, no helper, no ffmpeg) or a capture already running. */
pub fn blocked(app: &AppHandle) -> Option<&'static str> {
    let st = app.state::<AppState>();
    let env = st.env.lock().unwrap();
    if env["wayland"] == true { Some("wayland") } else if env["helper"] == false { Some("helper") } else if env["ffmpeg"] == false { Some("ffmpeg") }
    else if st.busy.load(Ordering::SeqCst) { Some("busy") } else { None }
}
pub fn err_info(m: &str) -> Value {
    let l = m.to_lowercase();
    let save = ["eacces", "erofs", "enospc", "enoent", "permission denied", "read-only", "no space", "no such file"].iter().any(|k| l.contains(k));
    json!({ "error": if save { "save" } else { "capture" }, "message": m })
}

/* quiet: touchpad tap. The window stays away; the path goes to the clipboard and the tray icon shows a green dot. */
pub async fn do_screenshot(app: &AppHandle, rect: Option<Rect>, quiet: bool) -> Value {
    if let Some(b) = blocked(app) { return json!({ "error": b }); }
    let st = app.state::<AppState>();
    st.busy.store(true, Ordering::SeqCst);
    let s = settings::load();
    let rec_active = rec_status(app).0;
    let was_visible = main_visible(app);
    let others = !rec_active && crate::windows::hide_others(app); // Frameo windows stay out of captures
    if (was_visible || others) && !rec_active { if was_visible { hide_main(app); } tokio::time::sleep(Duration::from_millis(450)).await; } // let the WM finish fading our windows out
    let delay = if quiet || rec_active { 0 } else { s["shotDelay"].as_u64().unwrap_or(0) }; // touchpad tap and toolbar camera are instant
    if delay > 0 && st.overlay.lock().unwrap().is_some() { // a selection is in progress: a countdown would make its capture fail
        st.busy.store(false, Ordering::SeqCst);
        return json!({ "error": "busy" });
    }
    if delay > 0 && !crate::recording::countdown(app, delay, true).await { // busy stays set, so a second trigger is ignored
        st.busy.store(false, Ordering::SeqCst);
        crate::windows::restore_others(app);
        if was_visible { let _ = show_main(app); }
        return json!({ "cancelled": true });
    }
    let dir = PathBuf::from(s["saveDir"].as_str().unwrap_or_default());
    let rect = rect.or_else(|| displays::current(app).rect);
    let base = if rec_active { crate::recording::base(app) } else { None };
    let res = match capture::screenshot(app, rect, &dir, s["img"].as_str().unwrap_or("png"), base.as_deref()).await {
        Ok(p) => items::item_for(&p).await.ok_or_else(|| "The screenshot was not saved.".to_string()),
        Err(e) => Err(e),
    };
    st.busy.store(false, Ordering::SeqCst);
    if !rec_active { crate::windows::restore_others(app); }
    match res {
        Ok(item) => {
            if quiet {
                let _ = app.clipboard().write_text(crate::shell_path(item["path"].as_str().unwrap_or_default()));
                if rec_active { crate::recording::shot_feedback(app, true); } else { tray::saved(app); to_main(app, "recents-changed", Value::Null); if was_visible { let _ = show_main(app); } }
            } else if !rec_active {
                let _ = show_main(app); to_main(app, "captured", item.clone());
                if s["editAfterShot"] == true { open_editor(app, item["path"].as_str().unwrap_or_default()); }
            }
            else { crate::recording::shot_feedback(app, true); } // no notification while recording: the shell would draw it into the video
            json!({ "item": item })
        }
        Err(e) => {
            let info = err_info(&e);
            if rec_active { crate::recording::shot_feedback(app, false); }
            else if quiet { notify("Screenshot failed", &e); if was_visible { let _ = show_main(app); } }
            else { let _ = show_main(app); to_main(app, "capture-error", info.clone()); }
            info
        }
    }
}

/* Region picker overlay on the target display -> { rect (physical px), lock, ratio } or null. */
pub async fn pick_region(app: &AppHandle, mut init: Value) -> Value {
    let d = displays::current(app).display;
    let scale = d["scale"].as_f64().unwrap_or(1.0);
    let b = &d["bounds"];
    let (bx, by, bw, bh) = (b["x"].as_f64().unwrap_or(0.0), b["y"].as_f64().unwrap_or(0.0), b["width"].as_f64().unwrap_or(1280.0), b["height"].as_f64().unwrap_or(720.0));
    init["scale"] = json!(scale);
    // Screenshots (not recording areas, not during a recording): freeze the screen so it can be annotated in place.
    let st = app.state::<AppState>();
    if st.overlay.lock().unwrap().is_some() { return json!({ "busy": true }); } // one picker at a time: a second would freeze the first
    st.shot.lock().unwrap().take();
    let shooting = init["confirm"] == "Capture" && !crate::recorder::active();
    let others = shooting && crate::windows::hide_others(app);
    if shooting {
        if st.busy.swap(true, Ordering::SeqCst) { return json!({ "busy": true }); }
        if others { tokio::time::sleep(Duration::from_millis(450)).await; }
        let delay = settings::load()["shotDelay"].as_u64().unwrap_or(0); // before the freeze, so an opened menu is in it
        let ph = &d["phys"];
        let n = |k: &str| ph[k].as_i64().unwrap_or(0);
        let shot = if delay == 0 || crate::recording::countdown(app, delay, true).await {
            Some(capture::freeze(app, Rect { x: n("x"), y: n("y"), w: n("w"), h: n("h") }).await)
        } else { None }; // countdown cancelled
        st.busy.store(false, Ordering::SeqCst);
        match shot {
            Some(Ok((raw, g))) => {
                *st.frozen.lock().unwrap() = raw;
                init["frozen"] = json!({ "w": g.w, "h": g.h });
            }
            failed => {
                crate::windows::restore_others(app);
                let _ = show_main(app);
                let Some(Err(e)) = failed else { return json!({ "cancelled": true }) };
                let info = err_info(&e);
                to_main(app, "capture-error", info.clone());
                return info;
            }
        }
    }
    init["markup"] = json!(shooting);
    init["windows"] = capture::windows(app).await.iter().filter_map(|r| { // to overlay CSS px, clipped to this display
        let (x, y) = (r.x as f64 / scale - bx, r.y as f64 / scale - by);
        let (l, t) = (x.max(0.0), y.max(0.0));
        let (w, h) = ((x + r.w as f64 / scale).min(bw) - l, (y + r.h as f64 / scale).min(bh) - t);
        (w >= 24.0 && h >= 24.0).then(|| json!({ "x": l, "y": t, "w": w, "h": h }))
    }).collect();
    let (tx, rx) = tokio::sync::oneshot::channel();
    if let Some((_, old)) = st.overlay.lock().unwrap().take() { let _ = old.send(None); }
    if let Some(w) = app.get_webview_window("overlay") { let _ = w.destroy(); }
    *st.overlay.lock().unwrap() = Some((init, tx));
    let built = WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("overlay.html".into()))
        .title("Frameo region").position(bx, by).inner_size(bw, bh)
        .decorations(false).transparent(true).shadow(false).always_on_top(true).skip_taskbar(true).focused(true)
        .initialization_script(BRIDGE_OVERLAY)
        .on_page_load(move |w, p| if p.event() == PageLoadEvent::Finished {
            let win = w.as_ref().window();
            crate::lock_size(&win, bw, bh);
            let _ = win.set_position(tauri::LogicalPosition::new(bx, by));
            let _ = win.set_focus();
        })
        .build();
    match &built { Ok(w) => crate::lock_size(&w.as_ref().window(), bw, bh), Err(_) => { st.overlay.lock().unwrap().take(); crate::windows::restore_others(app); return Value::Null; } }
    let res = rx.await.ok().flatten();
    if let Some(w) = app.get_webview_window("overlay") { let _ = w.destroy(); }
    st.frozen.lock().unwrap().clear();
    if others { crate::windows::restore_others(app); }
    let Some(res) = res else { return Value::Null };
    if Rect::from_json(&res["rect"]).is_none() { return Value::Null } // all four present and finite
    let v = |k: &str| res["rect"][k].as_f64().unwrap_or(0.0); // unrounded: rounding CSS px first is off by one at scale 2
    let p = |v: f64| (v * scale).round() as i64;
    let mut out = json!({ "rect": { "x": p(bx + v("x")), "y": p(by + v("y")), "w": p(v("w")), "h": p(v("h")) }, "lock": res["lock"], "ratio": res["ratio"] });
    if shooting { // the overlay already rendered the picture: save it, nothing left to grab
        let data = st.shot.lock().unwrap().take().unwrap_or_default();
        let s = settings::load();
        let dir = PathBuf::from(s["saveDir"].as_str().unwrap_or_default());
        let saved = match capture::save_png(&data, &dir, s["img"].as_str().unwrap_or("png")).await {
            Ok(f) => items::item_for(&f).await.ok_or_else(|| "The screenshot was not saved.".to_string()),
            Err(e) => Err(e),
        };
        let _ = show_main(app); // before the editor, so it doesn't cover it
        match saved {
            Ok(item) => {
                to_main(app, "captured", item.clone());
                if res["markup"] == true || s["editAfterShot"] == true { open_editor(app, item["path"].as_str().unwrap_or_default()); }
                out["item"] = item;
            }
            Err(e) => { let info = err_info(&e); to_main(app, "capture-error", info.clone()); out["error"] = info["error"].clone(); out["message"] = info["message"].clone(); }
        }
    }
    out
}
/* Overlay window gone (Escape, Capture, or closed by the WM): resolve the pending pick. */
pub fn overlay_done(app: &AppHandle, res: Option<Value>) {
    if let Some((_, tx)) = app.state::<AppState>().overlay.lock().unwrap().take() { let _ = tx.send(res); }
}

async fn region_screenshot(app: &AppHandle) {
    if blocked(app).is_some() { return; }
    let s = settings::load();
    let rec_active = rec_status(app).0;
    if main_visible(app) && !rec_active { // gone before the screen is frozen; busy meanwhile, so a second press can't freeze it mid-fade
        let st = app.state::<AppState>();
        if st.busy.swap(true, Ordering::SeqCst) { return; }
        hide_main(app);
        tokio::time::sleep(Duration::from_millis(450)).await;
        st.busy.store(false, Ordering::SeqCst);
    }
    let res = pick_region(app, json!({ "mode": "shot", "rect": null, "lock": false, "ratio": 16.0 / 9.0, "dim": s["dim"], "badge": s["badge"], "ratios": s["ratios"], "confirm": "Capture" })).await;
    if ["item", "error", "busy", "cancelled"].iter().any(|k| !res[*k].is_null()) { return; } // saved from the frozen screen, or nothing to do
    match Rect::from_json(&res["rect"]) {
        Some(r) => { do_screenshot(app, Some(r), false).await; } // live grab: during a recording
        None => if !rec_active { let _ = show_main(app); },
    }
}

pub fn shot_full(app: &AppHandle) { let a = app.clone(); tauri::async_runtime::spawn(async move { do_screenshot(&a, None, false).await; }); }
pub fn shot_region(app: &AppHandle) { let a = app.clone(); tauri::async_runtime::spawn(async move { region_screenshot(&a).await; }); }
pub fn rec_toggle(app: &AppHandle) {
    let a = app.clone();
    tauri::async_runtime::spawn(async move { if crate::recorder::active() { crate::recording::stop(&a).await; } else { crate::recording::start(&a, None).await; } });
}
pub fn pause_resume(app: &AppHandle) { let a = app.clone(); tauri::async_runtime::spawn(async move { crate::recording::pause_resume(&a).await; }); }
pub fn stop(app: &AppHandle) { let a = app.clone(); tauri::async_runtime::spawn(async move { crate::recording::stop(&a).await; }); }
/* Toolbar camera: screenshot of the recorded area. */
pub fn toolbar_shot(app: &AppHandle) {
    let Some(r) = crate::recording::rect(app).filter(|_| crate::recorder::active()) else { return };
    let a = app.clone(); tauri::async_runtime::spawn(async move { do_screenshot(&a, Some(r), false).await; });
}
pub fn paint_toggle(app: &AppHandle) { let a = app.clone(); tauri::async_runtime::spawn(async move { crate::recording::paint_toggle(&a).await; }); }
/* Annotate a screenshot from the save folder. */
pub fn open_editor(app: &AppHandle, p: &str) -> Value {
    if crate::recorder::active() { return json!({ "error": "recording" }); }
    let ok = items::real_of(p).filter(|f| {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        f.parent() == items::real_of(&settings::get_str("saveDir")).as_deref() && name.starts_with("Screenshot ") && items::is_image(f)
    });
    match ok { Some(f) => crate::windows::open_editor(app, f), None => json!({ "error": "file" }) }
}
/* N-finger touchpad tap: quiet full-screen screenshot. */
pub fn tap_shot(app: &AppHandle) {
    if app.state::<AppState>().busy.load(Ordering::SeqCst) { return; }
    let a = app.clone(); tauri::async_runtime::spawn(async move { do_screenshot(&a, None, true).await; });
}

/* Global shortcut by settings.keys name. */
pub fn key(app: &AppHandle, name: &str) {
    match name {
        "shotFull" => shot_full(app),
        "shotRegion" => shot_region(app),
        "rec" => rec_toggle(app),
        "pause" => pause_resume(app),
        "paint" => paint_toggle(app),
        _ => {}
    }
}
