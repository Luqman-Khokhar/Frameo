// Touchpad tap detector: synthetic evdev streams.
const assert = require('assert');
const { detector, touchpads } = require('../src/gestures.js');
const ev = (ms, type, code, value) => { const b = Buffer.alloc(24); b.writeBigInt64LE(BigInt(Math.floor(ms / 1000)), 0); b.writeBigInt64LE(BigInt((ms % 1000) * 1000), 8); b.writeUInt16LE(type, 16); b.writeUInt16LE(code, 18); b.writeInt32LE(value, 20); return b; };
const TOOL = { 1: 0x145, 2: 0x14d, 3: 0x14e, 4: 0x14f, 5: 0x148 };
function tap(t0, n, dur, move = 0) {
  const out = [ev(t0, 1, 0x14a, 1), ev(t0, 3, 0, 1000), ev(t0, 3, 1, 500)];
  for (let i = 2; i <= n; i++) out.push(ev(t0 + i * 10, 1, TOOL[i - 1], 0), ev(t0 + i * 10, 1, TOOL[i], 1));
  if (move) out.push(ev(t0 + dur / 2, 3, 0, 1000 + move));
  out.push(ev(t0 + dur, 1, TOOL[n], 0), ev(t0 + dur, 1, 0x14a, 0));
  return Buffer.concat(out);
}
let hits = 0; const feed = detector(4, () => hits++);
feed(tap(10000, 4, 150)); assert.strictEqual(hits, 1, '4-finger tap fires');
feed(tap(10500, 4, 150)); assert.strictEqual(hits, 1, 'cooldown blocks double fire');
feed(tap(20000, 3, 150)); assert.strictEqual(hits, 1, '3 fingers ignored when set to 4');
feed(tap(30000, 5, 150)); assert.strictEqual(hits, 1, '5 fingers ignored');
feed(tap(40000, 4, 900)); assert.strictEqual(hits, 1, 'long press ignored');
feed(tap(50000, 4, 150, 800)); assert.strictEqual(hits, 1, 'swipe ignored');
const b = tap(60000, 4, 150); feed(b.subarray(0, 37)); feed(b.subarray(37)); assert.strictEqual(hits, 2, 'event split across chunks');
let h3 = 0; detector(3, () => h3++)(tap(1000, 3, 120)); assert.strictEqual(h3, 1, '3-finger tap fires when set to 3');
const proc = 'I: Bus=0018\nN: Name="X Touchpad"\nH: Handlers=mouse1 event6 \nB: EV=1b\nB: KEY=e520 10000 0 0 0 0\nB: ABS=2e0800000000003\n\nI: Bus=0011\nN: Name="Keyboard"\nH: Handlers=sysrq kbd event3\nB: KEY=402000000 3803078f800d001\n';
assert.deepStrictEqual(touchpads(proc), ['/dev/input/event6']);
console.log('[gestures] ALL PASS');
