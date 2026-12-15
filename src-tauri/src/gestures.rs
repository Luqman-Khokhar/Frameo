// Touchpad tap gesture: an N-finger tap (3 or 4) anywhere on the touchpad fires on_tap. Port of src/gestures.js.
// Reads evdev directly (/dev/input/eventN, needs the 'input' group). Read-only: the touchpad is not grabbed.
use std::{fs::File, io::Read, sync::{atomic::{AtomicU64, Ordering}, Arc}, time::Duration};

const EV_KEY: u16 = 1; const EV_ABS: u16 = 3; const ABS_X: u16 = 0; const ABS_Y: u16 = 1; const BTN_TOUCH: u16 = 0x14a;
const EV_SIZE: usize = 24; // struct input_event on 64-bit: timeval(16) + type(2) + code(2) + value(4)
const MAX_MS: f64 = 400.0; const MAX_MOVE: i32 = 250; const COOLDOWN_MS: f64 = 1000.0; // a tap is short and still

static GEN: AtomicU64 = AtomicU64::new(0); // bumping it retires running readers

fn fingers_of(code: u16) -> Option<u8> { match code { 0x145 => Some(1), 0x14d => Some(2), 0x14e => Some(3), 0x14f => Some(4), 0x148 => Some(5), _ => None } }

/* Touchpads from /proc/bus/input/devices: devices reporting BTN_TOOL_QUADTAP + BTN_TOUCH and absolute axes. */
pub fn touchpads(text: &str) -> Vec<String> {
    text.split("\n\n").filter_map(|b| {
        let lines: Vec<&str> = b.lines().map(str::trim).collect();
        let ev = lines.iter().find(|l| l.starts_with("H: Handlers="))?.split_whitespace().find(|t| t.starts_with("event") && t[5..].bytes().all(|c| c.is_ascii_digit()))?;
        let key = lines.iter().find_map(|l| l.strip_prefix("B: KEY="))?;
        if !lines.iter().any(|l| l.starts_with("B: ABS=")) { return None; }
        let words: Vec<u64> = key.split_whitespace().rev().map(|w| u64::from_str_radix(w, 16).unwrap_or(0)).collect(); // last word = bits 0..63
        let bit = |n: usize| words.get(n / 64).is_some_and(|w| (w >> (n % 64)) & 1 == 1);
        (bit(0x14f) && bit(BTN_TOUCH as usize)).then(|| format!("/dev/input/{ev}"))
    }).collect()
}

struct Down { t: f64, max: u8, x: Option<i32>, y: Option<i32>, mv: i32 }
fn read_loop(mut f: File, fingers: u8, gen: u64, on_tap: &(dyn Fn() + Send + Sync)) {
    let (mut buf, mut down, mut last) = ([0u8; EV_SIZE * 64], None::<Down>, f64::MIN);
    let mut rest: Vec<u8> = Vec::new();
    loop {
        let n = match f.read(&mut buf) { Ok(0) | Err(_) => return, Ok(n) => n };
        if GEN.load(Ordering::SeqCst) != gen { return; }
        rest.extend_from_slice(&buf[..n]);
        let mut o = 0;
        while o + EV_SIZE <= rest.len() {
            let e = &rest[o..o + EV_SIZE];
            let ms = i64::from_le_bytes(e[0..8].try_into().unwrap()) as f64 * 1000.0 + i64::from_le_bytes(e[8..16].try_into().unwrap()) as f64 / 1000.0;
            let (ty, code, val) = (u16::from_le_bytes([e[16], e[17]]), u16::from_le_bytes([e[18], e[19]]), i32::from_le_bytes(e[20..24].try_into().unwrap()));
            if ty == EV_KEY && code == BTN_TOUCH {
                if val == 1 { down = Some(Down { t: ms, max: 1, x: None, y: None, mv: 0 }); }
                else if val == 0 { if let Some(d) = down.take() { if d.max == fingers && ms - d.t <= MAX_MS && d.mv <= MAX_MOVE && ms - last >= COOLDOWN_MS { last = ms; on_tap(); } } }
            } else if ty == EV_KEY && val == 1 { if let (Some(n), Some(d)) = (fingers_of(code), down.as_mut()) { d.max = d.max.max(n); } }
            else if ty == EV_ABS && (code == ABS_X || code == ABS_Y) {
                if let Some(d) = down.as_mut() { let s = if code == ABS_X { &mut d.x } else { &mut d.y }; match *s { None => *s = Some(val), Some(v0) => d.mv = d.mv.max((val - v0).abs()) } }
            }
            o += EV_SIZE;
        }
        rest.drain(..o);
    }
}

/* Start listening. Returns "ok" | "none" (no touchpad) | "denied" (not in the input group). */
pub fn start(fingers: u8, on_tap: Arc<dyn Fn() + Send + Sync>) -> &'static str {
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let devs = touchpads(&std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default());
    if devs.is_empty() { return "none"; }
    let (mut opened, mut denied) = (0, 0);
    for dev in devs {
        match File::open(&dev) {
            Ok(f) => {
                opened += 1;
                let cb = on_tap.clone();
                std::thread::spawn(move || {
                    let mut f = Some(f);
                    while GEN.load(Ordering::SeqCst) == gen { // unplug / resume: reopen every 5 s
                        if let Some(file) = f.take().or_else(|| File::open(&dev).ok()) { read_loop(file, fingers, gen, &*cb); }
                        std::thread::sleep(Duration::from_secs(5));
                    }
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => denied += 1,
            Err(_) => {}
        }
    }
    if opened > 0 { "ok" } else if denied > 0 { "denied" } else { "none" }
}
pub fn stop() { GEN.fetch_add(1, Ordering::SeqCst); }
