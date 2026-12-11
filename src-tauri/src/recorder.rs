// Screen recorder: xcap --stream piped straight into ffmpeg (no copy through Frameo), one segment per pause.
// Port of the Recorder class in src/capture.js.
use crate::capture::{self, Rect};
use std::{fs::{self, File}, path::PathBuf, process::{Child, Command, Stdio}, sync::{atomic::{AtomicU64, Ordering}, mpsc, Mutex}, time::{Duration, Instant}};

pub struct Opts { pub rect: Rect, pub base: PathBuf, pub fps: u32, pub quality: String, pub vid: String, pub dir: PathBuf, pub audio: Vec<String> }
struct Seg { id: u64, helper: u32, ff: u32, file: PathBuf, err: PathBuf, done: mpsc::Receiver<()> }
#[derive(Default)]
struct Rec { active: bool, paused: bool, segs: Vec<PathBuf>, elapsed: Duration, seg_start: Option<Instant>, cur: Option<Seg>, opts: Option<Opts> }

static REC: Mutex<Option<Rec>> = Mutex::new(None);
static SEG_ID: AtomicU64 = AtomicU64::new(0);

fn with<T>(f: impl FnOnce(&mut Rec) -> T) -> T { f(REC.lock().unwrap().get_or_insert_with(Rec::default)) }
fn sig(pid: u32, s: i32) { unsafe { libc::kill(pid as i32, s); } }
/* SIGTERM, then SIGKILL if xcap is still alive a second later (it can sit in a blocked write after ffmpeg is gone). */
fn kill_helper(pid: u32) { sig(pid, libc::SIGTERM); std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(1)); sig(pid, libc::SIGKILL); }); }

pub fn status() -> (bool, bool, u64) { with(|r| (r.active, r.paused, (r.elapsed + r.seg_start.filter(|_| r.cur.is_some()).map_or(Duration::ZERO, |t| t.elapsed())).as_millis() as u64)) }
pub fn active() -> bool { with(|r| r.active) }

/* on_lost(reason): the helper or ffmpeg died while recording. Segments so far are kept; call stop() to salvage them. */
fn start_segment(r: &mut Rec, helper_bin: &str, on_lost: impl Fn(String) + Send + 'static) -> Result<(), String> {
    let o = r.opts.as_ref().unwrap();
    let n = r.segs.len();
    let file = capture::tmp(&format!("seg{n}.{}", o.vid));
    let (herr, ferr) = (capture::tmp(&format!("seg{n}.xcap.err")), capture::tmp(&format!("seg{n}.ff.err")));
    let mut hargs = capture::excl_args();
    hargs.extend(capture::region_args(&o.rect));
    hargs.extend(["--base".into(), o.base.to_string_lossy().into_owned(), "--stream".into(), "--fps".into(), o.fps.to_string()]);
    let mut helper = Command::new(helper_bin).args(&hargs).stdin(Stdio::null()).stdout(Stdio::piped())
        .stderr(File::create(&herr).map(Stdio::from).unwrap_or(Stdio::null())).spawn().map_err(|e| format!("capture helper: {e}"))?;
    let hout = helper.stdout.take().unwrap();
    let a = &o.audio;
    let mut args: Vec<String> = vec!["-y", "-loglevel", "error", "-thread_queue_size", "512", "-use_wallclock_as_timestamps", "1", "-f", "rawvideo", "-pix_fmt", "bgr0", "-video_size"].into_iter().map(String::from).collect();
    args.extend([format!("{}x{}", o.rect.w, o.rect.h), "-i".into(), "pipe:0".into()]);
    for s in a { args.extend(["-thread_queue_size", "512", "-f", "pulse", "-i"].map(String::from)); args.push(s.clone()); }
    if a.len() > 1 {
        let ins: String = (1..=a.len()).map(|i| format!("[{i}:a]")).collect();
        args.extend(["-filter_complex".into(), format!("{ins}amix=inputs={}:duration=longest:normalize=0[a]", a.len()), "-map".into(), "0:v".into(), "-map".into(), "[a]".into()]);
    } else if a.len() == 1 { args.extend(["-map", "0:v", "-map", "1:a"].map(String::from)); }
    args.extend(["-vf".into(), format!("fps={},scale=trunc(iw/2)*2:trunc(ih/2)*2", o.fps)]);
    let crf = match o.quality.as_str() { "Low" => 28, "High" => 19, _ => 23 };
    if o.vid == "webm" { args.extend(["-c:v", "libvpx-vp9", "-b:v", "0", "-crf"].map(String::from)); args.push((crf + 10).to_string()); args.extend(["-deadline", "realtime", "-cpu-used", "6", "-row-mt", "1"].map(String::from)); }
    else { // fragmented segments stay playable if ffmpeg is killed (a keyframe every 2 s); stop() remuxes them to a normal mp4
        args.extend(["-c:v", "libx264", "-preset", "veryfast", "-crf"].map(String::from)); args.push(crf.to_string());
        args.extend(["-pix_fmt".into(), "yuv420p".into(), "-g".into(), (o.fps * 2).max(1).to_string(), "-movflags".into(), "+frag_keyframe+empty_moov+default_base_moof".into(), "-flush_packets".into(), "1".into()]);
    }
    if !a.is_empty() { args.extend(if o.vid == "webm" { ["-c:a", "libopus", "-b:a", "128k"] } else { ["-c:a", "aac", "-b:a", "160k"] }.map(String::from)); }
    args.push(file.to_string_lossy().into_owned());
    let ff = Command::new("ffmpeg").args(&args).stdin(Stdio::from(hout)).stdout(Stdio::null())
        .stderr(File::create(&ferr).map(Stdio::from).unwrap_or(Stdio::null())).spawn();
    let mut ff = match ff { Ok(c) => c, Err(e) => { let _ = helper.kill(); let _ = helper.wait(); return Err(format!("ffmpeg: {e}")); } };
    let id = SEG_ID.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = mpsc::channel();
    let (hpid, fpid) = (helper.id(), ff.id());
    let (herr2, ferr2) = (herr.clone(), ferr.clone());
    std::thread::spawn(move || watch(id, helper, &mut ff, tx, herr2, ferr2, on_lost));
    r.cur = Some(Seg { id, helper: hpid, ff: fpid, file, err: ferr, done: rx });
    r.seg_start = Some(Instant::now());
    Ok(())
}
/* Owns both children. Exits we did not ask for (end_segment clears cur first) mean the recording is dead: report instead of ticking on over nothing. */
fn watch(id: u64, mut helper: Child, ff: &mut Child, tx: mpsc::Sender<()>, herr: PathBuf, ferr: PathBuf, on_lost: impl Fn(String)) {
    // Watch both: with audio inputs ffmpeg never ends on its own when the video pipe closes, so a dead helper must
    // stop it (SIGINT lets ffmpeg finalize the segment) instead of recording a frozen picture over live audio.
    let mut helper_gone = false;
    let code = loop {
        match ff.try_wait() { Ok(Some(s)) => break Some(s), Err(_) => break None, Ok(None) => {} }
        if !helper_gone && matches!(helper.try_wait(), Ok(Some(_))) { helper_gone = true; sig(ff.id(), libc::SIGINT); }
        std::thread::sleep(Duration::from_millis(100));
    };
    kill_helper(helper.id());
    let _ = helper.wait();
    let _ = tx.send(());
    let lost = with(|r| {
        if r.cur.as_ref().map(|c| c.id) != Some(id) { return false; }
        let c = r.cur.take().unwrap();
        if let Some(t) = r.seg_start.take() { r.elapsed += t.elapsed(); }
        if fs::metadata(&c.file).is_ok_and(|m| m.len() > 0) { r.segs.push(c.file); }
        true
    });
    if lost {
        let tail = |p: &PathBuf| fs::read_to_string(p).unwrap_or_default().trim().chars().rev().take(200).collect::<Vec<_>>().into_iter().rev().collect::<String>();
        let why = Some(tail(&herr)).filter(|s| !s.is_empty()).or_else(|| Some(tail(&ferr)).filter(|s| !s.is_empty()))
            .unwrap_or_else(|| if helper_gone { "The screen capture helper stopped unexpectedly.".into() }
                else { format!("ffmpeg exited unexpectedly ({})", code.and_then(|c| c.code()).map_or("signal".into(), |c| c.to_string())) });
        on_lost(why);
    }
}
async fn end_segment() {
    let Some(c) = with(|r| { let c = r.cur.take(); if c.is_some() { if let Some(t) = r.seg_start.take() { r.elapsed += t.elapsed(); } } c }) else { return };
    kill_helper(c.helper);
    tokio::time::sleep(Duration::from_millis(150)).await;
    sig(c.ff, libc::SIGINT);
    let ff = c.ff;
    let done = c.done;
    let _ = tokio::task::spawn_blocking(move || { if done.recv_timeout(Duration::from_secs(6)).is_err() { sig(ff, libc::SIGKILL); let _ = done.recv(); } }).await;
    let _ = fs::remove_file(&c.err);
    if fs::metadata(&c.file).is_ok_and(|m| m.len() > 0) { with(|r| r.segs.push(c.file)); }
}

pub fn start(opts: Opts, helper_bin: &str, on_lost: impl Fn(String) + Send + 'static) -> Result<(), String> {
    with(|r| { *r = Rec { active: true, opts: Some(opts), ..Default::default() }; start_segment(r, helper_bin, on_lost).map_err(|e| { *r = Rec::default(); e }) })
}
pub async fn pause() { if !with(|r| { let ok = r.active && !r.paused; if ok { r.paused = true; } ok }) { return; } end_segment().await; }
pub fn resume(helper_bin: &str, on_lost: impl Fn(String) + Send + 'static) -> Result<(), String> {
    with(|r| { if !r.active || !r.paused { return Ok(()); } r.paused = false; start_segment(r, helper_bin, on_lost) })
}
/* Ends the last segment and joins segments into "Recording <stamp>.<ext>" in the save folder. Returns (path, ms). */
pub async fn stop() -> Result<Option<(PathBuf, u64)>, String> {
    if !active() { return Ok(None); }
    end_segment().await;
    let (segs, ms, opts) = with(|r| { let s = std::mem::take(&mut r.segs); let ms = r.elapsed.as_millis() as u64; let o = r.opts.take(); *r = Rec::default(); (s, ms, o) });
    let o = opts.ok_or("no recording")?;
    fs::create_dir_all(&o.dir).map_err(|e| e.to_string())?;
    let out = capture::unique_path(&o.dir, &format!("Recording {}", capture::stamp()), &o.vid);
    let s = |p: &PathBuf| p.to_string_lossy().into_owned();
    if segs.is_empty() { return Err("Nothing was recorded.".into()); }
    if segs.len() == 1 && o.vid != "mp4" { if fs::rename(&segs[0], &out).is_err() { fs::copy(&segs[0], &out).map_err(|e| e.to_string())?; let _ = fs::remove_file(&segs[0]); } }
    else if segs.len() == 1 { // fragmented mp4 -> regular faststart mp4 (stream copy, near-instant)
        let r = capture::exec("ffmpeg", &["-y", "-loglevel", "error", "-i", &s(&segs[0]), "-c", "copy", "-movflags", "+faststart", &s(&out)].map(String::from)).await;
        let _ = fs::remove_file(&segs[0]); r?;
    } else {
        let list = capture::tmp("list.txt");
        let _ = fs::write(&list, segs.iter().map(|p| format!("file '{}'", s(p).replace('\'', "'\\''"))).collect::<Vec<_>>().join("\n"));
        let mut args: Vec<String> = ["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i"].map(String::from).to_vec();
        args.push(s(&list)); args.extend(["-c".into(), "copy".into()]);
        if o.vid == "mp4" { args.extend(["-movflags".into(), "+faststart".into()]); }
        args.push(s(&out));
        let r = capture::exec("ffmpeg", &args).await;
        let _ = fs::remove_file(&list); for p in &segs { let _ = fs::remove_file(p); }
        r?;
    }
    Ok(Some((out, ms)))
}
/* Last resort on app exit: never leave capture processes behind. */
pub fn kill() { if let Some(c) = with(|r| r.cur.take()) { sig(c.helper, libc::SIGKILL); sig(c.ff, libc::SIGKILL); } }
