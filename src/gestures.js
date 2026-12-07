// Touchpad tap gesture: an N-finger tap (3 or 4) anywhere on the touchpad fires onTap.
// Reads evdev directly (/dev/input/eventN, needs the 'input' group). Read-only: the touchpad is not grabbed, so the cursor keeps working.
const fs = require('fs');

const EV_KEY = 1, EV_ABS = 3, ABS_X = 0, ABS_Y = 1, BTN_TOUCH = 0x14a;
const TOOLS = { 0x145: 1, 0x14d: 2, 0x14e: 3, 0x14f: 4, 0x148: 5 }; // BTN_TOOL_FINGER .. QUINTTAP -> finger count
const EV_SIZE = 24; // struct input_event on 64-bit: timeval(16) + type(2) + code(2) + value(4)
const MAX_MS = 400, MAX_MOVE = 250, COOLDOWN_MS = 1000; // a tap is short and still; swipes and drags are ignored

/* Touchpads from /proc/bus/input/devices: devices reporting BTN_TOOL_QUADTAP (multi-finger) and absolute axes. */
function touchpads(text) {
  const src = text != null ? text : (() => { try { return fs.readFileSync('/proc/bus/input/devices', 'utf8'); } catch (e) { return ''; } })();
  return src.split(/\n\s*\n/).map((b) => {
    const ev = /^H: Handlers=.*\b(event\d+)\b/m.exec(b), key = /^B: KEY=([0-9a-f ]+)$/m.exec(b), abs = /^B: ABS=/m.test(b);
    if (!ev || !key || !abs) return null;
    const words = key[1].trim().split(/\s+/).reverse(); // last word holds bits 0..63
    const bit = (n) => { const w = words[Math.floor(n / 64)]; return !!w && (BigInt('0x' + w) >> BigInt(n % 64)) & 1n; };
    return bit(0x14f) && bit(BTN_TOUCH) ? '/dev/input/' + ev[1] : null;
  }).filter(Boolean);
}

/* Feed raw evdev bytes; calls onTap when exactly `fingers` fingers tap and lift. */
function detector(fingers, onTap) {
  let rest = Buffer.alloc(0), down = null, last = 0;
  return (chunk) => {
    const buf = rest.length ? Buffer.concat([rest, chunk]) : chunk; let o = 0;
    for (; o + EV_SIZE <= buf.length; o += EV_SIZE) {
      const ms = Number(buf.readBigInt64LE(o)) * 1000 + Number(buf.readBigInt64LE(o + 8)) / 1000;
      const type = buf.readUInt16LE(o + 16), code = buf.readUInt16LE(o + 18), value = buf.readInt32LE(o + 20);
      if (type === EV_KEY && code === BTN_TOUCH) {
        if (value === 1) down = { t: ms, max: 1, x: null, y: null, move: 0 };
        else if (value === 0 && down) {
          const d = down; down = null;
          if (d.max === fingers && ms - d.t <= MAX_MS && d.move <= MAX_MOVE && ms - last >= COOLDOWN_MS) { last = ms; onTap(); }
        }
      } else if (type === EV_KEY && TOOLS[code] && value === 1 && down) down.max = Math.max(down.max, TOOLS[code]);
      else if (type === EV_ABS && (code === ABS_X || code === ABS_Y) && down) {
        const k = code === ABS_X ? 'x' : 'y';
        if (down[k] === null) down[k] = value; else down.move = Math.max(down.move, Math.abs(value - down[k]));
      }
    }
    rest = buf.subarray(o);
  };
}

/* Start listening. Returns 'ok' | 'none' (no touchpad) | 'denied' (not in the input group). */
let streams = [], retry = null;
function start(fingers, onTap) {
  stop();
  const devs = touchpads(); if (!devs.length) return 'none';
  let denied = 0;
  for (const dev of devs) {
    try { fs.accessSync(dev, fs.constants.R_OK); } catch (e) { denied++; continue; }
    const s = fs.createReadStream(dev, { highWaterMark: EV_SIZE * 64 });
    s.on('data', detector(fingers, onTap));
    s.on('error', () => { if (streams.includes(s) && !retry) retry = setTimeout(() => { retry = null; start(fingers, onTap); }, 5000); }); // unplug / resume: reopen
    streams.push(s);
  }
  return streams.length ? 'ok' : denied ? 'denied' : 'none';
}
function stop() { clearTimeout(retry); retry = null; const old = streams; streams = []; for (const s of old) s.destroy(); }

module.exports = { start, stop, touchpads, detector };
