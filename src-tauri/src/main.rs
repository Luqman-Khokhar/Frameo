// Frameo on Tauri. Port of src/main.js, phase 1: main window, settings, environment, recents and item actions.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod actions;
mod capture;
mod compress;
mod ffjob;
mod live;
mod meters;
mod videocut;
mod windows;
#[cfg(test)]
mod tests;
mod displays;
mod gestures;
mod items;
mod keys;
mod recorder;
mod recording;
mod settings;
mod system;
mod tray;

use serde_json::{json, Value};
use std::{collections::HashSet, fs, path::PathBuf, sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc, Mutex}};
use tokio::sync::oneshot;
use tauri::{webview::PageLoadEvent, AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

#[derive(Default)]
pub struct AppState {
    pub picked: Mutex<HashSet<PathBuf>>, // real paths the user chose in the compress file dialog
    pub save_as_dir: Mutex<Option<PathBuf>>,
    pub gesture: Mutex<&'static str>, // 'ok' | 'off' | 'none' (no touchpad) | 'denied' (not in the input group)
    pub env: Mutex<Value>,            // last system::probe(); Null until the first probe finishes
    pub busy: AtomicBool,             // a screenshot or recording start is in progress
    pub overlay: Mutex<Option<(Value, oneshot::Sender<Option<Value>>)>>, // pending region pick: init data + resolver
    pub frozen: Mutex<Vec<u8>>,       // BGRX snapshot the region overlay shows and annotates
    pub shot: Mutex<Option<Vec<u8>>>, // PNG the overlay rendered from it (selection + annotations)
    pub rec_base: Mutex<Option<PathBuf>>,      // clean snapshot taken before Frameo's windows were shown
    pub rec_rect: Mutex<Option<capture::Rect>>, // recorded area (physical px)
    pub rec_mode: Mutex<&'static str>,         // 'toolbar' | 'tray'
    pub tick_gen: AtomicU64,                   // bumping it stops the 500 ms recording ticker
    pub stop_lock: tokio::sync::Mutex<()>,
    pub compress_job: Mutex<Option<ffjob::Cancel>>,
    pub paint_open: AtomicBool,
    pub paint_up: AtomicBool,
}

const BRIDGE_MAIN: &str = include_str!("../bridge/main.js");

/* The webview may load previews only from the folders Frameo manages. */
fn allow_assets(app: &AppHandle) {
    let sc = app.asset_protocol_scope();
    for k in ["saveDir", "compressDir"] { let _ = sc.allow_directory(settings::get_str(k), false); }
}

/* Opening Frameo (launch, second instance, tray): the first run shows the welcome tour before the main window,
   unless the system is blocked (Wayland, no helper, no ffmpeg), where the main window and its banner come first. */
pub fn show_entry(app: &AppHandle) {
    if app.get_webview_window("main").is_none() {
        if app.get_webview_window("onboard").is_some() { return windows::open_onboard(app); }
        let env = app.state::<AppState>().env.lock().unwrap().clone();
        let blocked = env["wayland"] == true || env["helper"] == false || env["ffmpeg"] == false;
        if settings::load()["onboarded"] != true && !blocked { return windows::open_onboard(app); }
    }
    let _ = show_main(app);
}
/* Quit (tray menu): app.exit() cannot be held back from ExitRequested, so a recording is stopped and saved here, before exiting. */
pub fn quit(app: &AppHandle) {
    tray::QUITTING.store(true, Ordering::SeqCst);
    if let Some(c) = app.state::<AppState>().compress_job.lock().unwrap().as_ref() { c.cancel(); }
    windows::trim_cancel();
    if !recorder::active() || QUIT_STOPPED.swap(true, Ordering::SeqCst) { return app.exit(0); }
    let a = app.clone();
    tauri::async_runtime::spawn(async move { recording::stop(&a).await; a.exit(0); });
}
pub fn show_main(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("main") { w.show()?; w.unminimize()?; return w.set_focus(); }
    allow_assets(app);
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Frameo").icon(tray::window_icon())?.inner_size(480.0, 690.0).maximizable(false).decorations(false)
        .background_color(tauri::window::Color(0xF4, 0xF3, 0xF0, 0xFF))
        .initialization_script(BRIDGE_MAIN)
        .on_page_load(|w, p| if p.event() == PageLoadEvent::Finished { lock_size(&w.as_ref().window(), 480.0, 690.0) })
        .build()?
        .with_webview(allow_mic_meters)
}
/* Audio level meters in the main window use getUserMedia: WebKitGTK ships media streams off and denies the permission.
   Turn it on for this window only and grant audio capture; camera requests stay denied. */
fn allow_mic_meters(wv: tauri::webview::PlatformWebview) {
    use webkit2gtk::{glib::prelude::*, PermissionRequestExt, SettingsExt, WebViewExt};
    let v = wv.inner();
    if let Some(s) = WebViewExt::settings(&v) { s.set_enable_media_stream(true); }
    v.connect_permission_request(|_, req| {
        let Some(m) = req.downcast_ref::<webkit2gtk::UserMediaPermissionRequest>() else { return false };
        if m.property::<bool>("is-for-audio-device") && !m.property::<bool>("is-for-video-device") { req.allow(); } else { req.deny(); }
        true
    });
}

/* GTK grows a frameless window built at a fixed size by a phantom 32px titlebar. Re-applying the size once the window
   is mapped (first page load) sticks, so fixed-size windows are created resizable and locked here. */
pub fn lock_size(w: &tauri::Window, lw: f64, lh: f64) {
    let apply = move |w: &tauri::Window| {
        let z = Some(tauri::Size::Logical(tauri::LogicalSize::new(lw, lh)));
        let _ = w.set_min_size(None::<tauri::Size>); let _ = w.set_max_size(None::<tauri::Size>); // clear first: growing past an old max would be clamped
        let _ = w.set_size(tauri::LogicalSize::new(lw, lh));
        let _ = w.set_min_size(z); let _ = w.set_max_size(z); // fixed via size hints: set_resizable(false) lets GTK re-pad the window
    };
    apply(w);
    // A page that loads before the window is mapped gets padded again on map: re-apply once it has settled.
    let w = w.clone();
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(250)); apply(&w); });
}

/* N-finger touchpad tap = quiet full screenshot. */
fn setup_gestures(app: &AppHandle) {
    let n = settings::load()["tapShot"].as_u64().unwrap_or(0) as u8;
    let g = if n == 0 { gestures::stop(); "off" } else { let a = app.clone(); gestures::start(n, Arc::new(move || actions::tap_shot(&a))) };
    *app.state::<AppState>().gesture.lock().unwrap() = g;
}
fn set_autostart(on: bool) {
    let dir = settings::home().join(".config").join("autostart");
    let f = dir.join("frameo.desktop");
    if !on { let _ = fs::remove_file(f); return; }
    let exec = std::env::var("APPIMAGE").ok().filter(|s| !s.is_empty())
        .or_else(|| std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned())).unwrap_or_else(|| "frameo".into());
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(f, format!("[Desktop Entry]\nType=Application\nName=Frameo\nExec=\"{exec}\" --hidden\nX-GNOME-Autostart-enabled=true\nIcon=frameo\n"));
}

/* Quoted for pasting into a shell. */
pub fn shell_path(p: &str) -> String {
    if !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_' || "@%+=:,./-".contains(c)) { p.into() } else { format!("'{}'", p.replace('\'', "'\\''")) }
}

/* Every renderer request lands here, mirroring Electron's ipcMain.handle channels. Each window may use only its own channels. */
/* Raw binary IPC for the annotate editor (image bytes are too big for JSON). */
#[tauri::command]
fn editor_bytes(window: WebviewWindow) -> Result<tauri::ipc::Response, String> {
    if window.label() != "editor" { return Err("forbidden".into()); }
    windows::editor_bytes().map(tauri::ipc::Response::new)
}
fn raw(req: &tauri::ipc::Request<'_>) -> Vec<u8> { match req.body() { tauri::ipc::InvokeBody::Raw(b) => b.clone(), _ => vec![] } }
#[tauri::command]
async fn editor_save(app: AppHandle, window: WebviewWindow, request: tauri::ipc::Request<'_>) -> Result<Value, String> {
    if window.label() != "editor" { return Err("forbidden".into()); }
    let data = raw(&request);
    Ok(windows::editor_save(&app, data).await)
}
#[tauri::command]
async fn editor_copy(app: AppHandle, window: WebviewWindow, request: tauri::ipc::Request<'_>) -> Result<Value, String> {
    if window.label() != "editor" { return Err("forbidden".into()); }
    let data = raw(&request);
    Ok(windows::editor_copy(&app, data).await)
}

/* Region overlay: the frozen screen goes out, the annotated selection comes back. */
#[tauri::command]
fn overlay_bytes(app: AppHandle, window: WebviewWindow) -> Result<tauri::ipc::Response, String> {
    if window.label() != "overlay" { return Err("forbidden".into()); }
    Ok(tauri::ipc::Response::new(std::mem::take(&mut *app.state::<AppState>().frozen.lock().unwrap())))
}
#[tauri::command]
fn overlay_image(app: AppHandle, window: WebviewWindow, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    if window.label() != "overlay" { return Err("forbidden".into()); }
    *app.state::<AppState>().shot.lock().unwrap() = Some(raw(&request));
    Ok(())
}

/* The main window may not use other windows' channels, except the two that open them. */
pub(crate) fn main_allowed(ch: &str) -> bool {
    matches!(ch, "editor:open" | "trim:open") || !["overlay:", "toolbar:", "paint:", "trim:", "onboard:init", "onboard:done", "editor:", "live:", "livetext:"].iter().any(|p| ch.starts_with(p))
}

#[tauri::command]
async fn call(app: AppHandle, window: WebviewWindow, ch: String, args: Vec<Value>) -> Result<Value, String> {
    let allowed = match window.label() {
        "main" => main_allowed(&ch),
        "overlay" => ch.starts_with("overlay:"),
        "toolbar" => ch.starts_with("toolbar:") || ch.starts_with("paint:"),
        "trim" => ch.starts_with("trim:"),
        "onboard" => ch.starts_with("onboard:"),
        "editor" => ch.starts_with("editor:"),
        "live" => ch.starts_with("live:"),
        "livetext" => ch.starts_with("livetext:"),
        _ => false,
    };
    if !allowed { return Err("forbidden".into()); }
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let sarg = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or_default().to_string();
    let st = app.state::<AppState>();
    Ok(match ch.as_str() {
        "state" => {
            let mut env = system::probe(&app).await;
            env["gesture"] = json!(*st.gesture.lock().unwrap());
            *st.env.lock().unwrap() = env.clone();
            let (active, paused, _) = actions::rec_status(&app);
            json!({ "settings": settings::load(), "env": env, "displays": displays::list(&app), "recording": { "active": active, "paused": paused }, "platform": "linux" })
        }
        "settings:save" => {
            let before = settings::load();
            let after = settings::save(&arg(0));
            allow_assets(&app);
            if after["launch"] != before["launch"] { set_autostart(after["launch"].as_bool() == Some(true)); }
            if after["tapShot"] != before["tapShot"] { setup_gestures(&app); }
            let mut failed = vec![];
            if arg(0).get("keys").is_some() { failed = keys::register(&app); tray::update(&app); }
            json!({ "settings": after, "failedKeys": failed, "gesture": *st.gesture.lock().unwrap() })
        }
        "recents" => Value::Array(items::recents().await),
        "shot" => actions::do_screenshot(&app, capture::Rect::from_json(&arg(0)), false).await,
        "region:pick" if actions::blocked(&app).is_some() => Value::Null, // e.g. a delayed shot is counting down
        "region:pick" => {
            let s = settings::load();
            actions::hide_main(&app);
            if !recorder::active() { tokio::time::sleep(std::time::Duration::from_millis(450)).await; } // gone before the screen is frozen
            let mut init = if arg(0).is_object() { arg(0) } else { json!({}) };
            for k in ["dim", "badge", "ratios"] { init[k] = s[k].clone(); }
            let res = actions::pick_region(&app, init).await;
            if res["busy"] == true { return Ok(Value::Null); } // another capture owns the screen: leave the windows alone
            if res.is_null() { let _ = show_main(&app); } // on success the caller captures right away, so the window stays hidden
            res
        }
        "rec:start" => recording::start(&app, capture::Rect::from_json(&arg(0))).await,
        "rec:pause" | "rec:resume" => { recording::pause_resume(&app).await; Value::Null }
        "rec:stop" => recording::stop(&app).await,
        "toolbar:pause" => { actions::pause_resume(&app); Value::Null }
        "toolbar:stop" => { actions::stop(&app); Value::Null }
        "toolbar:shot" => { actions::toolbar_shot(&app); Value::Null }
        "paint:toggle" => { actions::paint_toggle(&app); Value::Null }
        "paint:cmd" => {
            let c = sarg(0);
            if st.paint_open.load(Ordering::SeqCst) && ["tool", "color", "width", "undo", "redo", "clear"].contains(&c.as_str()) { live::send(&app, &c, arg(1)); }
            Value::Null
        }
        "live:text" => { live::text(&app, arg(0)).await; Value::Null }
        "live:down" => { live::down(&app); Value::Null }
        "livetext:done" => { live::text_done(&app, &sarg(0)); Value::Null }
        "editor:meta" => windows::editor_meta(),
        "meter:monitors" => meters::monitors(&app),
        "meter:start" => meters::start(&app, &sarg(0)),
        "meter:stop" => { if let Some(id) = arg(0).as_u64() { meters::stop(id); } Value::Null }
        "onboard:open" => { windows::open_onboard(&app); json!(true) }
        "onboard:init" => windows::onboard_init(*st.gesture.lock().unwrap()),
        "onboard:done" => { if let Some(w) = app.get_webview_window("onboard") { let _ = w.destroy(); } Value::Null }
        "editor:open" => actions::open_editor(&app, &sarg(0)),
        c if c.starts_with("trim:") && window.label() == "trim" => windows::trim_call(&app, c, arg(0)).await,
        "trim:open" => {
            let Some(f) = items::video_path(&sarg(0)) else { return Ok(json!({ "error": "file" })) };
            if recorder::active() { return Ok(json!({ "error": "recording" })); }
            if windows::trim_busy() { return Ok(json!({ "error": "busy" })); }
            // results go beside the source only when Frameo manages it or the user picked it; anything else (a dropped file) goes to the Compress folder
            let beside = st.picked.lock().unwrap().contains(&f) || items::item_path(&f.to_string_lossy()).is_some();
            let out = if beside { f.parent().map(PathBuf::from).unwrap_or_default() } else { PathBuf::from(settings::get_str("compressDir")) };
            windows::open_trim(&app, f, out)
        }
        "compress:probe" => {
            let Some(src) = items::video_path(&sarg(0)) else { return Ok(json!({ "error": "Not a readable video file." })) };
            match compress::probe(&src).await {
                Ok(i) => { let mut plans = serde_json::Map::new(); for k in compress::KEYS { plans.insert(k.into(), compress::plan_json(&i, k)); } json!({ "info": compress::info_json(&i), "plans": plans }) }
                Err(e) => json!({ "error": e }),
            }
        }
        "compress:start" => {
            if recorder::active() { return Ok(json!({ "error": "recording" })); }
            if st.compress_job.lock().unwrap().is_some() { return Ok(json!({ "error": "busy" })); }
            let out_dir = PathBuf::from(settings::get_str("compressDir"));
            let Some(src) = items::video_path(&sarg(0)) else { return Ok(json!({ "error": "plan", "message": "Not a readable video file." })) };
            let info = match compress::probe(&src).await { Ok(i) => i, Err(e) => return Ok(json!({ "error": "plan", "message": e })) };
            let pl = match compress::plan(&info, &sarg(1)) { Ok(p) => p, Err(r) => return Ok(json!({ "error": "plan", "message": r })) };
            if let Err((code, m)) = compress::preflight(&pl, &out_dir) { return Ok(json!({ "error": code, "message": m })); }
            let replace = arg(2) == true;
            let cancel = ffjob::Cancel::default();
            *st.compress_job.lock().unwrap() = Some(cancel.clone());
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                let a = app2.clone();
                let r = compress::run(&info, &pl, &out_dir, &cancel, |p| actions::to_main(&a, "compress:progress", p)).await;
                let d = match r {
                    Ok((path, bytes)) => {
                        let st = app2.state::<AppState>();
                        let may = st.picked.lock().unwrap().contains(&info.file) || items::item_path(&info.file.to_string_lossy()).is_some();
                        let trashed = replace && may && trash::delete(&info.file).is_ok();
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        actions::notify("Compression finished", &name);
                        json!({ "path": path, "name": name, "bytes": bytes, "origBytes": info.bytes, "trashed": trashed })
                    }
                    Err(ffjob::JobErr::Cancelled) => json!({ "cancelled": true }),
                    Err(ffjob::JobErr::Msg(m)) => json!({ "error": "failed", "message": m }),
                };
                *app2.state::<AppState>().compress_job.lock().unwrap() = None;
                actions::to_main(&app2, "compress:done", d);
            });
            json!({ "started": true })
        }
        "compress:cancel" => { if let Some(c) = st.compress_job.lock().unwrap().as_ref() { c.cancel(); } Value::Null }
        "toolbar:drag" => { let _ = window.start_dragging(); Value::Null }
        "toolbar:move" => {
            let (x, y) = (arg(0).as_f64(), arg(1).as_f64());
            if let (Some(x), Some(y)) = (x.filter(|v| v.is_finite()), y.filter(|v| v.is_finite())) { let _ = window.set_position(tauri::LogicalPosition::new(x.round(), y.round())); }
            Value::Null
        }
        "overlay:init" => st.overlay.lock().unwrap().as_ref().map_or(Value::Null, |(init, _)| init.clone()),
        "overlay:done" => { let r = arg(0); actions::overlay_done(&app, if r.is_null() { None } else { Some(r) }); Value::Null }
        "item:delete" => json!(items::item_path(&sarg(0)).is_some_and(|f| trash::delete(f).is_ok())),
        "item:reveal" => { if let Some(f) = items::item_path(&sarg(0)) { let _ = app.opener().reveal_item_in_dir(f); } Value::Null }
        "item:open" => match items::item_path(&sarg(0)) {
            Some(f) => json!(app.opener().open_path(f.to_string_lossy(), None::<&str>).err().map(|e| e.to_string()).unwrap_or_default()),
            None => json!(""),
        },
        "item:copy" => {
            let Some(f) = items::item_path(&sarg(0)).filter(|f| items::is_image(f)) else { return Ok(json!(false)) };
            let rgba = tokio::task::spawn_blocking(move || image::open(f).map(|i| i.to_rgba8())).await.ok().and_then(Result::ok);
            json!(rgba.is_some_and(|i| { let (w, h) = i.dimensions(); app.clipboard().write_image(&tauri::image::Image::new_owned(i.into_raw(), w, h)).is_ok() }))
        }
        "item:copyPath" => json!(items::item_path(&sarg(0)).is_some_and(|f| app.clipboard().write_text(shell_path(&f.to_string_lossy())).is_ok())),
        "item:saveAs" => {
            let Some(f) = items::item_path(&sarg(0)) else { return Ok(json!({ "error": "file" })) };
            let dir = st.save_as_dir.lock().unwrap().clone().or_else(|| app.path().download_dir().ok()).unwrap_or_else(settings::home);
            let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (a, w) = (app.clone(), window.clone());
            let res = tokio::task::spawn_blocking(move || a.dialog().file().set_parent(&w).set_directory(dir).set_file_name(name).blocking_save_file()).await.ok().flatten();
            let Some(out) = res.and_then(|p| p.into_path().ok()) else { return Ok(Value::Null) };
            if items::real_of(&out.to_string_lossy()).as_deref() != Some(f.as_path()) && tokio::fs::copy(&f, &out).await.is_err() { return Ok(json!({ "error": "save" })); }
            *st.save_as_dir.lock().unwrap() = out.parent().map(PathBuf::from);
            let _ = app.clipboard().write_text(shell_path(&out.to_string_lossy()));
            json!({ "path": out })
        }
        "dir:choose" => {
            let start = Some(sarg(0)).filter(|s| !s.is_empty()).unwrap_or_else(|| settings::get_str("saveDir"));
            let (a, w) = (app.clone(), window.clone());
            let res = tokio::task::spawn_blocking(move || a.dialog().file().set_parent(&w).set_directory(start).blocking_pick_folder()).await.ok().flatten();
            res.and_then(|p| p.into_path().ok()).map_or(Value::Null, |p| json!(p))
        }
        "compress:pick" => {
            let (a, w) = (app.clone(), window.clone());
            let res = tokio::task::spawn_blocking(move || a.dialog().file().set_parent(&w).add_filter("Video", &["mp4", "webm", "mkv", "mov", "avi", "m4v"]).blocking_pick_file()).await.ok().flatten();
            let Some(p) = res.and_then(|p| p.into_path().ok()) else { return Ok(Value::Null) };
            if let Some(real) = items::real_of(&p.to_string_lossy()) { st.picked.lock().unwrap().insert(real); }
            json!(p)
        }
        "win:min" => { let _ = window.minimize(); Value::Null }
        "win:close" => { let _ = window.close(); Value::Null }
        "win:drag" => { let _ = window.start_dragging(); Value::Null }
        _ => json!({ "error": "unavailable" }), // not ported yet
    })
}

static QUIT_STOPPED: AtomicBool = AtomicBool::new(false);

/* Main-thread only: follow the GTK theme (tray + window icons) and monitor changes (Screen picker). */
fn watch_system(app: &AppHandle) {
    use gtk::prelude::*;
    tray::set_dark(tray::gtk_dark());
    if let Some(s) = gtk::Settings::default() {
        let on_theme = { let a = app.clone(); move |_: &gtk::Settings| { tray::set_dark(tray::gtk_dark()); tray::refresh_icons(&a); } };
        s.connect_gtk_theme_name_notify(on_theme.clone());
        s.connect_gtk_application_prefer_dark_theme_notify(on_theme);
    }
    if let Some(scr) = gtk::gdk::Screen::default() {
        let a = app.clone();
        scr.connect_monitors_changed(move |_| { let _ = a.emit_to("main", "displays", displays::list(&a)); }); // plug/unplug: a vanished choice falls back to primary
    }
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_entry(app))) // must be first: a second launch just shows the window
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![call, editor_bytes, editor_save, editor_copy, overlay_bytes, overlay_image])
        .setup(|app| {
            let h = app.handle();
            items::sweep_thumbs();
            capture::sweep_stale_tmp();
            let hidden = std::env::args().any(|a| a == "--hidden"); // autostart launches hidden, in the tray
            { let a = h.clone(); tauri::async_runtime::spawn(async move {
                let env = system::probe(&a).await; *a.state::<AppState>().env.lock().unwrap() = env;
                if !hidden { let b = a.clone(); let _ = a.run_on_main_thread(move || show_entry(&b)); } // the tour needs the env verdict first
            }); }
            watch_system(h);
            tray::create(h)?;
            keys::register(h);
            setup_gestures(h);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Frameo");
    app.run(|app, ev| match ev {
        // Close-to-tray: with the tray setting on, closing the main window hides it.
        RunEvent::WindowEvent { label, event: WindowEvent::CloseRequested { api, .. }, .. }
            if label == "main" && !tray::QUITTING.load(Ordering::SeqCst) && settings::load()["tray"] == true => {
            api.prevent_close();
            if let Some(w) = app.get_webview_window("main") { let _ = w.hide(); }
        }
        // Last window closed with the tray off, mid-recording: stop + save first, then quit.
        RunEvent::ExitRequested { code: None, api, .. } if recorder::active() && !QUIT_STOPPED.load(Ordering::SeqCst) => { api.prevent_exit(); quit(app); }
        // Saving on quit closes the toolbar, the last window: wait for quit() to finish and call exit itself.
        RunEvent::ExitRequested { code: None, api, .. } if QUIT_STOPPED.load(Ordering::SeqCst) => api.prevent_exit(),
        // Last window gone: stay alive in the tray unless Quit was chosen or the tray setting is off.
        RunEvent::ExitRequested { code: None, api, .. } if !tray::QUITTING.load(Ordering::SeqCst) && settings::load()["tray"] == true => api.prevent_exit(),
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == "overlay" => actions::overlay_done(app, None),
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == "trim" => windows::trim_closed(),
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == "editor" => windows::editor_closed(),
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == "onboard" => {
            settings::save(&json!({ "onboarded": true }));
            if !tray::QUITTING.load(Ordering::SeqCst) { let _ = show_main(app); }
        }
        // The WM keeps the ink overlay above the toolbar: follow the toolbar's rect so it stays clickable while drawing.
        RunEvent::WindowEvent { label, event: WindowEvent::Moved(_), .. } if label == "toolbar" && app.state::<AppState>().paint_open.load(Ordering::SeqCst) => live::set_cut(app, "toolbar", recording::toolbar_rect(app)),
        RunEvent::Exit => {
            gestures::stop(); recorder::kill(); windows::trim_cancel(); meters::stop_all();
            if let Some(c) = app.state::<AppState>().compress_job.lock().unwrap().as_ref() { c.cancel(); }
            if let Some(b) = app.state::<AppState>().rec_base.lock().unwrap().take() { let _ = fs::remove_file(b); }
            capture::cleanup_tmp();
        }
        _ => {}
    });
}
