// Screenshot pipeline: frames come from the xcap helper, which never outputs Frameo's own windows; ffmpeg encodes them.
// Port of src/capture.js (screenshot half; the recorder lands in phase 4).
use crate::system;
use serde_json::{json, Value};
use std::{fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::Stdio, sync::Mutex};
use tauri::AppHandle;
use tokio::process::Command;

pub const KEEP_TITLE: &str = "Frameo ink overlay"; // the live-drawing window: xcap keeps it in frames (native/xcap.c --keep-title)

#[derive(Clone, Copy, Debug)]
pub struct Rect { pub x: i64, pub y: i64, pub w: i64, pub h: i64 }
impl Rect {
    pub fn from_json(v: &Value) -> Option<Rect> {
        let n = |k: &str| v.get(k).and_then(Value::as_f64).filter(|f| f.is_finite());
        Some(Rect { x: n("x")?.round() as i64, y: n("y")?.round() as i64, w: n("w")?.round() as i64, h: n("h")?.round() as i64 })
    }
    pub fn json(&self) -> Value { json!({ "x": self.x, "y": self.y, "w": self.w, "h": self.h }) }
    /* Non-negative origin, even size (the encoders need it). */
    pub fn even(&self) -> Rect { Rect { x: self.x.max(0), y: self.y.max(0), w: self.w & !1, h: self.h & !1 } }
}
/* Geometry xcap reports: region + full screen size. */
#[derive(Clone, Copy, Debug)]
pub struct Geo { pub x: i64, pub y: i64, pub w: i64, pub h: i64, pub sw: i64, pub sh: i64 }

/* Private (0700) per-process temp dir: base snapshots contain the whole screen, so other local users must not read them. */
static TMP: Mutex<Option<PathBuf>> = Mutex::new(None);
const TMP_PREFIX: &str = "frameo-";
pub fn tmp(name: &str) -> PathBuf {
    let mut t = TMP.lock().unwrap();
    if t.as_ref().map_or(true, |d| !d.is_dir()) {
        let base = std::env::temp_dir();
        let pid = std::process::id();
        let mut i = 0u32;
        let dir = loop {
            let d = base.join(format!("{TMP_PREFIX}{pid}-{:x}{i}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos())));
            if fs::create_dir(&d).is_ok() { break d; }
            i += 1;
        };
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        *t = Some(dir);
    }
    t.as_ref().unwrap().join(name)
}
pub fn cleanup_tmp() { if let Some(d) = TMP.lock().unwrap().take() { let _ = fs::remove_dir_all(d); } }
/* Remove temp entries left by Frameo processes that no longer exist (crash / kill -9). */
pub fn sweep_stale_tmp() {
    let base = std::env::temp_dir();
    let Ok(rd) = fs::read_dir(&base) else { return };
    let me = std::process::id() as i32;
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = n.strip_prefix(TMP_PREFIX).and_then(|r| r.split('-').next()).and_then(|p| p.parse::<i32>().ok()) else { continue };
        if pid == me { continue; }
        let gone = unsafe { libc::kill(pid, 0) } == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        if gone { let _ = fs::remove_dir_all(e.path()); }
    }
}

/* Local time "YYYY-MM-DD HH-MM-SS". */
pub fn stamp() -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{}-{:02}-{:02} {:02}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}
pub fn unique_path(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{base}.{ext}"));
    let mut i = 2;
    while p.exists() { p = dir.join(format!("{base} ({i}).{ext}")); i += 1; }
    p
}

/* Run to completion; Err carries stderr (or the spawn error). */
pub async fn exec(cmd: &str, args: &[String]) -> Result<String, String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).kill_on_drop(true).output().await.map_err(|e| format!("{cmd}: {e}"))?;
    if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into_owned()) }
    else { let e = String::from_utf8_lossy(&o.stderr).trim().to_string(); Err(if e.is_empty() { format!("{cmd} exited with {}", o.status) } else { e }) }
}

/* xcap arguments that hide Frameo's windows (env overrides exist only for the negative-control test). */
pub fn excl_args() -> Vec<String> {
    vec!["--pid".into(), std::env::var("FRAMEO_TEST_PID").unwrap_or_else(|_| std::process::id().to_string()),
         "--class".into(), std::env::var("FRAMEO_TEST_CLASS").unwrap_or_else(|_| "frameo".into()),
         "--keep-title".into(), KEEP_TITLE.into()]
}
pub fn region_args(r: &Rect) -> Vec<String> { vec!["--region".into(), format!("{},{},{},{}", r.x, r.y, r.w, r.h)] }

/* Other applications' visible windows in physical px, bottom to top. Empty on any failure: the overlay then only drags. */
pub async fn windows(app: &AppHandle) -> Vec<Rect> {
    let Some(h) = system::helper_path(app) else { return Vec::new() };
    let mut args = excl_args();
    args.push("--list-windows".into());
    let Ok(out) = exec(&h.to_string_lossy(), &args).await else { return Vec::new() };
    out.lines().filter_map(|l| {
        let n: Vec<i64> = l.split_whitespace().filter_map(|s| s.parse().ok()).collect();
        (n.len() == 4).then(|| Rect { x: n[0], y: n[1], w: n[2], h: n[3] })
    }).collect()
}

/* One raw frame via the helper. base = the clean snapshot taken before Frameo's windows were shown (recording only). */
pub async fn grab_once(app: &AppHandle, rect: Option<Rect>, base: Option<&Path>, out: &Path, save_base: Option<&Path>) -> Result<Geo, String> {
    let h = system::helper_path(app).ok_or("Capture helper (xcap) is not built. Run: npm run build:native")?;
    let mut args = excl_args();
    if let Some(r) = rect { args.extend(region_args(&r)); }
    if let Some(b) = base { args.extend(["--base".into(), b.to_string_lossy().into_owned()]); }
    if let Some(b) = save_base { args.extend(["--save-base".into(), b.to_string_lossy().into_owned()]); }
    args.extend(["--once".into(), out.to_string_lossy().into_owned()]);
    let o = exec(&h.to_string_lossy(), &args).await?;
    let n: Vec<i64> = o.split_whitespace().filter_map(|s| s.parse().ok()).collect();
    if n.len() < 6 { return Err(format!("capture helper: unexpected output '{}'", o.trim())); }
    Ok(Geo { x: n[0], y: n[1], w: n[2], h: n[3], sw: n[4], sh: n[5] })
}

/* Raw frame of one display, taken before the region overlay opens: what the user draws on is what gets saved. */
pub async fn freeze(app: &AppHandle, rect: Rect) -> Result<(Vec<u8>, Geo), String> {
    let raw = tmp("freeze.raw");
    let res = async { let g = grab_once(app, Some(rect), None, &raw, None).await?; Ok((fs::read(&raw).map_err(|e| e.to_string())?, g)) }.await;
    let _ = fs::remove_file(&raw);
    res
}
/* Save a PNG the overlay rendered, in the screenshot format and naming. */
pub async fn save_png(data: &[u8], dir: &Path, fmt: &str) -> Result<PathBuf, String> {
    if !data.starts_with(b"\x89PNG") { return Err("the annotated image could not be rendered".into()); }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = unique_path(dir, &format!("Screenshot {}", stamp()), fmt);
    if fmt == "png" { fs::write(&file, data).map_err(|e| e.to_string())?; return Ok(file); }
    let png = tmp("shot.png");
    fs::write(&png, data).map_err(|e| e.to_string())?;
    let mut args: Vec<String> = ["-y", "-loglevel", "error", "-i"].iter().map(|s| s.to_string()).collect();
    args.push(png.to_string_lossy().into_owned());
    if fmt == "jpg" { args.extend(["-q:v".into(), "2".into()]); }
    if fmt == "webp" { args.extend(["-quality".into(), "92".into()]); }
    args.push(file.to_string_lossy().into_owned());
    let res = exec("ffmpeg", &args).await;
    let _ = fs::remove_file(&png);
    res.map(|_| file)
}

pub async fn screenshot(app: &AppHandle, rect: Option<Rect>, dir: &Path, fmt: &str, base: Option<&Path>) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let raw = tmp("shot.raw");
    let res = async {
        let g = grab_once(app, rect.map(|r| Rect { x: r.x.max(0), y: r.y.max(0), ..r }), base, &raw, None).await?;
        let file = unique_path(dir, &format!("Screenshot {}", stamp()), fmt);
        let mut args: Vec<String> = ["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "bgr0", "-video_size"].iter().map(|s| s.to_string()).collect();
        args.extend([format!("{}x{}", g.w, g.h), "-i".into(), raw.to_string_lossy().into_owned(), "-frames:v".into(), "1".into()]);
        if fmt == "jpg" { args.extend(["-q:v".into(), "2".into()]); }
        if fmt == "webp" { args.extend(["-quality".into(), "92".into()]); }
        args.push(file.to_string_lossy().into_owned());
        exec("ffmpeg", &args).await?;
        Ok(file)
    }.await;
    let _ = fs::remove_file(&raw);
    res
}
