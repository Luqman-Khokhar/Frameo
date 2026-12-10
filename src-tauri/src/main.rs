// Frameo on Tauri. Port of src/main.js, phase 1: main window, settings, environment, recents and item actions.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod displays;
mod items;
mod settings;
mod system;

use serde_json::{json, Value};
use std::{collections::HashSet, path::PathBuf, sync::Mutex};
use tauri::{webview::PageLoadEvent, AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

#[derive(Default)]
struct AppState {
    picked: Mutex<HashSet<PathBuf>>, // real paths the user chose in the compress file dialog
    save_as_dir: Mutex<Option<PathBuf>>,
}

const BRIDGE_MAIN: &str = include_str!("../bridge/main.js");

/* The webview may load previews only from the folders Frameo manages. */
fn allow_assets(app: &AppHandle) {
    let sc = app.asset_protocol_scope();
    for k in ["saveDir", "compressDir"] { let _ = sc.allow_directory(settings::get_str(k), false); }
}

fn show_main(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("main") { w.show()?; w.unminimize()?; return w.set_focus(); }
    allow_assets(app);
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Frameo").inner_size(480.0, 690.0).maximizable(false).decorations(false)
        .background_color(tauri::window::Color(0xF4, 0xF3, 0xF0, 0xFF))
        .initialization_script(BRIDGE_MAIN)
        .on_page_load(|w, p| if p.event() == PageLoadEvent::Finished { lock_size(&w.as_ref().window(), 480.0, 690.0) })
        .build()?;
    Ok(())
}

/* GTK grows a frameless window built at a fixed size by a phantom 32px titlebar. Re-applying the size once the window
   is mapped (first page load) sticks, so fixed-size windows are created resizable and locked here. */
fn lock_size(w: &tauri::Window, lw: f64, lh: f64) {
    let _ = w.set_size(tauri::LogicalSize::new(lw, lh));
    let _ = w.set_resizable(false);
}

/* Quoted for pasting into a shell. */
fn shell_path(p: &str) -> String {
    if !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_' || "@%+=:,./-".contains(c)) { p.into() } else { format!("'{}'", p.replace('\'', "'\\''")) }
}

/* Every renderer request lands here, mirroring Electron's ipcMain.handle channels. Only the main window may call. */
#[tauri::command]
async fn call(app: AppHandle, window: WebviewWindow, ch: String, args: Vec<Value>) -> Result<Value, String> {
    if window.label() != "main" { return Err("forbidden".into()); }
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let sarg = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or_default().to_string();
    let st = app.state::<AppState>();
    Ok(match ch.as_str() {
        "state" => json!({ "settings": settings::load(), "env": system::probe(&app).await, "displays": displays::list(&app),
                           "recording": { "active": false, "paused": false }, "platform": "linux" }),
        "settings:save" => { let after = settings::save(&arg(0)); allow_assets(&app); json!({ "settings": after, "failedKeys": [] }) }
        "recents" => Value::Array(items::recents().await),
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

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![call])
        .setup(|app| {
            items::sweep_thumbs();
            if !std::env::args().any(|a| a == "--hidden") { show_main(app.handle())?; }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Frameo");
}
