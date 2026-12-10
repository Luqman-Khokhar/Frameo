// Live ink overlay: transparent, full-display, never focused. Kept IN recordings on purpose (title = capture::KEEP_TITLE, see native/xcap.c
// --keep-title); the toolbar, palette and text box stay excluded. Port of src/live.js.
// Click-through uses the X11 input shape: empty while not drawing; while drawing, the whole display minus "cuts" (toolbar, text box),
// since the WM keeps the overlay above our other windows.
use crate::capture::KEEP_TITLE;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex, time::Duration};
use tauri::{webview::PageLoadEvent, AppHandle, Emitter, LogicalPosition, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::oneshot;

const BRIDGE_LIVE: &str = include_str!("../bridge/live.js");
const BRIDGE_LT: &str = include_str!("../bridge/livetext.js");
type R = (f64, f64, f64, f64); // x, y, w, h in DIPs

#[derive(Default)]
struct L { display: Option<R>, drawing: bool, cuts: HashMap<String, R>, text_pos: Option<(f64, f64)>, pending: Option<oneshot::Sender<()>> }
static LIVE: Mutex<Option<L>> = Mutex::new(None);
fn l<T>(f: impl FnOnce(&mut L) -> T) -> T { f(LIVE.lock().unwrap().get_or_insert_with(L::default)) }

/* A different display needs a new overlay window: drop the old one. */
pub fn set_display(app: &AppHandle, b: R) {
    if l(|s| s.display.is_some_and(|d| d != b)) { close_text(app); if let Some(w) = app.get_webview_window("live") { let _ = w.destroy(); } }
    l(|s| s.display = Some(b));
}
async fn ensure(app: &AppHandle) {
    if app.get_webview_window("live").is_some() { return; }
    let (x, y, w, h) = l(|s| s.display).unwrap_or((0.0, 0.0, 1920.0, 1080.0));
    let (tx, rx) = oneshot::channel::<()>();
    let tx = Mutex::new(Some(tx));
    let built = WebviewWindowBuilder::new(app, "live", WebviewUrl::App("paint/live.html".into()))
        .title(KEEP_TITLE).position(x, y).inner_size(w, h)
        .decorations(false).transparent(true).shadow(false).always_on_top(true).skip_taskbar(true).focused(false).focusable(false)
        .initialization_script(BRIDGE_LIVE)
        .on_page_load(move |wv, p| if p.event() == PageLoadEvent::Finished {
            let win = wv.as_ref().window();
            crate::lock_size(&win, w, h);
            let _ = win.set_position(LogicalPosition::new(x, y));
            if let Some(t) = tx.lock().unwrap().take() { let _ = t.send(()); }
        })
        .build();
    let Ok(built) = built else { return };
    crate::lock_size(&built.as_ref().window(), w, h); // before the page loads: live.js sizes its canvas once, from innerWidth/innerHeight
    let _ = tokio::time::timeout(Duration::from_secs(5), rx).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
}

/* on = take the mouse and draw; off = ink stays visible, clicks pass through to the desktop. */
pub async fn set_draw(app: &AppHandle, on: bool) {
    ensure(app).await;
    l(|s| s.drawing = on);
    apply_shape(app);
    if !on { close_text(app); }
}
pub fn set_cut(app: &AppHandle, key: &str, rect: Option<R>) {
    l(|s| match rect { Some(r) => { s.cuts.insert(key.into(), r); } None => { s.cuts.remove(key); } });
    apply_shape(app);
}
fn apply_shape(app: &AppHandle) {
    let Some(win) = app.get_webview_window("live") else { return };
    let (d, drawing, cuts) = l(|s| (s.display, s.drawing, s.cuts.values().copied().collect::<Vec<_>>()));
    let Some((ox, oy, ww, hh)) = d else { return };
    let (w, h) = (ww.round() as i32, hh.round() as i32);
    let mut out: Vec<(i32, i32, i32, i32)> = vec![];
    if drawing {
        let cl = |v: f64, m: i32| (v.round() as i32).clamp(0, m);
        let cs: Vec<(i32, i32, i32, i32)> = cuts.iter().map(|&(x, y, cw, ch)| (cl(x - ox, w), cl(y - oy, h), cl(x - ox + cw, w), cl(y - oy + ch, h))).filter(|c| c.2 > c.0 && c.3 > c.1).collect();
        let mut ys: Vec<i32> = [0, h].into_iter().chain(cs.iter().flat_map(|c| [c.1, c.3])).collect();
        ys.sort(); ys.dedup();
        for p in ys.windows(2) {
            let (ya, yb) = (p[0], p[1]);
            let mut cov: Vec<_> = cs.iter().filter(|c| c.1 <= ya && c.3 >= yb).collect();
            cov.sort_by_key(|c| c.0);
            let mut x = 0;
            for c in cov { if c.0 > x { out.push((x, ya, c.0 - x, yb - ya)); } x = x.max(c.2); }
            if x < w { out.push((x, ya, w - x, yb - ya)); }
        }
    }
    let _ = app.run_on_main_thread(move || {
        use gtk::prelude::*;
        let Ok(gw) = win.gtk_window() else { return };
        let Some(gdkw) = gw.window() else { return };
        let r = gtk::cairo::Region::create();
        for (x, y, w, h) in out { let _ = r.union_rectangle(&gtk::cairo::RectangleInt::new(x, y, w, h)); }
        gdkw.input_shape_combine_region(&r, 0, 0);
    });
}
pub fn send(app: &AppHandle, c: &str, a: Value) { let _ = app.emit_to("live", "cmd", json!({ "c": c, "a": a })); }
pub fn destroy(app: &AppHandle) {
    close_text(app);
    if let Some(w) = app.get_webview_window("live") { let _ = w.destroy(); }
    l(|s| { s.cuts.clear(); s.drawing = false; });
}

/* ---- text box: a small focusable window (the overlay itself can never take keyboard focus) ---- */
fn close_text(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("livetext") { let _ = w.destroy(); }
    let p = l(|s| { s.text_pos = None; s.cuts.remove("text"); s.pending.take() });
    apply_shape(app);
    if let Some(p) = p { let _ = p.send(()); }
}
async fn commit_text(app: &AppHandle) {
    if app.get_webview_window("livetext").is_none() { return; }
    let (tx, rx) = oneshot::channel();
    l(|s| s.pending = Some(tx));
    let _ = app.emit_to("livetext", "commit", ());
    if tokio::time::timeout(Duration::from_millis(600), rx).await.is_err() { close_text(app); }
}
fn open_text(app: &AppHandle, x: f64, y: f64, px: f64, color: &str) {
    let Some((bx, by, bw, bh)) = l(|s| s.display) else { return };
    let (w, h) = (380.0, 130.0);
    let (wx, wy) = ((bx + x.round()).min(bx + bw - w).max(bx), (by + y.round()).min(by + bh - h).max(by));
    l(|s| s.text_pos = Some((x, y)));
    let url = format!("paint/livetext.html?c={}&px={}", color.replace('#', "%23"), px);
    let a = app.clone();
    let _ = WebviewWindowBuilder::new(app, "livetext", WebviewUrl::App(url.into()))
        .title("Frameo text").position(wx, wy).inner_size(w, h)
        .decorations(false).transparent(true).shadow(false).always_on_top(true).skip_taskbar(true).focused(true)
        .initialization_script(BRIDGE_LT)
        .on_page_load(move |wv, p| if p.event() == PageLoadEvent::Finished {
            let win = wv.as_ref().window();
            crate::lock_size(&win, w, h);
            let _ = win.set_focus();
            set_cut(&a, "text", Some((wx, wy, w, h)));
        })
        .build();
}
/* Overlay asks for a text box at (x, y) in its own coordinates. */
pub async fn text(app: &AppHandle, d: Value) {
    let (x, y, px) = (d["x"].as_f64(), d["y"].as_f64(), d["px"].as_f64());
    let color = d["color"].as_str().unwrap_or_default();
    let (Some(x), Some(y), Some(px)) = (x.filter(|v| v.is_finite()), y.filter(|v| v.is_finite()), px.filter(|v| (8.0..=400.0).contains(v))) else { return };
    if !(color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|c| c.is_ascii_hexdigit())) { return; }
    commit_text(app).await;
    if app.get_webview_window("live").is_some() { open_text(app, x, y, px, color); }
}
pub fn down(app: &AppHandle) { if app.get_webview_window("livetext").is_some() { let a = app.clone(); tauri::async_runtime::spawn(async move { commit_text(&a).await; }); } }
pub fn text_done(app: &AppHandle, s: &str) {
    let p = l(|st| st.text_pos);
    close_text(app);
    let s: String = s.chars().take(2000).collect();
    if let Some((x, y)) = p { if !s.trim().is_empty() { send(app, "text", json!({ "x": x, "y": y, "s": s })); } }
}
