// Video cutting: Split (keep one range) and Trim (remove ranges, join the rest). Never touches the source file.
// Lossless by default (stream copy, start points snap to keyframes); "precise" re-encodes for exact cuts. Port of src/videocut.js.
use crate::{compress::Info, ffjob::{self, Cancel, JobErr}};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const MIN_LEN: f64 = 0.1; // seconds: shorter ranges are rejected
const EPS: f64 = 1e-3;

/* Keyframe times of the first video stream; [] when unreadable (lossless cuts then keep the exact start). */
pub async fn keyframes(file: &Path) -> Vec<f64> {
    let fut = tokio::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time,flags", "-of", "csv=p=0"]).arg(file).kill_on_drop(true).output();
    let Ok(Ok(o)) = tokio::time::timeout(std::time::Duration::from_secs(90), fut).await else { return vec![] };
    if !o.status.success() { return vec![]; }
    let mut t: Vec<f64> = String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| { let (p, f) = l.split_once(',')?; if f.contains('K') { p.parse().ok().filter(|v: &f64| v.is_finite()) } else { None } }).collect();
    t.sort_by(|a, b| a.total_cmp(b));
    t
}

/* Ranges -> sorted, clamped to the video, merged. Err = user-facing reason. */
fn clean_ranges(duration: f64, ranges: &Value) -> Result<Vec<(f64, f64)>, String> {
    if !(duration > 0.0) { return Err("Could not read the video length.".into()); }
    let mut out = vec![];
    for r in ranges.as_array().cloned().unwrap_or_default() {
        let (a0, b0) = (r[0].as_f64().filter(|v| v.is_finite()), r[1].as_f64().filter(|v| v.is_finite()));
        let (Some(a0), Some(b0)) = (a0, b0) else { return Err("A range has an invalid time.".into()) };
        let (a, b) = (a0.min(b0).max(0.0), a0.max(b0).min(duration));
        if b - a < MIN_LEN { return Err(format!("A range is shorter than {MIN_LEN} s or outside the video.")); }
        out.push((a, b));
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut merged: Vec<(f64, f64)> = vec![];
    for r in out { match merged.last_mut() { Some(l) if r.0 <= l.1 + EPS => l.1 = l.1.max(r.1), _ => merged.push(r) } }
    Ok(merged)
}
/* split: ranges = [the part to KEEP]. trim: ranges = parts to REMOVE. Returns the segments to keep, in order. */
pub fn keep_segments(duration: f64, mode: &str, ranges: &Value) -> Result<Vec<(f64, f64)>, String> {
    if mode != "split" && mode != "trim" { return Err("Unknown mode.".into()); }
    let c = clean_ranges(duration, ranges)?;
    if mode == "split" { return if c.len() == 1 { Ok(vec![c[0]]) } else { Err("Select one range to keep.".into()) }; }
    if c.is_empty() { return Err("Mark at least one part to remove.".into()); }
    let (mut keep, mut pos) = (vec![], 0.0f64);
    for (a, b) in c { if a - pos >= MIN_LEN { keep.push((pos, a)); } pos = pos.max(b); }
    if duration - pos >= MIN_LEN { keep.push((pos, duration)); }
    if keep.is_empty() { return Err("Nothing would be left of the video.".into()); }
    Ok(keep)
}

pub struct Seg { pub start: f64, pub end: f64, pub from: f64 }
pub struct Plan { pub precise: bool, pub segments: Vec<Seg>, pub total: f64, pub est_bytes: u64, pub snapped: bool }
pub fn plan(info: &Info, keep: &[(f64, f64)], precise: bool, kf: &[f64]) -> Result<Plan, String> {
    let mut segs = vec![];
    for &(s, e) in keep {
        let start = if !precise && !kf.is_empty() { kf.iter().copied().find(|t| *t >= s - EPS).unwrap_or(s) } else { s };
        if e - start >= MIN_LEN { segs.push(Seg { start, end: e, from: s }); }
    }
    if segs.is_empty() { return Err("The selection is shorter than the gap between keyframes. Turn on Frame-accurate to cut exactly.".into()); }
    let total: f64 = segs.iter().map(|x| x.end - x.start).sum();
    let snapped = segs.iter().any(|x| (x.start - x.from).abs() > EPS);
    Ok(Plan { precise, est_bytes: (info.bytes as f64 * total / info.duration.max(1.0)).round() as u64, segments: segs, total, snapped })
}
pub fn plan_json(p: &Plan) -> Value {
    json!({ "ok": true, "segments": p.segments.iter().map(|s| json!({ "start": s.start, "end": s.end, "from": s.from })).collect::<Vec<_>>(), "total": p.total, "estBytes": p.est_bytes, "snapped": p.snapped, "precise": p.precise })
}

fn ext_of(file: &Path) -> String { file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_else(|| ".mp4".into()) }
fn output_name(file: &Path, mode: &str) -> String {
    let ext = ext_of(file);
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // drop a previous " (split|trim)" or " (split|trim) (N)" suffix
    let strip = |s: &str| [" (split)", " (trim)"].iter().find_map(|m| s.strip_suffix(m).map(String::from));
    let counter = stem.rfind(" (").filter(|&i| { let t = &stem[i + 2..]; t.len() > 1 && t.ends_with(')') && t[..t.len() - 1].bytes().all(|c| c.is_ascii_digit()) });
    let base = strip(&stem).or_else(|| counter.and_then(|i| strip(&stem[..i]))).unwrap_or(stem);
    format!("{base} ({mode}){ext}")
}
pub fn preflight(p: &Plan, out_dir: &Path) -> Result<(), (&'static str, String)> {
    ffjob::preflight(p.est_bytes as f64 * if p.precise { 2.0 } else { 1.3 } + (8 << 20) as f64, out_dir)
}
fn lower(f: &Path) -> String { f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }
fn encode_args(file: &Path) -> Vec<String> {
    let v: &[&str] = if lower(file) == "webm" { &["-c:v", "libvpx-vp9", "-crf", "28", "-b:v", "0", "-deadline", "good", "-cpu-used", "4", "-row-mt", "1", "-c:a", "libopus", "-b:a", "160k"] }
        else { &["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2", "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "160k"] };
    v.iter().map(|s| s.to_string()).collect()
}

/* on_progress({ pct 0-1 }). */
pub async fn run(info: &Info, pl: &Plan, mode: &str, out_dir: &Path, cancel: &Cancel, on_progress: impl Fn(Value)) -> Result<(PathBuf, u64), JobErr> {
    let tmp = ffjob::temp_dir("frameo-cut-");
    let ext = ext_of(&info.file);
    let out = tmp.join(format!("out{ext}"));
    let res = async {
        let mp4 = ["mp4", "m4v", "mov"].contains(&lower(&info.file).as_str());
        let src = info.file.to_string_lossy().into_owned();
        let map: Vec<String> = ["-map", "0:v:0", "-map", "0:a?", "-sn", "-dn"].map(String::from).to_vec();
        let codec = if pl.precise { encode_args(&info.file) } else { ["-c", "copy", "-avoid_negative_ts", "make_zero"].map(String::from).to_vec() };
        let tail: Vec<String> = if mp4 { vec!["-movflags".into(), "+faststart".into()] } else { vec![] };
        // Fast input seeking is exact for mp4 stream copy and any re-encode; Matroska/WebM stream copy needs output seeking.
        let seek_first = pl.precise || mp4;
        let (mut files, mut done) = (vec![], 0.0);
        let single = pl.segments.len() == 1;
        for (i, s) in pl.segments.iter().enumerate() {
            let dur = s.end - s.start;
            let dest = if single { out.clone() } else { tmp.join(format!("seg{i}{ext}")) };
            let mut a: Vec<String> = if seek_first { vec!["-ss".into(), s.start.to_string(), "-i".into(), src.clone(), "-t".into(), dur.to_string()] }
                else { vec!["-i".into(), src.clone(), "-ss".into(), s.start.to_string(), "-t".into(), dur.to_string()] };
            a.extend(map.iter().cloned()); a.extend(codec.iter().cloned());
            if single { a.extend(tail.iter().cloned()); }
            a.push(dest.to_string_lossy().into_owned());
            let d0 = done;
            ffjob::ff(&a, dur, cancel, "Cutting", |f| on_progress(json!({ "pct": ((d0 + f * dur) / pl.total).min(0.98) }))).await?;
            done += dur; files.push(dest);
        }
        if files.len() > 1 {
            let list = tmp.join("list.txt");
            let _ = std::fs::write(&list, files.iter().map(|f| format!("file '{}'", f.to_string_lossy().replace('\'', "'\\''"))).collect::<Vec<_>>().join("\n"));
            let mut a: Vec<String> = ["-f", "concat", "-safe", "0", "-i"].map(String::from).to_vec();
            a.push(list.to_string_lossy().into_owned()); a.extend(["-c".into(), "copy".into()]); a.extend(tail.iter().cloned()); a.push(out.to_string_lossy().into_owned());
            ffjob::ff(&a, pl.total, cancel, "Cutting", |_| {}).await?;
        }
        on_progress(json!({ "pct": 1 }));
        std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
        let fin = ffjob::unique_name(out_dir, &output_name(&info.file, mode));
        let bytes = ffjob::place(&out, &fin)?;
        Ok((fin, bytes))
    }.await;
    let _ = std::fs::remove_dir_all(&tmp);
    res
}
