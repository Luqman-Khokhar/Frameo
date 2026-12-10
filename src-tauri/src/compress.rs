// Video compression: Medium / Low copies sized with two-pass x264 so the result lands near the estimate. Never touches the source.
// Port of src/compress.js.
use crate::ffjob::{self, Cancel, JobErr};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct Preset { pub factor: f64, pub max_h: i64, pub max_fps: f64, pub audio_k: i64, pub channels: u32 }
pub fn preset(key: &str) -> Option<Preset> {
    match key {
        "medium" => Some(Preset { factor: 0.5, max_h: 1080, max_fps: 30.0, audio_k: 96, channels: 2 }),
        "low" => Some(Preset { factor: 0.2, max_h: 720, max_fps: 24.0, audio_k: 64, channels: 1 }),
        _ => None,
    }
}
pub const KEYS: [&str; 2] = ["medium", "low"];
const OVERHEAD: f64 = 0.96; // container + rate-control slack
const LADDER: [i64; 4] = [1080, 720, 480, 360];
fn min_video_k(h: i64) -> i64 { if h >= 1080 { 600 } else if h >= 720 { 350 } else if h >= 480 { 200 } else { 120 } } // below this a screen recording is unwatchable

#[derive(Clone)]
pub struct Info { pub file: PathBuf, pub bytes: u64, pub duration: f64, pub w: i64, pub h: i64, pub fps: f64, pub has_audio: bool }

pub async fn probe(file: &Path) -> Result<Info, String> {
    let bad = || "Could not read this video.".to_string();
    let fut = tokio::process::Command::new("ffprobe").args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(file).kill_on_drop(true).output();
    let o = tokio::time::timeout(std::time::Duration::from_secs(15), fut).await.map_err(|_| bad())?.map_err(|_| bad())?;
    if !o.status.success() { return Err(bad()); }
    let j: Value = serde_json::from_slice(&o.stdout).map_err(|_| bad())?;
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let v = streams.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1).ok_or("No video found in this file.")?;
    let rate = v["avg_frame_rate"].as_str().filter(|r| *r != "0/0").or(v["r_frame_rate"].as_str()).unwrap_or("0/1");
    let (n, d) = rate.split_once('/').map_or((0.0, 1.0), |(a, b)| (a.parse().unwrap_or(0.0), b.parse().unwrap_or(1.0)));
    let num = |x: &Value| x.as_str().and_then(|s| s.parse::<f64>().ok()).or(x.as_f64());
    let f = &j["format"];
    Ok(Info {
        file: file.to_path_buf(),
        bytes: num(&f["size"]).map(|b| b as u64).unwrap_or_else(|| std::fs::metadata(file).map(|m| m.len()).unwrap_or(0)),
        duration: num(&f["duration"]).or_else(|| num(&v["duration"])).unwrap_or(0.0),
        w: v["width"].as_i64().unwrap_or(0), h: v["height"].as_i64().unwrap_or(0),
        fps: if d != 0.0 { n / d } else { 30.0 },
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
    })
}
pub fn info_json(i: &Info) -> Value {
    json!({ "path": i.file, "name": i.file.file_name().map(|n| n.to_string_lossy().into_owned()), "bytes": i.bytes, "duration": i.duration, "w": i.w, "h": i.h, "fps": i.fps.round(), "hasAudio": i.has_audio })
}

pub struct Plan { pub key: String, pub target_bytes: u64, pub video_k: i64, pub audio_k: i64, pub channels: u32, pub height: i64, pub fps: f64, pub vf: String }
/* Bitrate / resolution / fps for a preset; Err carries a user-facing reason. */
pub fn plan(info: &Info, key: &str) -> Result<Plan, String> {
    let p = preset(key).ok_or("Unknown preset.")?;
    if !(info.duration >= 1.0) || info.bytes < 512 * 1024 { return Err("Too short or small to compress.".into()); }
    let audio_k = if info.has_audio { p.audio_k } else { 0 };
    let target_bytes = (info.bytes as f64 * p.factor).floor() as u64;
    let video_k = (target_bytes as f64 * 8.0 / info.duration / 1000.0 * OVERHEAD - audio_k as f64).floor() as i64;
    let start = info.h.min(p.max_h);
    let height = std::iter::once(start).chain(LADDER.into_iter().filter(|h| *h < start)).find(|h| video_k >= min_video_k(*h)).ok_or("Too long to fit at acceptable quality.")?;
    let over = info.fps > p.max_fps + 0.5;
    let fps = if over { p.max_fps } else { info.fps };
    let mut vf = vec![];
    if over { vf.push(format!("fps={}", p.max_fps)); }
    vf.push(if height < info.h { format!("scale=-2:{height}") } else { "scale=trunc(iw/2)*2:trunc(ih/2)*2".into() });
    Ok(Plan { key: key.into(), target_bytes, video_k, audio_k, channels: p.channels, height, fps, vf: vf.join(",") })
}
pub fn plan_json(info: &Info, key: &str) -> Value {
    match plan(info, key) { Ok(p) => json!({ "ok": true, "estBytes": p.target_bytes, "height": p.height, "fps": p.fps.round() }), Err(r) => json!({ "ok": false, "reason": r }) }
}

fn output_name(file: &Path, key: &str) -> String {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = stem.strip_suffix(" (medium)").or_else(|| stem.strip_suffix(" (low)")).unwrap_or(&stem).to_string();
    format!("{stem} ({key}).mp4")
}
pub fn preflight(p: &Plan, out_dir: &Path) -> Result<(), (&'static str, String)> { ffjob::preflight(p.target_bytes as f64 * 1.3 + (8 << 20) as f64, out_dir) }

/* on_progress({ pct 0-1, pass 1|2|0, retry }). */
pub async fn run(info: &Info, pl: &Plan, out_dir: &Path, cancel: &Cancel, on_progress: impl Fn(Value)) -> Result<(PathBuf, u64), JobErr> {
    let tmp = ffjob::temp_dir("frameo-cmp-");
    let out = tmp.join("out.mp4");
    let res = async {
        let pass = |n: u8, vk: i64, retry: bool| {
            let mut a: Vec<String> = vec!["-i".into(), info.file.to_string_lossy().into_owned(), "-map".into(), "0:v:0".into(), "-fps_mode".into(), "cfr".into(), "-vf".into(), pl.vf.clone(), // cfr in BOTH passes: mismatched frame counts make pass 2 hang
                "-c:v".into(), "libx264".into(), "-preset".into(), "medium".into(), "-b:v".into(), format!("{vk}k"), "-pix_fmt".into(), "yuv420p".into()];
            if n > 0 { a.extend(["-pass".into(), n.to_string(), "-passlogfile".into(), tmp.join("p").to_string_lossy().into_owned()]); }
            if n == 1 { a.extend(["-an", "-f", "null", "/dev/null"].map(String::from)); }
            else {
                if info.has_audio { a.extend(["-map".into(), "0:a:0".into(), "-c:a".into(), "aac".into(), "-b:a".into(), format!("{}k", pl.audio_k), "-ac".into(), pl.channels.to_string()]); } else { a.push("-an".into()); }
                a.extend(["-movflags".into(), "+faststart".into(), out.to_string_lossy().into_owned()]);
            }
            let on_progress = &on_progress;
            async move {
                if n == 2 && std::env::var_os("FRAMEO_TEST_FAIL_2PASS").is_some() { return Err(JobErr::Msg("Incomplete MB-tree stats file.".into())); } // test hook only
                ffjob::ff(&a, info.duration, cancel, "Compression", |f| on_progress(json!({ "pct": match n { 0 => f, 1 => f * 0.4, _ => 0.4 + f * 0.6 }, "pass": n, "retry": retry }))).await
            }
        };
        let mut vk = pl.video_k;
        for attempt in 0..2 {
            let retry = attempt > 0;
            let two = async { pass(1, vk, retry).await?; pass(2, vk, retry).await };
            match two.await {
                Ok(()) => {}
                Err(JobErr::Cancelled) => return Err(JobErr::Cancelled),
                Err(_) => pass(0, vk, true).await?, // two-pass stalled or failed: fall back to single-pass
            }
            let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
            if size as f64 <= pl.target_bytes as f64 * 1.05 || attempt == 1 { break; }
            vk = ((vk as f64 * pl.target_bytes as f64 / size.max(1) as f64 * 0.96).floor() as i64).max(50); // came out too big: redo a little lower
        }
        std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
        let fin = ffjob::unique_name(out_dir, &output_name(&info.file, &pl.key));
        let bytes = ffjob::place(&out, &fin)?;
        Ok((fin, bytes))
    }.await;
    let _ = std::fs::remove_dir_all(&tmp);
    res
}
