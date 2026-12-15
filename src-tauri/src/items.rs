// Recent captures and the files Frameo is allowed to touch. Port of the items section of src/main.js.
use base64::Engine;
use serde_json::{json, Value};
use std::{collections::HashMap, fs, io::Cursor, path::{Path, PathBuf}, sync::Mutex, time::{Duration, SystemTime, UNIX_EPOCH}};
use crate::{settings, system};

/* path|mtime|size -> { thumb, dur }: a file is probed once, not on every refresh. */
static META: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);
const SAVED_EXT: [&str; 5] = ["png", "jpg", "webp", "mp4", "webm"];
const VIDEO_EXT: [&str; 6] = ["mp4", "webm", "mkv", "mov", "avi", "m4v"];

fn ext(n: &str) -> Option<&str> { n.rsplit_once('.').map(|(_, e)| e) }
/* ^(Screenshot|Recording) .*\.(png|jpg|webp|mp4|webm)$ */
pub fn is_saved_name(n: &str) -> bool { (n.starts_with("Screenshot ") || n.starts_with("Recording ")) && ext(n).is_some_and(|e| SAVED_EXT.contains(&e)) }
/* \((medium|low)\)( \(\d+\))?\.mp4$ */
pub fn is_compressed_name(n: &str) -> bool {
    let Some(s) = n.strip_suffix(".mp4") else { return false };
    let mut s = s;
    if let Some(x) = s.strip_suffix(')') { if let Some(i) = x.rfind(" (") { let d = &x[i + 2..]; if !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()) { s = &s[..i]; } } }
    s.ends_with("(medium)") || s.ends_with("(low)")
}
pub fn is_image(p: &Path) -> bool { p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "webp"].contains(&e)) }
pub fn real_of(p: &str) -> Option<PathBuf> { if p.is_empty() { None } else { fs::canonicalize(p).ok() } }

/* A capture or compressed copy sitting directly in the configured folders (symlinks resolved), else None. */
pub fn item_path(p: &str) -> Option<PathBuf> {
    let real = real_of(p).filter(|r| r.is_file())?;
    let (dir, name) = (real.parent()?, real.file_name()?.to_str()?);
    if Some(dir) == real_of(&settings::get_str("saveDir")).as_deref() && is_saved_name(name) { return Some(real.clone()); }
    if Some(dir) == real_of(&settings::get_str("compressDir")).as_deref() && is_compressed_name(name) { return Some(real.clone()); }
    None
}
/* A readable video file (compress / trim source). */
pub fn video_path(p: &str) -> Option<PathBuf> {
    real_of(p).filter(|r| r.is_file() && r.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXT.contains(&e.to_lowercase().as_str())))
}

fn mtime_ms(md: &fs::Metadata) -> f64 { md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0) }
fn cached(k: &str) -> Option<Value> { META.lock().unwrap().as_ref().and_then(|m| m.get(k).cloned()) }
fn put(k: String, v: Value) { META.lock().unwrap().get_or_insert_with(HashMap::new).insert(k, v); }
fn thumbs_dir() -> PathBuf { settings::config_dir().join("thumbs") }
fn data_url(png: &[u8]) -> String { format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)) }

fn shot_thumb(f: &Path) -> Option<String> {
    let img = image::open(f).ok()?;
    let h = ((img.height() as f64) * 112.0 / img.width().max(1) as f64).round().max(1.0) as u32;
    let mut out = Vec::new();
    img.resize_exact(112, h, image::imageops::FilterType::Triangle).write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some(data_url(&out))
}

pub async fn item_for(file: &Path) -> Option<Value> {
    let md = tokio::fs::metadata(file).await.ok()?;
    let name = file.file_name()?.to_string_lossy().into_owned();
    let kind = if name.starts_with("Recording ") { "rec" } else { "shot" };
    let (mtime, bytes) = (mtime_ms(&md), md.len());
    let mut it = json!({ "path": file, "name": name, "kind": kind, "mtime": mtime, "bytes": bytes, "dur": 0, "thumb": "" });
    let mk = format!("{}|{}|{}", file.display(), mtime, bytes);
    if let Some(Value::Object(m)) = cached(&mk) { for (k, v) in m { it[k] = v; } return Some(it); }
    if kind == "shot" {
        let f = file.to_path_buf();
        if let Ok(Some(t)) = tokio::task::spawn_blocking(move || shot_thumb(&f)).await { it["thumb"] = json!(t); put(mk, json!({ "thumb": t })); }
        return Some(it);
    }
    let dir = thumbs_dir(); let _ = fs::create_dir_all(&dir);
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
    let tp = dir.join(format!("{stem}-{}.png", mtime.round() as i64)); // mtime in the name: a replaced file never shows an old thumbnail
    let (fs_, tps) = (file.to_string_lossy().into_owned(), tp.to_string_lossy().into_owned());
    if !tp.exists() { system::run("ffmpeg", &["-y", "-loglevel", "error", "-ss", "0.3", "-i", &fs_, "-frames:v", "1", "-vf", "scale=112:-2", &tps]).await; }
    if let Ok(png) = tokio::fs::read(&tp).await { it["thumb"] = json!(data_url(&png)); }
    let dur = system::run("ffprobe", &["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", &fs_]).await
        .and_then(|s| s.trim().parse::<f64>().ok()).map_or(0, |d| d.round() as i64);
    it["dur"] = json!(dur);
    if it["thumb"] != "" && dur > 0 { put(mk, json!({ "thumb": it["thumb"], "dur": dur })); }
    Some(it)
}

/* Newest 12 captures in the save folder. */
pub async fn recents() -> Vec<Value> {
    let Ok(rd) = fs::read_dir(settings::get_str("saveDir")) else { return vec![] };
    let mut files: Vec<(PathBuf, f64)> = rd.flatten()
        .filter(|e| e.file_name().to_str().is_some_and(is_saved_name))
        .filter_map(|e| { let md = e.metadata().ok()?; Some((e.path(), mtime_ms(&md))) }) // a file can vanish between readdir and stat
        .collect();
    files.sort_by(|a, b| b.1.total_cmp(&a.1));
    files.truncate(12);
    let mut set = tokio::task::JoinSet::new();
    for (i, (p, _)) in files.into_iter().enumerate() { set.spawn(async move { (i, item_for(&p).await) }); }
    let mut out: Vec<(usize, Value)> = Vec::new();
    while let Some(r) = set.join_next().await { if let Ok((i, Some(v))) = r { out.push((i, v)); } }
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

/* Drop cached video thumbnails not touched for 30 days. */
pub fn sweep_thumbs() {
    let Ok(rd) = fs::read_dir(thumbs_dir()) else { return };
    let cutoff = SystemTime::now() - Duration::from_secs(30 * 86400);
    for e in rd.flatten() { if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < cutoff) { let _ = fs::remove_file(e.path()); } }
}
