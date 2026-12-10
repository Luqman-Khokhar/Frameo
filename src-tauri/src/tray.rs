// Tray icon + menu. Port of setTray/updateTray/traySaved in src/main.js and src/icons.js.
// Icons follow the system (GTK) theme, not Frameo's own light/dark setting: white glyph on a dark panel, black on a light one.
use crate::{actions, settings};
use std::{sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Mutex}, time::{Duration, Instant}};
use tauri::{image::Image, menu::{Menu, MenuItem, PredefinedMenuItem}, tray::TrayIconBuilder, AppHandle, Manager, Wry};

static DARK: AtomicBool = AtomicBool::new(false); // set on the GTK main thread only (gtk is not thread-safe)
static STATE: Mutex<&str> = Mutex::new("idle"); // 'idle' | 'rec' | 'saved'
static FLASH: Mutex<Option<Instant>> = Mutex::new(None); // "Screenshot saved" menu line shown until then
static SAVED_GEN: AtomicU64 = AtomicU64::new(0);
pub static QUITTING: AtomicBool = AtomicBool::new(false);

pub fn set_dark(d: bool) { DARK.store(d, Ordering::Relaxed); }
pub fn gtk_dark() -> bool {
    gtk::Settings::default().is_some_and(|s| {
        use gtk::prelude::*;
        s.is_gtk_application_prefer_dark_theme() || s.gtk_theme_name().is_some_and(|n| n.to_lowercase().contains("dark"))
    })
}
pub fn window_icon() -> Image<'static> {
    let b: &[u8] = if DARK.load(Ordering::Relaxed) { include_bytes!("../../assets/icon-dark.png") } else { include_bytes!("../../assets/icon-light.png") };
    Image::from_bytes(b).expect("icon")
}
fn tray_icon(state: &str) -> Image<'static> {
    let b: &[u8] = match (state, DARK.load(Ordering::Relaxed)) {
        ("rec", true) => include_bytes!("../../assets/tray-rec-white.png"), ("rec", false) => include_bytes!("../../assets/tray-rec-black.png"),
        ("saved", true) => include_bytes!("../../assets/tray-saved-white.png"), ("saved", false) => include_bytes!("../../assets/tray-saved-black.png"),
        (_, true) => include_bytes!("../../assets/tray-white.png"), (_, false) => include_bytes!("../../assets/tray-black.png"),
    };
    Image::from_bytes(b).expect("tray icon")
}

fn fmt(ms: u64) -> String { let t = ms / 1000; format!("{:02}:{:02}", t / 60, t % 60) }
fn flashing() -> bool { FLASH.lock().unwrap().is_some_and(|t| Instant::now() < t) }

fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let k = settings::load()["keys"].clone();
    let acc = |n: &str| k[n].as_str().map(String::from);
    let m = Menu::new(app)?;
    let item = |id: &str, label: &str, enabled: bool, a: Option<String>| MenuItem::with_id(app, id, label, enabled, a);
    let (active, paused, ms) = actions::rec_status(app);
    if active {
        let flash = if flashing() { "  ·  Screenshot saved" } else { "" };
        m.append(&item("status", &format!("{}  {}{}", if paused { "Paused" } else { "Recording" }, fmt(ms), flash), false, None)?)?;
        m.append(&item("pause", if paused { "Resume" } else { "Pause" }, true, acc("pause"))?)?;
        m.append(&item("stop", "Stop recording", true, acc("rec"))?)?;
    } else {
        if flashing() { m.append(&item("status", "Screenshot saved · path copied", false, None)?)?; }
        m.append(&item("shot", "Capture screen", true, acc("shotFull"))?)?;
        m.append(&item("region", "Capture region…", true, acc("shotRegion"))?)?;
        m.append(&item("rec", "Record screen", true, acc("rec"))?)?;
    }
    m.append(&PredefinedMenuItem::separator(app)?)?;
    m.append(&item("open", "Open Frameo", true, None)?)?;
    m.append(&item("quit", "Quit", true, None)?)?;
    Ok(m)
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id("main")
        .icon(tray_icon("idle")).tooltip("Frameo").menu(&menu(app)?).show_menu_on_left_click(true)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "shot" => actions::shot_full(app),
            "region" => actions::shot_region(app),
            "rec" => actions::rec_toggle(app),
            "pause" => actions::pause_resume(app),
            "stop" => actions::stop(app),
            "open" => { let _ = crate::show_main(app); }
            "quit" => { QUITTING.store(true, Ordering::SeqCst); app.exit(0); }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/* Rebuild the menu (state, timer, shortcut labels) and tooltip. */
pub fn update(app: &AppHandle) {
    let Some(t) = app.tray_by_id("main") else { return };
    if let Ok(m) = menu(app) { let _ = t.set_menu(Some(m)); }
    let (active, paused, ms) = actions::rec_status(app);
    let _ = t.set_tooltip(Some(if active { format!("Frameo — {} {}", if paused { "paused" } else { "recording" }, fmt(ms)) } else { "Frameo".into() }));
}
fn set_icon(app: &AppHandle, state: &'static str) {
    *STATE.lock().unwrap() = state;
    if let Some(t) = app.tray_by_id("main") { let _ = t.set_icon(Some(tray_icon(state))); }
}
/* Re-apply icons after a system theme flip. */
pub fn refresh_icons(app: &AppHandle) {
    let s = *STATE.lock().unwrap();
    set_icon(app, s);
    for w in app.webview_windows().values() { let _ = w.set_icon(window_icon()); }
}
pub fn set_recording(app: &AppHandle, recording: bool) {
    SAVED_GEN.fetch_add(1, Ordering::SeqCst);
    set_icon(app, if recording { "rec" } else { "idle" });
    update(app);
}
/* Quiet screenshot saved: green dot + menu line for 4 s. */
pub fn saved(app: &AppHandle) {
    let g = SAVED_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    *FLASH.lock().unwrap() = Some(Instant::now() + Duration::from_secs(4));
    set_icon(app, "saved"); update(app);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4));
        if SAVED_GEN.load(Ordering::SeqCst) == g && !actions::rec_status(&app).0 { set_recording(&app, false); }
    });
}
/* Screenshot taken during a recording in tray mode: menu line only. */
pub fn flash(app: &AppHandle) { *FLASH.lock().unwrap() = Some(Instant::now() + Duration::from_millis(2500)); update(app); }
