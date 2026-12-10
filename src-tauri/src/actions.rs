// Capture actions triggered from the tray, global shortcuts and the touchpad gesture.
// Phase 2 placeholders: screenshot, region and recording land in phases 3-4.
use tauri::AppHandle;

/* (active, paused, elapsed ms) of the current recording. */
pub fn rec_status(_app: &AppHandle) -> (bool, bool, u64) { (false, false, 0) }

pub fn shot_full(_app: &AppHandle) { eprintln!("frameo: screenshot not ported yet"); }
pub fn shot_region(_app: &AppHandle) { eprintln!("frameo: region screenshot not ported yet"); }
pub fn rec_toggle(_app: &AppHandle) { eprintln!("frameo: recording not ported yet"); }
pub fn pause_resume(_app: &AppHandle) {}
pub fn stop(_app: &AppHandle) {}
pub fn paint_toggle(_app: &AppHandle) {}
/* N-finger touchpad tap: quiet full-screen screenshot (path to clipboard, green dot on the tray). */
pub fn tap_shot(_app: &AppHandle) { eprintln!("frameo: tap screenshot not ported yet"); }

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
