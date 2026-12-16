// Recording flow: countdown, clean base snapshot, toolbar (proved absent from frames), pause/resume, stop + save.
// Port of startRecording/stopRecording/pauseResume/countdown/createToolbar in src/main.js.
use crate::{actions::{blocked, err_info, hide_main, notify, to_main}, capture::{self, Rect}, displays, items, recorder, settings, show_main, system, tray, AppState};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::{atomic::Ordering, Mutex}, time::Duration};
use tauri::{webview::PageLoadEvent, AppHandle, Emitter, LogicalPosition, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::oneshot;

const BRIDGE_TB: &str = include_str!("../bridge/toolbar.js");
pub const TB_W: f64 = 308.0;
pub const TB_H: f64 = 44.0;

fn helper(app: &AppHandle) -> String { system::helper_path(app).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() }
fn on_lost(app: &AppHandle) -> impl Fn(String) + Send + 'static {
    let a = app.clone();
    move |why| {
        notify("Recording stopped", &format!("Capture failed: {why}. Saving what was recorded."));
        let a2 = a.clone();
        tauri::async_runtime::spawn(async move { stop(&a2).await; });
    }
}

/* Transparent, always-on-top, non-focusable helper window; resolves once its page has loaded. */
async fn open_floating(app: &AppHandle, label: &str, url: &str, title: &str, x: f64, y: f64, w: f64, h: f64) -> Result<WebviewWindow, String> {
    if let Some(old) = app.get_webview_window(label) { let _ = old.destroy(); }
    let (tx, rx) = oneshot::channel::<()>();
    let tx = Mutex::new(Some(tx));
    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(title).position(x, y).inner_size(w, h)
        .decorations(false).transparent(true).shadow(false).always_on_top(true).skip_taskbar(true).focused(false).focusable(false)
        .initialization_script(BRIDGE_TB)
        .on_page_load(move |wv, p| if p.event() == PageLoadEvent::Finished {
            let win = wv.as_ref().window();
            crate::lock_size(&win, w, h);
            let _ = win.set_position(LogicalPosition::new(x, y));
            if let Some(t) = tx.lock().unwrap().take() { let _ = t.send(()); }
        })
        .build().map_err(|e| e.to_string())?;
    crate::lock_size(&win.as_ref().window(), w, h); // before the page loads, so it lays out at the final size
    let _ = tokio::time::timeout(Duration::from_secs(5), rx).await;
    tokio::time::sleep(Duration::from_millis(120)).await; // let the page's event listeners register
    Ok(win)
}

/* shot: screenshot delay. The circle lets clicks through so menus under it can still be used. */
pub async fn countdown(app: &AppHandle, n: u64, shot: bool) -> bool {
    let d = displays::current(app).display;
    let b = &d["bounds"];
    let (x, y) = (b["x"].as_f64().unwrap_or(0.0) + b["width"].as_f64().unwrap_or(0.0) / 2.0 - 110.0, b["y"].as_f64().unwrap_or(0.0) + b["height"].as_f64().unwrap_or(0.0) / 2.0 - 110.0);
    let url = if shot { "countdown.html?shot" } else { "countdown.html" };
    let Ok(win) = open_floating(app, "countdown", url, "Frameo countdown", x, y, 220.0, 220.0).await else { return true };
    if shot { let _ = win.set_ignore_cursor_events(true); }
    for i in (1..=n).rev() {
        let Some(w) = app.get_webview_window("countdown") else { return false }; // closed from outside = cancelled
        let _ = w.emit_to("countdown", "count", i);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    if let Some(w) = app.get_webview_window("countdown") { let _ = w.destroy(); }
    tokio::time::sleep(Duration::from_millis(300)).await;
    true
}

async fn create_toolbar(app: &AppHandle) -> Result<(), String> {
    let wa = displays::current(app).display["workArea"].clone();
    let f = |k: &str| wa[k].as_f64().unwrap_or(0.0);
    let (x, y) = ((f("x") + (f("width") - TB_W) / 2.0).round(), (f("y") + f("height") - TB_H - 28.0).round());
    open_floating(app, "toolbar", "toolbar.html", "Frameo toolbar", x, y, TB_W, TB_H).await.map(|_| ())
}
pub fn close_toolbar(app: &AppHandle) {
    crate::live::destroy(app);
    app.state::<AppState>().paint_open.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("toolbar") { let _ = w.destroy(); }
}
pub const TB_PH: f64 = 88.0; // live-drawing palette height, shown above/below the bar
pub const TB_GAP: f64 = 6.0;
/* Toolbar bounds in DIPs. */
pub fn toolbar_rect(app: &AppHandle) -> Option<(f64, f64, f64, f64)> {
    let w = app.get_webview_window("toolbar")?;
    let s = w.scale_factor().unwrap_or(1.0);
    let (p, z) = (w.outer_position().ok()?, w.outer_size().ok()?);
    Some((p.x as f64 / s, p.y as f64 / s, z.width as f64 / s, z.height as f64 / s))
}
/* Live drawing while recording: the toolbar pencil / shortcut opens the palette and lets the user draw on screen; off keeps the ink visible but click-through. */
pub async fn paint_toggle(app: &AppHandle) {
    let st = app.state::<AppState>();
    if !recorder::active() || *st.rec_mode.lock().unwrap() != "toolbar" { return; }
    let (Some(tb), Some((x, y, _, _))) = (app.get_webview_window("toolbar"), toolbar_rect(app)) else { return };
    let extra = TB_PH + TB_GAP;
    let open = !st.paint_open.load(Ordering::SeqCst);
    let win = tb.as_ref().window();
    let d = displays::current(app).display["bounds"].clone();
    let f = |k: &str| d[k].as_f64().unwrap_or(0.0);
    if open {
        let up = y + TB_H / 2.0 > f("y") + f("height") / 2.0;
        st.paint_up.store(up, Ordering::SeqCst);
        crate::lock_size(&win, TB_W, TB_H + extra);
        let _ = tb.set_position(LogicalPosition::new(x, if up { y - extra } else { y }));
    } else {
        let up = st.paint_up.load(Ordering::SeqCst);
        crate::lock_size(&win, TB_W, TB_H);
        let _ = tb.set_position(LogicalPosition::new(x, if up { y + extra } else { y }));
    }
    st.paint_open.store(open, Ordering::SeqCst);
    let _ = app.emit_to("toolbar", "paint", json!({ "open": open, "up": st.paint_up.load(Ordering::SeqCst) }));
    crate::live::set_display(app, (f("x"), f("y"), f("width"), f("height")));
    crate::live::set_draw(app, open).await;
    tokio::time::sleep(Duration::from_millis(300)).await; // let the resize settle before punching the toolbar out of the overlay
    crate::live::set_cut(app, "toolbar", toolbar_rect(app)); // it stays clickable while drawing
}

/* Is the toolbar's invisible canary pixel (#252421) in a fresh frame? */
async fn toolbar_visible(app: &AppHandle, base: &PathBuf) -> bool {
    let Some(pos) = app.get_webview_window("toolbar").and_then(|w| w.outer_position().ok()) else { return false };
    let raw = capture::tmp("check.raw");
    let res = capture::grab_once(app, None, Some(base), &raw, None).await;
    let buf = std::fs::read(&raw).unwrap_or_default();
    let _ = std::fs::remove_file(&raw);
    let Ok(g) = res else { return false };
    for dy in 0..12i64 { for dx in 110..130i64 { // the exact position can be off by a pixel or two
        let (x, y) = (pos.x as i64 + dx, pos.y as i64 + dy);
        if x >= g.sw || y >= g.sh || x < 0 || y < 0 { continue; }
        let i = ((y * g.sw + x) * 4) as usize;
        if buf.get(i + 2) == Some(&0x25) && buf.get(i + 1) == Some(&0x24) && buf.get(i) == Some(&0x21) { return true; }
    } }
    false
}

fn audio_sources(s: &Value, env: &Value) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let a = &s["audio"];
    let def = env["defaultSink"].as_str().unwrap_or_default();
    if a["sys"] == true && !def.is_empty() { out.push(format!("{def}.monitor")); }
    if a["spk"] == true {
        let sink = s["sink"].as_str().filter(|x| !x.is_empty()).unwrap_or(def);
        if !sink.is_empty() { let m = format!("{sink}.monitor"); if !out.contains(&m) { out.push(m); } }
    }
    let mics: Vec<&str> = env["mics"].as_array().map(|v| v.iter().filter_map(|m| m["name"].as_str()).collect()).unwrap_or_default();
    if a["mic"] == true && !mics.is_empty() {
        let want = s["mic"].as_str().unwrap_or_default();
        out.push(if mics.contains(&want) { want.to_string() } else { mics[0].to_string() });
    }
    out
}

fn start_ticker(app: &AppHandle) {
    let st = app.state::<AppState>();
    let gen = st.tick_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if a.state::<AppState>().tick_gen.load(Ordering::SeqCst) != gen || !recorder::active() { break; }
            let (_, paused, ms) = recorder::status();
            let _ = a.emit_to("toolbar", "tick", json!({ "ms": ms, "paused": paused }));
            tray::update(&a);
        }
    });
}

pub async fn start(app: &AppHandle, rect_in: Option<Rect>) -> Value {
    if let Some(b) = blocked(app) { return json!({ "error": b }); }
    if recorder::active() { return json!({ "error": "busy" }); }
    let st = app.state::<AppState>();
    if st.compress_job.lock().unwrap().is_some() || crate::windows::trim_busy() { return json!({ "error": "compressing" }); }
    st.busy.store(true, Ordering::SeqCst);
    let s = settings::load();
    let res: Result<Value, String> = async {
        hide_main(app);
        crate::windows::hide_others(app);
        let rect = rect_in.or_else(|| displays::current(app).rect);
        let cd = s["cd"].as_u64().unwrap_or(0);
        if cd > 0 { if !countdown(app, cd, false).await { let _ = show_main(app); crate::windows::restore_others(app); return Ok(json!({ "cancelled": true })); } }
        else { tokio::time::sleep(Duration::from_millis(450)).await; }
        let base = capture::tmp("base.raw");
        let raw = capture::tmp("first.raw");
        let g = capture::grab_once(app, rect.map(|r| r.even()), None, &raw, Some(&base)).await; // all Frameo windows are hidden here
        let _ = std::fs::remove_file(&raw);
        let g = g?;
        *st.rec_base.lock().unwrap() = Some(base.clone());
        // Show the toolbar, then prove it is absent from a captured frame before recording anything.
        let mut mode = "toolbar"; let mut note = "";
        create_toolbar(app).await?;
        tokio::time::sleep(Duration::from_millis(500)).await;
        if toolbar_visible(app, &base).await {
            close_toolbar(app); mode = "tray";
            note = "The floating toolbar could not be hidden from capture on this system, so controls are in the tray instead.";
        }
        *st.rec_mode.lock().unwrap() = mode;
        let env = st.env.lock().unwrap().clone();
        let audio = audio_sources(&s, &env);
        let n_audio = audio.len();
        let r = Rect { x: g.x, y: g.y, w: g.w, h: g.h };
        *st.rec_rect.lock().unwrap() = Some(r);
        recorder::start(recorder::Opts {
            rect: r, base, fps: s["fps"].as_u64().unwrap_or(30) as u32, quality: s["quality"].as_str().unwrap_or("High").into(),
            vid: s["vid"].as_str().unwrap_or("mp4").into(), dir: PathBuf::from(s["saveDir"].as_str().unwrap_or_default()), audio,
        }, &helper(app), on_lost(app))?;
        tray::set_recording(app, true);
        start_ticker(app);
        if !note.is_empty() { notify("Recording started", note); }
        Ok(json!({ "ok": true, "mode": mode, "note": note, "audio": n_audio }))
    }.await;
    st.busy.store(false, Ordering::SeqCst);
    res.unwrap_or_else(|e| { close_toolbar(app); let _ = show_main(app); crate::windows::restore_others(app); let info = err_info(&e); to_main(app, "capture-error", info.clone()); info })
}

pub async fn pause_resume(app: &AppHandle) {
    let (active, paused, _) = recorder::status();
    if !active { return; }
    if paused { if let Err(e) = recorder::resume(&helper(app), on_lost(app)) { notify("Recording", &e); } } else { recorder::pause().await; }
    let (_, paused, ms) = recorder::status();
    let _ = app.emit_to("toolbar", "tick", json!({ "ms": ms, "paused": paused }));
    tray::update(app);
}

/* One stop at a time: a second caller (toolbar, tray, quit, recorder failure) waits, then finds nothing to stop. */
pub async fn stop(app: &AppHandle) -> Value {
    let st = app.state::<AppState>();
    let _g = st.stop_lock.lock().await;
    if !recorder::active() { return Value::Null; }
    st.tick_gen.fetch_add(1, Ordering::SeqCst);
    close_toolbar(app);
    tray::set_recording(app, false);
    let quitting = tray::QUITTING.load(Ordering::SeqCst);
    let res = recorder::stop().await;
    if let Some(b) = st.rec_base.lock().unwrap().take() { let _ = std::fs::remove_file(b); }
    *st.rec_rect.lock().unwrap() = None;
    let res = match res { Ok(Some((p, _))) => items::item_for(&p).await.ok_or_else(|| "The recording was not saved.".to_string()), Ok(None) => return Value::Null, Err(e) => Err(e) };
    if !quitting { let _ = show_main(app); crate::windows::restore_others(app); }
    match res {
        Ok(item) => { to_main(app, "captured", item.clone()); json!({ "item": item }) }
        Err(e) => { let info = err_info(&e); to_main(app, "capture-error", info.clone()); info }
    }
}

/* Silent feedback for a screenshot taken during a recording: tick on the toolbar button (never captured), or a tray menu line in tray mode. */
pub fn shot_feedback(app: &AppHandle, ok: bool) {
    if app.get_webview_window("toolbar").is_some() { let _ = app.emit_to("toolbar", "shot", json!({ "ok": ok })); }
    else if ok { tray::flash(app); }
}
pub fn base(app: &AppHandle) -> Option<PathBuf> { app.state::<AppState>().rec_base.lock().unwrap().clone() }
pub fn rect(app: &AppHandle) -> Option<Rect> { *app.state::<AppState>().rec_rect.lock().unwrap() }
