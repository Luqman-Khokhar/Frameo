// Engine tests on a generated clip (needs ffmpeg). Run: cargo test
use crate::{compress, ffjob::Cancel, videocut};
use serde_json::json;
use std::path::PathBuf;

fn clip(name: &str, secs: u32) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("frameo-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    if !f.exists() {
        let ok = std::process::Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", &format!("testsrc2=size=1280x720:rate=30:duration={secs}"),
            "-f", "lavfi", "-i", &format!("sine=frequency=440:duration={secs}"), "-c:v", "libx264", "-preset", "ultrafast", "-crf", "10", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]).arg(&f).status().unwrap();
        assert!(ok.success());
    }
    f
}

#[test]
fn keep_segments_rules() {
    assert_eq!(videocut::keep_segments(10.0, "split", &json!([[2, 5]])).unwrap(), vec![(2.0, 5.0)]);
    assert!(videocut::keep_segments(10.0, "split", &json!([[1, 2], [3, 4]])).is_err());
    assert_eq!(videocut::keep_segments(10.0, "trim", &json!([[4, 6], [5, 7]])).unwrap(), vec![(0.0, 4.0), (7.0, 10.0)]);
    assert!(videocut::keep_segments(10.0, "trim", &json!([[0, 10]])).is_err());
    assert!(videocut::keep_segments(10.0, "trim", &json!([[1, 1.05]])).is_err());
}

#[tokio::test]
async fn compress_and_cut() {
    let f = clip("in.mp4", 6);
    let info = compress::probe(&f).await.unwrap();
    assert_eq!((info.w, info.h), (1280, 720));
    assert!(info.has_audio && (info.duration - 6.0).abs() < 0.3);
    let out = f.parent().unwrap().join("out");
    // lossless trim: remove 2..3.5 s -> keyframes every 1 s, so the second segment starts at 4 s
    let kf = videocut::keyframes(&f).await;
    assert!(kf.len() >= 5);
    let keep = videocut::keep_segments(info.duration, "trim", &json!([[2.0, 3.5]])).unwrap();
    let pl = videocut::plan(&info, &keep, false, &kf).unwrap();
    assert!(pl.snapped);
    let (p, _) = videocut::run(&info, &pl, "trim", &out, &Cancel::default(), |_| {}).await.ok().unwrap();
    assert!(p.file_name().unwrap().to_string_lossy().ends_with("(trim).mp4"));
    let d = compress::probe(&p).await.unwrap().duration;
    assert!((d - 4.0).abs() < 0.3, "trim duration {d}");
    // frame-accurate split
    let keep = videocut::keep_segments(info.duration, "split", &json!([[1.5, 3.0]])).unwrap();
    let pl = videocut::plan(&info, &keep, true, &kf).unwrap();
    let (p, _) = videocut::run(&info, &pl, "split", &out, &Cancel::default(), |_| {}).await.ok().unwrap();
    let d = compress::probe(&p).await.unwrap().duration;
    assert!((d - 1.5).abs() < 0.15, "split duration {d}");
    // compress medium: lands near the half-size target
    let pl = compress::plan(&info, "medium").unwrap();
    let (p, bytes) = compress::run(&info, &pl, &out, &Cancel::default(), |_| {}).await.ok().unwrap();
    assert!(p.file_name().unwrap().to_string_lossy().ends_with("(medium).mp4"));
    assert!((bytes as f64) < info.bytes as f64 * 0.6, "compressed {bytes} of {}", info.bytes);
    // cancel stops the job
    let c = Cancel::default();
    let c2 = c.clone();
    tokio::spawn(async move { tokio::time::sleep(std::time::Duration::from_millis(300)).await; c2.cancel(); });
    let r = compress::run(&info, &compress::plan(&info, "low").unwrap(), &out, &c, |_| {}).await;
    assert!(matches!(r, Err(crate::ffjob::JobErr::Cancelled)));
    let _ = std::fs::remove_dir_all(f.parent().unwrap());
}

#[test]
fn shot_delay_setting() {
    assert_eq!(crate::settings::defaults()["shotDelay"], 0);
    assert_eq!(crate::settings::sanitize(&json!({ "shotDelay": 5 }))["shotDelay"], 5);
    assert_eq!(crate::settings::sanitize(&json!({ "shotDelay": 99 }))["shotDelay"], 10);
    assert!(crate::settings::sanitize(&json!({ "shotDelay": "3" })).get("shotDelay").is_none());
}

#[test]
fn main_window_may_call_everything_in_its_bridge() {
    for part in include_str!("../bridge/main.js").split("inv('").skip(1) {
        let ch = part.split('\'').next().unwrap();
        assert!(crate::main_allowed(ch), "main window is refused '{ch}'");
    }
    assert!(!crate::main_allowed("editor:save") && !crate::main_allowed("trim:export"));
}
