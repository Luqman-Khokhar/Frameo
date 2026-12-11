// Annotate editor and Trim & split windows. Each works only on the file it was opened with; renderers never send paths.
// Port of src/editor.js and src/trimmer.js.
use crate::{actions::to_main, compress, ffjob::{Cancel, JobErr}, items, settings, tray, videocut};
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, sync::Mutex, time::Duration};
use tauri::{webview::PageLoadEvent, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;

const BRIDGE_EDITOR: &str = include_str!("../bridge/editor.js");
const BRIDGE_TRIM: &str = include_str!("../bridge/trim.js");
const BRIDGE_ONBOARD: &str = include_str!("../bridge/onboard.js");
const MAX_IMG: usize = 100 * 1024 * 1024;

fn work_area(app: &AppHandle) -> (f64, f64, f64, f64) {
    let wa = crate::displays::current(app).display["workArea"].clone();
    let f = |k: &str| wa[k].as_f64().unwrap_or(0.0);
    (f("x"), f("y"), f("width").max(800.0), f("height").max(600.0))
}

/* ---------------- other windows stay out of captures: hide before grabbing, restore after ---------------- */
static HIDDEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
const OTHERS: [&str; 3] = ["editor", "trim", "onboard"];
pub fn hide_others(app: &AppHandle) -> bool {
    let mut h = HIDDEN.lock().unwrap();
    for l in OTHERS { if let Some(w) = app.get_webview_window(l) { if w.is_visible().unwrap_or(false) { let _ = w.hide(); h.push(l.into()); } } }
    !h.is_empty()
}
pub fn restore_others(app: &AppHandle) {
    for l in std::mem::take(&mut *HIDDEN.lock().unwrap()) { if let Some(w) = app.get_webview_window(&l) { let _ = w.show(); } }
}

/* ---------------- annotate editor ---------------- */
#[derive(Default)]
struct Ed { src: Option<PathBuf>, saved: Option<PathBuf> }
static ED: Mutex<Ed> = Mutex::new(Ed { src: None, saved: None });
fn mime(p: &Path) -> Option<&'static str> {
    match p.extension()?.to_str()?.to_lowercase().as_str() { "png" => Some("image/png"), "jpg" | "jpeg" => Some("image/jpeg"), "webp" => Some("image/webp"), _ => None }
}
/* Open the annotate window for an image file. Returns { ok } or { error }. */
pub fn open_editor(app: &AppHandle, f: PathBuf) -> Value {
    if mime(&f).is_none() || !f.is_file() { return json!({ "error": "file" }); }
    let (w, h) = image::image_dimensions(&f).unwrap_or((1280, 720));
    *ED.lock().unwrap() = Ed { src: Some(f), saved: None };
    if let Some(win) = app.get_webview_window("editor") { let _ = win.emit_to("editor", "reload", ()); let _ = win.show(); let _ = win.set_focus(); return json!({ "ok": true }); }
    let (x, y, ww, wh) = work_area(app);
    let clamp = |v: f64, lo: f64, hi: f64| v.min(hi).max(lo).round();
    let (ew, eh) = (clamp(w as f64 + 48.0, 760.0, ww * 0.9), clamp(h as f64 + 110.0, 520.0, wh * 0.9));
    let r = WebviewWindowBuilder::new(app, "editor", WebviewUrl::App("paint/editor.html".into()))
        .title("Frameo — Annotate").icon(tray::window_icon()).map(|b| b.inner_size(ew, eh).position(x + (ww - ew) / 2.0, y + (wh - eh) / 2.0).min_inner_size(640.0, 420.0)
        .background_color(tauri::window::Color(0xF4, 0xF3, 0xF0, 0xFF)).initialization_script(BRIDGE_EDITOR).build());
    match r { Ok(Ok(_)) => json!({ "ok": true }), _ => json!({ "error": "window" }) }
}
pub fn editor_closed() { *ED.lock().unwrap() = Ed::default(); }
pub fn editor_meta() -> Value {
    let e = ED.lock().unwrap();
    let Some(src) = &e.src else { return Value::Null };
    json!({ "name": src.file_name().map(|n| n.to_string_lossy().into_owned()), "mime": mime(src), "theme": settings::get_str("theme") })
}
pub fn editor_bytes() -> Result<Vec<u8>, String> {
    let src = ED.lock().unwrap().src.clone().ok_or("state")?;
    std::fs::read(src).map_err(|e| e.to_string())
}
/* Save = new file "<name> edited.<ext>" next to the original; later saves in the same session overwrite that copy. */
pub async fn editor_save(app: &AppHandle, data: Vec<u8>) -> Value {
    if data.is_empty() || data.len() > MAX_IMG { return json!({ "error": "size" }); }
    let target = {
        let mut e = ED.lock().unwrap();
        let Some(src) = e.src.clone() else { return json!({ "error": "state" }) };
        if e.saved.is_none() {
            let ext = src.extension().map(|x| format!(".{}", x.to_string_lossy())).unwrap_or_default();
            let dir = src.parent().map(Path::to_path_buf).unwrap_or_default();
            let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let base = stem.strip_suffix(" edited").map(String::from) // / edited( \d+)?$/
                .or_else(|| stem.rfind(" edited ").filter(|&i| { let d = &stem[i + 8..]; !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()) }).map(|i| stem[..i].to_string()))
                .unwrap_or(stem);
            let mut out = dir.join(format!("{base} edited{ext}"));
            let mut i = 2; while out.exists() { out = dir.join(format!("{base} edited {i}{ext}")); i += 1; }
            e.saved = Some(out);
        }
        e.saved.clone().unwrap()
    };
    if let Err(err) = tokio::fs::write(&target, &data).await { return json!({ "error": "save", "message": err.to_string() }); }
    if let Some(it) = items::item_for(&target).await { to_main(app, "captured", it); }
    json!({ "ok": true, "name": target.file_name().map(|n| n.to_string_lossy().into_owned()) })
}
pub async fn editor_copy(app: &AppHandle, data: Vec<u8>) -> Value {
    if ED.lock().unwrap().src.is_none() { return json!({ "error": "state" }); }
    if data.is_empty() || data.len() > MAX_IMG { return json!({ "error": "size" }); }
    let Ok(Ok(img)) = tokio::task::spawn_blocking(move || image::load_from_memory(&data).map(|i| i.to_rgba8())).await else { return json!({ "error": "image" }) };
    let (w, h) = img.dimensions();
    match app.clipboard().write_image(&tauri::image::Image::new_owned(img.into_raw(), w, h)) { Ok(_) => json!({ "ok": true }), Err(e) => json!({ "error": "copy", "message": e.to_string() }) }
}

/* ---------------- trim & split ---------------- */
#[derive(Default)]
struct Tr { src: Option<PathBuf>, info: Option<compress::Info>, kf: Vec<f64>, out_dir: PathBuf, result: Option<PathBuf>, job: Option<Cancel> }
static TR: Mutex<Option<Tr>> = Mutex::new(None);
fn tr<T>(f: impl FnOnce(&mut Tr) -> T) -> T { f(TR.lock().unwrap().get_or_insert_with(Tr::default)) }
pub fn trim_busy() -> bool { tr(|t| t.job.is_some()) }
pub fn trim_cancel() { if let Some(j) = tr(|t| t.job.clone()) { j.cancel(); } }

async fn trim_load(app: AppHandle) {
    let Some(file) = tr(|t| t.src.clone()) else { return };
    tokio::time::sleep(Duration::from_millis(150)).await; // let the page's listeners register
    let _ = app.asset_protocol_scope().allow_file(&file);
    match compress::probe(&file).await {
        Ok(i) => {
            if tr(|t| t.src.as_ref() != Some(&file)) { return; }
            let out_dir = tr(|t| { t.info = Some(i.clone()); t.kf.clear(); t.out_dir.clone() });
            let _ = app.emit_to("trim", "info", json!({ "name": file.file_name().map(|n| n.to_string_lossy().into_owned()), "path": file, "duration": i.duration, "fps": i.fps,
                "w": i.w, "h": i.h, "bytes": i.bytes, "hasAudio": i.has_audio, "theme": settings::get_str("theme"), "outDir": out_dir }));
            let k = videocut::keyframes(&file).await;
            if tr(|t| { let same = t.src.as_ref() == Some(&file); if same { t.kf = k.clone(); } same }) { let _ = app.emit_to("trim", "keys", k); }
        }
        Err(e) => if tr(|t| t.src.as_ref() == Some(&file)) { let _ = app.emit_to("trim", "info", json!({ "error": e })); },
    }
}
/* Open the trimmer for a video. Results go to out_dir. Returns { ok } or { error }. */
pub fn open_trim(app: &AppHandle, file: PathBuf, out_dir: PathBuf) -> Value {
    if trim_busy() { return json!({ "error": "busy" }); }
    tr(|t| *t = Tr { src: Some(file), out_dir, ..Default::default() });
    if let Some(w) = app.get_webview_window("trim") {
        let _ = w.emit_to("trim", "reset", ());
        tauri::async_runtime::spawn(trim_load(app.clone()));
        let _ = w.show(); let _ = w.set_focus();
        return json!({ "ok": true });
    }
    let (x, y, ww, wh) = work_area(app);
    let (w, h) = ((ww * 0.9).min(980.0).round(), (wh * 0.9).min(700.0).round());
    let a = app.clone();
    let r = WebviewWindowBuilder::new(app, "trim", WebviewUrl::App("trim/trim.html".into()))
        .title("Frameo — Trim & split").icon(tray::window_icon()).map(|b| b.inner_size(w, h).position(x + (ww - w) / 2.0, y + (wh - h) / 2.0).min_inner_size(720.0, 500.0)
        .background_color(tauri::window::Color(0xF4, 0xF3, 0xF0, 0xFF)).initialization_script(BRIDGE_TRIM)
        .on_page_load(move |_, p| if p.event() == PageLoadEvent::Finished { tauri::async_runtime::spawn(trim_load(a.clone())); })
        .build());
    match r { Ok(Ok(_)) => json!({ "ok": true }), _ => json!({ "error": "window" }) }
}
pub fn trim_closed() { trim_cancel(); *TR.lock().unwrap() = None; }

fn trim_plan_for(a: &Value) -> Result<videocut::Plan, String> {
    let (info, kf) = tr(|t| (t.info.clone(), t.kf.clone()));
    let info = info.ok_or("Video not loaded yet.")?;
    let keep = videocut::keep_segments(info.duration, a["mode"].as_str().unwrap_or_default(), &a["ranges"])?;
    videocut::plan(&info, &keep, a["precise"] == true, &kf)
}
/* Channels of the "trim" window. */
pub async fn trim_call(app: &AppHandle, ch: &str, a: Value) -> Value {
    match ch {
        "trim:plan" => match trim_plan_for(&a) { Ok(p) => videocut::plan_json(&p), Err(r) => json!({ "ok": false, "reason": r }) },
        "trim:export" => {
            let Some(info) = tr(|t| t.info.clone()) else { return json!({ "error": "state" }) };
            if trim_busy() { return json!({ "error": "busy" }); }
            if crate::recorder::active() { return json!({ "error": "recording" }); }
            let pl = match trim_plan_for(&a) { Ok(p) => p, Err(m) => return json!({ "error": "plan", "message": m }) };
            let out_dir = tr(|t| t.out_dir.clone());
            if let Err((code, m)) = videocut::preflight(&pl, &out_dir) { return json!({ "error": code, "message": m }); }
            let mode = a["mode"].as_str().unwrap_or("trim").to_string();
            let cancel = Cancel::default();
            tr(|t| t.job = Some(cancel.clone()));
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let a2 = app.clone();
                let r = videocut::run(&info, &pl, &mode, &out_dir, &cancel, |p| { let _ = a2.emit_to("trim", "progress", p); }).await;
                tr(|t| t.job = None);
                let d = match r {
                    Ok((path, bytes)) => {
                        tr(|t| t.result = Some(path.clone()));
                        to_main(&app, "recents-changed", Value::Null);
                        json!({ "path": path, "name": path.file_name().map(|n| n.to_string_lossy().into_owned()), "bytes": bytes, "origBytes": info.bytes, "kept": pl.total, "duration": info.duration, "mode": mode })
                    }
                    Err(JobErr::Cancelled) => json!({ "cancelled": true }),
                    Err(JobErr::Msg(m)) => json!({ "error": "failed", "message": m }),
                };
                let _ = app.emit_to("trim", "done", d);
            });
            json!({ "started": true })
        }
        "trim:cancel" => { trim_cancel(); Value::Null }
        "trim:reveal" => { if let Some(r) = tr(|t| t.result.clone()).filter(|r| r.exists()) { let _ = app.opener().reveal_item_in_dir(r); } Value::Null }
        "trim:open-result" => match tr(|t| t.result.clone()).filter(|r| r.exists()) {
            Some(r) => json!(app.opener().open_path(r.to_string_lossy(), None::<&str>).err().map(|e| e.to_string()).unwrap_or_default()),
            None => Value::Null,
        },
        "trim:close" => { trim_cancel(); if let Some(w) = app.get_webview_window("trim") { let _ = w.destroy(); } Value::Null }
        _ => json!({ "error": "unknown" }),
    }
}

/* ---------------- first-run welcome tour (port of src/onboarding.js) ---------------- */
/* Closing it, finished or skipped, marks the tour seen and opens the main window (see main.rs Destroyed handler). */
pub fn open_onboard(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("onboard") { let _ = w.show(); let _ = w.set_focus(); return; }
    let (x, y, ww, wh) = work_area(app);
    let (w, h) = (880f64.min(ww - 48.0), 600f64.min(wh - 48.0));
    let bg = if settings::get_str("theme") == "dark" { tauri::window::Color(0x19, 0x19, 0x18, 0xFF) } else { tauri::window::Color(0xF4, 0xF3, 0xF0, 0xFF) };
    let r = WebviewWindowBuilder::new(app, "onboard", WebviewUrl::App("onboard/onboard.html".into()))
        .title("Welcome to Frameo").icon(tray::window_icon()).map(|b| b.inner_size(w, h).position(x + (ww - w) / 2.0, y + (wh - h) / 2.0)
        .decorations(false).maximizable(false).background_color(bg).initialization_script(BRIDGE_ONBOARD)
        .on_page_load(move |wv, p| if p.event() == PageLoadEvent::Finished { crate::lock_size(&wv.as_ref().window(), w, h) })
        .build());
    if let Ok(Ok(win)) = r { crate::lock_size(&win.as_ref().window(), w, h); }
}
pub fn onboard_init(gesture: &str) -> Value {
    let s = settings::load();
    json!({ "theme": s["theme"], "keys": s["keys"], "tapShot": s["tapShot"], "gesture": gesture })
}
