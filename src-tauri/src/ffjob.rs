// One cancellable ffmpeg run with -progress parsing and a stall watchdog. Shared by compress.rs and videocut.rs.
use std::{process::Stdio, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex}, time::Duration};
use tokio::{io::{AsyncBufReadExt, AsyncReadExt, BufReader}, process::Command};

const STALL: Duration = Duration::from_secs(30); // no ffmpeg progress for this long = stuck

pub enum JobErr { Cancelled, Msg(String) }
impl From<String> for JobErr { fn from(s: String) -> Self { JobErr::Msg(s) } }

#[derive(Clone, Default)]
pub struct Cancel { flag: Arc<AtomicBool>, pid: Arc<Mutex<Option<u32>>> }
impl Cancel {
    pub fn is(&self) -> bool { self.flag.load(Ordering::SeqCst) }
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        if let Some(pid) = *self.pid.lock().unwrap() { hard_kill(pid); }
    }
}
/* A stuck ffmpeg ignores SIGTERM. */
fn hard_kill(pid: u32) {
    unsafe { libc::kill(pid as i32, libc::SIGTERM); }
    std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(2)); unsafe { libc::kill(pid as i32, libc::SIGKILL); } });
}

/* on_frac(0..1) of dur seconds of output. stall_msg names the job ("Compression" / "Cutting"). */
pub async fn ff(args: &[String], dur: f64, cancel: &Cancel, stall_msg: &str, on_frac: impl Fn(f64)) -> Result<(), JobErr> {
    if cancel.is() { return Err(JobErr::Cancelled); }
    let mut full: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error", "-nostdin", "-progress", "pipe:1", "-nostats"].map(String::from).to_vec();
    full.extend_from_slice(args);
    let mut c = Command::new("ffmpeg").args(&full).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).spawn().map_err(|e| JobErr::Msg(format!("ffmpeg: {e}")))?;
    *cancel.pid.lock().unwrap() = c.id();
    let mut err = c.stderr.take().unwrap();
    let err_task = tokio::spawn(async move { let mut s = String::new(); let _ = err.read_to_string(&mut s).await; s });
    let mut lines = BufReader::new(c.stdout.take().unwrap()).lines();
    let mut stalled = false;
    loop {
        match tokio::time::timeout(STALL, lines.next_line()).await {
            Err(_) => { stalled = true; let _ = c.start_kill(); break; }
            Ok(Ok(Some(l))) => {
                if let Some(v) = l.strip_prefix("out_time_us=").or_else(|| l.strip_prefix("out_time_ms=")) {
                    if let Ok(us) = v.trim().parse::<f64>() { on_frac((us / 1e6 / dur.max(0.1)).min(1.0)); }
                }
            }
            _ => break,
        }
    }
    let status = c.wait().await;
    *cancel.pid.lock().unwrap() = None;
    let err = err_task.await.unwrap_or_default();
    if stalled && !cancel.is() { return Err(JobErr::Msg(format!("{stall_msg} stalled and was stopped."))); }
    if cancel.is() { return Err(JobErr::Cancelled); }
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => { let t = err.trim(); let t = &t[t.len().saturating_sub(800)..]; Err(JobErr::Msg(if t.is_empty() { format!("ffmpeg failed ({}).", s.code().unwrap_or(-1)) } else { t.to_string() })) }
        Err(e) => Err(JobErr::Msg(e.to_string())),
    }
}

pub fn free_bytes(dir: &std::path::Path) -> f64 {
    let Ok(c) = std::ffi::CString::new(dir.to_string_lossy().as_bytes()) else { return f64::INFINITY };
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 { return f64::INFINITY; }
    s.f_bavail as f64 * s.f_frsize as f64
}
/* Not enough room in the output or temp folder: Err(("space", message)). */
pub fn preflight(need: f64, out_dir: &std::path::Path) -> Result<(), (&'static str, String)> {
    std::fs::create_dir_all(out_dir).map_err(|e| ("plan", e.to_string()))?;
    if free_bytes(out_dir) < need || free_bytes(&std::env::temp_dir()) < need { return Err(("space", "Not enough free disk space.".into())); }
    Ok(())
}
/* "<stem>.<ext>", then "<stem> (2).<ext>", ... */
pub fn unique_name(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let (stem, ext) = name.rsplit_once('.').map_or((name.to_string(), String::new()), |(s, e)| (s.to_string(), format!(".{e}")));
    let mut p = dir.join(name); let mut i = 2;
    while p.exists() { p = dir.join(format!("{stem} ({i}){ext}")); i += 1; }
    p
}
/* Move a finished temp file into place (rename, or copy across filesystems via a .part file). */
pub fn place(tmp: &std::path::Path, out: &std::path::Path) -> Result<u64, String> {
    if std::fs::rename(tmp, out).is_err() {
        let part = out.with_extension(format!("{}.part", out.extension().and_then(|e| e.to_str()).unwrap_or("")));
        std::fs::copy(tmp, &part).map_err(|e| e.to_string())?;
        std::fs::rename(&part, out).map_err(|e| e.to_string())?;
    }
    Ok(std::fs::metadata(out).map(|m| m.len()).unwrap_or(0))
}
pub fn temp_dir(prefix: &str) -> std::path::PathBuf {
    let base = std::env::temp_dir();
    for i in 0.. {
        let d = base.join(format!("{prefix}{}-{i}", std::process::id()));
        if std::fs::create_dir(&d).is_ok() { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)); return d; }
    }
    unreachable!()
}
