// settings.json in ~/.config/frameo (the same file the Electron build used). Port of src/settings.js:
// whitelist + type/range check; unknown keys and invalid values are dropped and the previous value stays.
use serde_json::{json, Map, Value};
use std::{fs, path::PathBuf, sync::Mutex};

static CACHE: Mutex<Option<Value>> = Mutex::new(None);
const NESTED: [&str; 4] = ["shot", "rec", "audio", "keys"];
const KEY_NAMES: [&str; 5] = ["shotFull", "shotRegion", "rec", "pause", "paint"];

pub fn home() -> PathBuf { std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into()) }
pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("frameo")
}
fn file() -> PathBuf { config_dir().join("settings.json") }

pub fn defaults() -> Value {
    json!({
        "saveDir": home().join("Pictures").join("Frameo"), "compressDir": home().join("Downloads"),
        "screen": "primary", "theme": "light", "img": "png", "vid": "mp4", "quality": "High", "fps": 30,
        "dim": 42, "cd": 3, "shotDelay": 0, "editAfterShot": false, "badge": true, "ratios": true, "launch": false, "tray": true, "tapShot": 4, "onboarded": false,
        "shot": { "w": 1280, "h": 720 }, "rec": { "w": 1280, "h": 720 },
        "audio": { "sys": true, "mic": false, "spk": false },
        "mic": "", "sink": "",
        "keys": { "shotFull": "Control+Alt+1", "shotRegion": "Control+Alt+2", "rec": "Control+Alt+3", "pause": "Control+Alt+P", "paint": "Control+Alt+A" }
    })
}

fn st(v: &Value, max: usize) -> Option<Value> {
    let s = v.as_str()?; let t = s.trim();
    if t.is_empty() || s.chars().count() > max { None } else { Some(json!(t)) }
}
fn num(v: &Value, lo: f64, hi: f64) -> Option<Value> {
    let n = v.as_f64().filter(|n| n.is_finite())?;
    Some(json!(n.round().min(hi).max(lo) as i64))
}
fn normalize(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in p.split('/') { match part { "" | "." => {} ".." => { out.pop(); } x => out.push(x) } }
    let mut s = format!("/{}", out.join("/"));
    if p.ends_with('/') && s != "/" { s.push('/'); }
    s
}
fn abs_dir(v: &Value) -> Option<Value> { let s = st(v, 4096)?; let s = s.as_str()?; if s.starts_with('/') { Some(json!(normalize(s))) } else { None } }
fn one_of(v: &Value, list: &[&str]) -> Option<Value> { v.as_str().filter(|s| list.contains(s)).map(|s| json!(s)) }
fn boolean(v: &Value) -> Option<Value> { v.as_bool().map(Value::Bool) }
fn obj_of(v: &Value, f: impl Fn(&Map<String, Value>) -> Map<String, Value>) -> Option<Value> {
    let m = f(v.as_object()?); if m.is_empty() { None } else { Some(Value::Object(m)) }
}
fn dims(v: &Value) -> Option<Value> {
    obj_of(v, |o| { let mut m = Map::new(); for k in ["w", "h"] { if let Some(n) = o.get(k).and_then(|x| num(x, 16.0, 16384.0)) { m.insert(k.into(), n); } } m })
}
pub fn key_ok(k: &str) -> bool {
    const MODS: [&str; 7] = ["Control", "Ctrl", "Alt", "Shift", "Super", "Meta", "CommandOrControl"];
    let parts: Vec<&str> = k.split('+').collect();
    let (last, mods) = parts.split_last().unwrap();
    (1..=12).contains(&last.len()) && last.chars().all(|c| c.is_ascii_alphanumeric()) && mods.iter().all(|m| MODS.contains(m))
}
fn check(k: &str, v: &Value) -> Option<Value> {
    match k {
        "saveDir" | "compressDir" => abs_dir(v),
        "screen" => {
            let s = match v { Value::Number(n) => n.to_string(), Value::String(s) => s.clone(), _ => return None };
            let ok = s == "primary" || s == "all" || ((1..=18).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit()));
            if ok { Some(json!(s)) } else { None }
        }
        "theme" => one_of(v, &["light", "dark"]), "img" => one_of(v, &["png", "jpg", "webp"]), "vid" => one_of(v, &["mp4", "webm"]),
        "quality" => one_of(v, &["Low", "Medium", "High"]),
        "fps" => num(v, 5.0, 60.0), "dim" => num(v, 0.0, 100.0), "cd" => num(v, 0.0, 10.0), "shotDelay" => num(v, 0.0, 10.0),
        "tapShot" => v.as_f64().filter(|n| [0.0, 3.0, 4.0].contains(n)).map(|n| json!(n as i64)),
        "editAfterShot" | "badge" | "ratios" | "launch" | "tray" | "onboarded" => boolean(v),
        "shot" | "rec" => dims(v),
        "audio" => obj_of(v, |o| { let mut m = Map::new(); for k in ["sys", "mic", "spk"] { if let Some(b) = o.get(k).and_then(Value::as_bool) { m.insert(k.into(), json!(b)); } } m }),
        "mic" | "sink" => if v.as_str() == Some("") { Some(json!("")) } else { st(v, 300) },
        "keys" => obj_of(v, |o| { let mut m = Map::new(); for k in KEY_NAMES { if let Some(s) = o.get(k).and_then(Value::as_str) { let t = s.trim(); if key_ok(t) { m.insert(k.into(), json!(t)); } } } m }),
        _ => None,
    }
}
pub fn sanitize(patch: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    if let (Some(p), Value::Object(d)) = (patch.as_object(), defaults()) {
        for k in d.keys() { if let Some(v) = p.get(k).and_then(|v| check(k, v)) { out.insert(k.clone(), v); } }
    }
    out
}
fn merge(base: &Value, patch: &Map<String, Value>) -> Value {
    let mut b = base.as_object().cloned().unwrap_or_default();
    for (k, v) in patch {
        if NESTED.contains(&k.as_str()) {
            let mut inner = b.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
            if let Some(o) = v.as_object() { for (ik, iv) in o { inner.insert(ik.clone(), iv.clone()); } }
            b.insert(k.clone(), Value::Object(inner));
        } else { b.insert(k.clone(), v.clone()); }
    }
    Value::Object(b)
}

pub fn load() -> Value {
    let mut c = CACHE.lock().unwrap();
    if let Some(v) = c.as_ref() { return v.clone(); }
    let saved = match fs::read_to_string(file()) {
        Ok(s) => match serde_json::from_str::<Value>(&s) { Ok(v) => sanitize(&v), Err(_) => { let _ = fs::copy(file(), file().with_extension("json.bad")); Map::new() } },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(), // first run
        Err(_) => { let _ = fs::copy(file(), file().with_extension("json.bad")); Map::new() } // corrupt: keep a copy before defaults take over
    };
    let v = merge(&defaults(), &saved);
    *c = Some(v.clone());
    v
}
pub fn save(raw: &Value) -> Value {
    let patch = sanitize(raw);
    let next = merge(&load(), &patch);
    let f = file();
    if let Some(d) = f.parent() { let _ = fs::create_dir_all(d); }
    let tmp = f.with_extension("json.tmp"); // atomic: a crash mid-write can't leave a truncated settings.json
    if fs::write(&tmp, serde_json::to_string_pretty(&next).unwrap()).is_ok() { let _ = fs::rename(&tmp, &f); }
    *CACHE.lock().unwrap() = Some(next.clone());
    next
}
pub fn get_str(k: &str) -> String { load().get(k).and_then(Value::as_str).unwrap_or_default().to_string() }
