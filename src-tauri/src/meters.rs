// Live level meters for System audio / Speaker output. WebKitGTK's getUserMedia lists microphones only, never sink monitors,
// so the main bridge offers each sink's monitor as a synthetic input fed by these levels (see bridge/main.js).
use serde_json::{json, Value};
use std::{collections::HashMap, process::Stdio, sync::{atomic::{AtomicU64, Ordering}, Mutex}};
use tauri::{AppHandle, Emitter, Manager};
use tokio::{io::AsyncReadExt, process::{Child, Command}};

static NEXT: AtomicU64 = AtomicU64::new(1);
static LIVE: Mutex<Option<HashMap<u64, Child>>> = Mutex::new(None);
const MAX: usize = 4;

fn sinks(app: &AppHandle) -> Vec<Value> {
    app.state::<crate::AppState>().env.lock().unwrap()["sinks"].as_array().cloned().unwrap_or_default()
}
/* [{ name, description }] of every output device, for the bridge's synthetic "Monitor of <description>" inputs. */
pub fn monitors(app: &AppHandle) -> Value {
    json!(sinks(app).iter().map(|s| json!({ "name": s["name"], "description": s["description"] })).collect::<Vec<_>>())
}
/* Start reading one sink's monitor; emits "meter" { id, v } (peak 0..1) about every 25 ms to the main window. */
pub fn start(app: &AppHandle, sink: &str) -> Value {
    if !sinks(app).iter().any(|s| s["name"] == sink) { return json!({ "error": "device" }); }
    if LIVE.lock().unwrap().as_ref().is_some_and(|m| m.len() >= MAX) { return json!({ "error": "busy" }); }
    let child = Command::new("parec").args(["-d", &format!("{sink}.monitor"), "--raw", "--format=s16le", "--rate=8000", "--channels=1", "--latency-msec=30"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn();
    let Ok(mut child) = child else { return json!({ "error": "parec" }) };
    let Some(mut out) = child.stdout.take() else { return json!({ "error": "parec" }) };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    LIVE.lock().unwrap().get_or_insert_with(HashMap::new).insert(id, child);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut buf = [0u8; 400]; // 200 samples = 25 ms at 8 kHz
        while let Ok(n) = out.read_exact(&mut buf).await {
            if n == 0 { break; }
            let peak = buf.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap_or(0) as f64 / 32768.0;
            if app.emit_to("main", "meter", json!({ "id": id, "v": (peak * 1000.0).round() / 1000.0 })).is_err() { break; }
        }
        stop(id);
    });
    json!({ "id": id })
}
pub fn stop(id: u64) { if let Some(m) = LIVE.lock().unwrap().as_mut() { m.remove(&id); } } // kill_on_drop ends parec
pub fn stop_all() { LIVE.lock().unwrap().take(); }
