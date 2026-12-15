// Display list in the shape src/displays.js produced under Electron: bounds/workArea in DIPs, phys in X root pixels.
use serde_json::{json, Value};
use tauri::AppHandle;

/* Stable numeric id from the output name (Electron ids were numeric; settings.screen stores one). */
fn id_of(name: &str) -> u64 { let mut h: u32 = 0x811c9dc5; for b in name.bytes() { h ^= b as u32; h = h.wrapping_mul(0x01000193); } h as u64 }
fn dip(x: i32, y: i32, w: u32, h: u32, s: f64) -> Value {
    json!({ "x": (x as f64 / s).round() as i64, "y": (y as f64 / s).round() as i64, "width": (w as f64 / s).round() as i64, "height": (h as f64 / s).round() as i64 })
}

/* Setting value ('primary' | 'all' | display id) -> (all displays, target display, physical rect for "full screen" or None = whole X root).
   Unknown ids and single-display systems fall back to the primary display. Port of displays.current(). */
pub struct Current { pub list: Vec<Value>, pub display: Value, pub rect: Option<crate::capture::Rect> }
pub fn current(app: &AppHandle) -> Current {
    let list = list(app);
    let setting = crate::settings::get_str("screen");
    let primary = list.iter().find(|d| d["primary"] == true).or(list.first()).cloned().unwrap_or(Value::Null);
    let multi = list.len() > 1;
    if multi && setting == "all" { return Current { list, display: primary, rect: None }; }
    let hit = if multi { list.iter().find(|d| d["id"].to_string() == setting).cloned() } else { None };
    let display = hit.unwrap_or(primary);
    let rect = if multi { let p = &display["phys"]; Some(crate::capture::Rect { x: p["x"].as_i64().unwrap_or(0), y: p["y"].as_i64().unwrap_or(0), w: p["w"].as_i64().unwrap_or(0) & !1, h: p["h"].as_i64().unwrap_or(0) & !1 }) } else { None };
    Current { list, display, rect }
}

pub fn list(app: &AppHandle) -> Vec<Value> {
    let mut ms = app.available_monitors().unwrap_or_default();
    let primary = app.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    ms.sort_by_key(|m| (m.position().x, m.position().y));
    ms.iter().enumerate().map(|(i, m)| {
        let name = m.name().cloned().unwrap_or_else(|| format!("screen{i}"));
        let (p, z, s) = (m.position(), m.size(), m.scale_factor());
        let wa = m.work_area();
        let is_primary = primary.as_deref() == Some(name.as_str()) || (primary.is_none() && i == 0);
        json!({
            "id": id_of(&name), "primary": is_primary, "scale": s,
            "bounds": dip(p.x, p.y, z.width, z.height, s), "workArea": dip(wa.position.x, wa.position.y, wa.size.width, wa.size.height, s),
            "phys": { "x": p.x, "y": p.y, "w": z.width, "h": z.height },
            "label": format!("Screen {} · {}×{}{}", i + 1, z.width, z.height, if is_primary { " (primary)" } else { "" })
        })
    }).collect()
}
