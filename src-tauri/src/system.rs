// Environment probing: session type, ffmpeg, capture helper, PulseAudio/PipeWire devices. Port of src/system.js.
use serde_json::{json, Value};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tauri::{AppHandle, Manager};
use tokio::process::Command;

/* stdout of a command that exits 0 within 4 s, else None. */
pub async fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let fut = Command::new(cmd).args(args).stdin(Stdio::null()).kill_on_drop(true).output();
    match tokio::time::timeout(Duration::from_secs(4), fut).await {
        Ok(Ok(o)) if o.status.success() => Some(String::from_utf8_lossy(&o.stdout).into_owned()),
        _ => None,
    }
}

pub fn helper_path(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(r) = app.path().resource_dir() { let p = r.join("bin").join("xcap"); if p.is_file() { return Some(p); } }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("native").join("xcap");
    if dev.is_file() { Some(dev) } else { None }
}

fn truthy(v: Option<&Value>) -> bool {
    match v { None | Some(Value::Null) => false, Some(Value::Bool(b)) => *b, Some(Value::String(s)) => !s.is_empty(), Some(Value::Number(n)) => n.as_f64() != Some(0.0), _ => true }
}
async fn pactl_list(kind: &str) -> Vec<Value> {
    if let Some(j) = run("pactl", &["-f", "json", "list", kind]).await {
        if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(&j) {
            return a.iter().map(|d| {
                let name = d.get("name").and_then(Value::as_str).unwrap_or_default();
                let desc = d.get("description").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(name);
                json!({ "name": name, "description": desc, "monitor": truthy(d.get("monitor_of_sink")) || name.ends_with(".monitor") })
            }).collect();
        }
    }
    let Some(s) = run("pactl", &["list", "short", kind]).await else { return vec![] };
    s.lines().filter(|l| !l.is_empty()).filter_map(|l| l.split('\t').nth(1)).map(|n| json!({ "name": n, "description": n, "monitor": n.ends_with(".monitor") })).collect()
}

pub async fn probe(app: &AppHandle) -> Value {
    let (sinks, sources, def) = tokio::join!(pactl_list("sinks"), pactl_list("sources"), run("pactl", &["get-default-sink"]));
    let mics: Vec<Value> = sources.into_iter().filter(|s| !truthy(s.get("monitor"))).collect();
    let session = std::env::var("XDG_SESSION_TYPE").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "x11".into());
    let ffmpeg = run("ffmpeg", &["-version"]).await.is_some();
    let def = def.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        .or_else(|| sinks.first().and_then(|s| s.get("name")).and_then(Value::as_str).map(String::from)).unwrap_or_default();
    json!({
        "session": session, "wayland": session.eq_ignore_ascii_case("wayland"),
        "ffmpeg": ffmpeg, "helper": helper_path(app).is_some(),
        "audioOk": !sinks.is_empty(), "sinks": sinks, "mics": mics, "defaultSink": def
    })
}
