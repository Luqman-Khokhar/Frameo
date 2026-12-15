// Global shortcuts from settings.keys. Returns the names that could not be registered (taken or invalid).
use crate::{actions, settings};
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub const NAMES: [&str; 5] = ["shotFull", "shotRegion", "rec", "pause", "paint"];

pub fn register(app: &AppHandle) -> Vec<String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let keys = settings::load()["keys"].clone();
    NAMES.iter().filter(|&&name| {
        let ok = keys[name].as_str().and_then(|a| a.parse::<Shortcut>().ok()).is_some_and(|sc| {
            gs.on_shortcut(sc, move |app, _, e| if e.state() == ShortcutState::Pressed { actions::key(app, name) }).is_ok()
        });
        !ok
    }).map(|n| n.to_string()).collect()
}
