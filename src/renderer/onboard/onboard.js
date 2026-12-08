/* Welcome tour: static slides, Back/Next/Skip, arrow keys and Esc. Data (theme, shortcuts, touchpad status) comes from the main process. */
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
let D = { keys: {}, tapShot: 4, gesture: 'off' }, i = 0;

const keys = (k) => (k ? `<span class="keys">${k.split('+').map((x) => `<span class="kbd">${esc(x === 'Control' ? 'Ctrl' : x)}</span>`).join('')}</span>` : '');

/* ---------- illustrations (400×280, theme-aware via classes in onboard.css) ---------- */
const svg = (body) => `<svg viewBox="0 0 400 280" fill="none" aria-hidden="true">${body}</svg>`;
const screenF = (inner = '') => `<rect x="20" y="16" width="360" height="232" rx="10" class="i-s i-l" stroke-width="1.5"/><path d="M20 38h360" class="i-l" stroke-width="1.5"/><circle cx="36" cy="27" r="3.5" class="i-t"/><circle cx="48" cy="27" r="3.5" class="i-t"/><circle cx="60" cy="27" r="3.5" class="i-t"/>${inner}`;
const filler = `<rect x="44" y="58" width="120" height="10" rx="5" class="i-t"/><rect x="44" y="78" width="200" height="8" rx="4" class="i-t"/><rect x="44" y="94" width="170" height="8" rx="4" class="i-t"/><rect x="44" y="118" width="96" height="70" rx="6" class="i-t"/><rect x="152" y="118" width="96" height="70" rx="6" class="i-t"/><rect x="260" y="118" width="96" height="70" rx="6" class="i-t"/>`;
const pill = (x, y, w, text) => `<rect x="${x}" y="${y}" width="${w}" height="24" rx="12" class="i-c i-l" stroke-width="1"/><text x="${x + w / 2}" y="${y + 16}" text-anchor="middle" class="i-ctxt">${text}</text>`;

const ART = {
  welcome: svg(screenF(`<g transform="translate(152 84) scale(4)"><path d="M4 9V6a2 2 0 0 1 2-2h3M15 4h3a2 2 0 0 1 2 2v3M20 15v3a2 2 0 0 1-2 2h-3M9 20H6a2 2 0 0 1-2-2v-3" stroke="var(--text)" stroke-width="1.4" stroke-linecap="round"/><circle cx="12" cy="12" r="3.2" class="i-a"/></g>`
    + pill(116, 196, 168, 'Offline · No account'))),
  shot: svg(screenF(filler + `<rect x="104" y="70" width="200" height="132" rx="2" class="i-as" stroke-width="2" stroke-dasharray="6 4" style="fill:var(--oliveSoft)"/>`
    + [[104, 70], [304, 70], [104, 202], [304, 202]].map(([x, y]) => `<rect x="${x - 5}" y="${y - 5}" width="10" height="10" rx="2" class="i-s i-as" stroke-width="2"/>`).join('')
    + pill(156, 210, 96, '1280 × 720'))),
  tap: svg(`<rect x="80" y="30" width="240" height="160" rx="18" class="i-s i-l" stroke-width="1.5"/>`
    + [134, 178, 222, 266].map((x, n) => `<circle cx="${x}" cy="104" r="18" class="i-as pulse" stroke-width="2" style="animation-delay:${n * 0.08}s"/><circle cx="${x}" cy="104" r="13" class="i-a"/>`).join('')
    + `<text x="200" y="168" text-anchor="middle" class="i-txt">Tap anywhere on the touchpad</text>` + pill(110, 216, 180, 'Saved · path copied')),
  rec: svg(screenF(filler + `<rect x="98" y="194" width="204" height="40" rx="20" class="i-as" stroke-width="1.5" stroke-dasharray="4 4"/>`
    + `<rect x="104" y="200" width="192" height="28" rx="14" class="i-c i-l" stroke-width="1"/><circle cx="122" cy="214" r="10" class="i-a pulse"/><circle cx="122" cy="214" r="5" class="i-a"/>`
    + `<text x="138" y="218" class="i-ctxt" style="font-variant-numeric:tabular-nums">00:42</text>`
    + `<path d="M206 221l1.5-5 7-7a1.4 1.4 0 0 1 2 0l1 1a1.4 1.4 0 0 1 0 2l-7 7z" stroke="var(--chromeInk)" stroke-width="1.4" stroke-linejoin="round"/>`
    + `<rect x="234" y="207" width="3.5" height="14" rx="1" class="i-ci"/><rect x="241" y="207" width="3.5" height="14" rx="1" class="i-ci"/><rect x="262" y="207" width="14" height="14" rx="2.5" class="i-ci"/>`
    + `<text x="200" y="186" text-anchor="middle" class="i-txt">Never in the video</text>`)),
  draw: svg(screenF(filler + `<ellipse cx="114" cy="64" rx="84" ry="20" class="i-as" stroke-width="3" transform="rotate(-3 114 64)"/>`
    + `<path d="M330 74c-30 4-60 20-90 44" class="i-as" stroke-width="3" stroke-linecap="round"/><path d="M252 104l-14 16 20-4" class="i-as" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>`
    + `<path d="M60 206c14-14 26 8 40-4s22-16 36-2 24 4 34-6" stroke="var(--ok)" stroke-width="3" stroke-linecap="round"/>`
    + `<rect x="206" y="198" width="150" height="34" rx="17" class="i-c i-l" stroke-width="1"/>`
    + ['var(--accent)', 'var(--ok)', 'var(--chromeInk)', 'var(--muted)'].map((c, n) => `<circle cx="${226 + n * 22}" cy="215" r="7" style="fill:${c}"/>`).join('')
    + `<path d="M318 222l1.5-5 7-7a1.4 1.4 0 0 1 2 0l1 1a1.4 1.4 0 0 1 0 2l-7 7z" stroke="var(--chromeInk)" stroke-width="1.4" stroke-linejoin="round"/>`)),
  edit: svg(`<text x="40" y="44" class="i-txt">Trim · Split</text>`
    + Array.from({ length: 8 }, (_, n) => `<rect x="${40 + n * 41}" y="56" width="37" height="54" rx="4" class="i-t"/>`).join('')
    + `<rect x="40" y="52" width="86" height="62" class="i-b" opacity=".75"/><rect x="290" y="52" width="70" height="62" class="i-b" opacity=".75"/>`
    + `<rect x="126" y="52" width="164" height="62" rx="4" class="i-as" stroke-width="2.5"/><rect x="120" y="66" width="10" height="34" rx="3" class="i-a"/><rect x="286" y="66" width="10" height="34" rx="3" class="i-a"/>`
    + `<path d="M200 46v74" stroke="var(--text)" stroke-width="2"/><circle cx="200" cy="46" r="4" class="i-x"/>`
    + `<text x="40" y="166" class="i-txt">Compress</text><rect x="40" y="178" width="320" height="16" rx="8" class="i-t"/><text x="366" y="191" text-anchor="end" class="i-txt" dx="-6" style="fill:var(--text)">48 MB</text>`
    + `<rect x="40" y="206" width="70" height="16" rx="8" class="i-a"/><text x="120" y="219" class="i-txt" style="fill:var(--text)">9 MB · Low copy</text>`),
  tray: svg(`<rect x="20" y="20" width="360" height="30" rx="6" class="i-c i-l" stroke-width="1"/><circle cx="268" cy="35" r="6" class="i-ci" opacity=".5"/><circle cx="290" cy="35" r="6" class="i-ci" opacity=".5"/>`
    + `<rect x="304" y="25" width="22" height="20" rx="4" class="i-a"/><circle cx="315" cy="35" r="4" class="i-ci"/><text x="366" y="39" text-anchor="end" class="i-ctxt">9:41</text>`
    + `<rect x="210" y="58" width="160" height="138" rx="8" class="i-s i-l" stroke-width="1.5"/>`
    + ['Full screenshot', 'Region screenshot', 'Start recording', 'Open Frameo', 'Quit'].map((t, n) => `<text x="226" y="${82 + n * 22 + (n === 4 ? 10 : 0)}" class="i-txt" style="fill:var(--text)">${t}</text>`).join('')
    + `<path d="M222 163h136" class="i-l" stroke-width="1"/>`
    + ['Ctrl', 'Alt', '3'].map((k, n) => `<rect x="${40 + n * 54}" y="210" width="${46}" height="34" rx="5" class="i-s i-l" stroke-width="1.5"/><text x="${63 + n * 54}" y="232" text-anchor="middle" class="i-txt" style="fill:var(--text)">${k}</text>`).join(''))
};

/* ---------- slides ---------- */
function tapNote() {
  const n = D.tapShot, g = D.gesture;
  if (!n) return '<div class="note">Off right now. Turn it on in Settings → Shortcuts.</div>';
  if (g === 'denied') return '<div class="note warn">Frameo needs touchpad access first. Run <code>sudo usermod -aG input $USER</code>, then sign out and back in.</div>';
  if (g === 'none') return '<div class="note">No multi-finger touchpad found on this computer, so this one is skipped.</div>';
  return `<div class="note">On: tap with ${n} fingers. Change it in Settings → Shortcuts.</div>`;
}
const SLIDES = () => {
  const k = D.keys;
  return [
    { art: 'welcome', eye: 'Welcome', h: 'Welcome to Frameo', p: 'Screenshots and screen recordings for Linux, fully offline. Frameo’s own windows and controls never show up in what you capture.', pts: ['A quick look at what it can do. Takes under a minute.'] },
    { art: 'shot', eye: 'Screenshots', h: 'Capture any part of the screen', p: 'Pick what to grab, then find it in Recent with Copy, Save as and Annotate.', pts: [
      `<b>Full screen</b>${keys(k.shotFull)}`, `<b>Region</b>: drag, move and resize, with aspect-ratio presets${keys(k.shotRegion)}`,
      '<b>Custom size</b>: exact width × height', '<b>Annotate</b>: arrows, shapes and text on any screenshot'] },
    { art: 'tap', eye: 'Touchpad', h: 'Tap with 3 or 4 fingers to capture', p: 'A multi-finger tap anywhere on the touchpad takes a full screenshot, even with Frameo in the tray. The file path goes straight to your clipboard.', pts: [], extra: tapNote },
    { art: 'rec', eye: 'Recording', h: 'Record your screen', p: 'Record the full screen, a region or an exact size. A small floating toolbar stays out of the video.', pts: [
      `<b>Start or stop</b>${keys(k.rec)}`, `<b>Pause and resume</b>${keys(k.pause)}`,
      '<b>Audio</b>: system sound, microphone or both', '<b>Countdown</b> before it starts, MP4 or WebM output'] },
    { art: 'draw', eye: 'Live drawing', h: 'Draw on screen while you record', p: `Press the pen on the toolbar, or ${keys(k.paint)}, to point things out as you go. The ink is recorded; the toolbar and palette are not.`, pts: [
      'Pen, line, arrow, rectangle, ellipse, text and eraser', 'Colours, three widths, undo, redo and clear', 'Turn drawing off and clicks pass through to your apps'] },
    { art: 'edit', eye: 'Editing', h: 'Trim, split and compress', p: 'Clean up a recording without leaving Frameo. Your original file is never changed.', pts: [
      '<b>Trim</b>: cut out one or more parts', '<b>Split</b>: keep just the part you want', '<b>Lossless</b> or <b>frame-accurate</b> export',
      '<b>Compress</b>: smaller Medium or Low copy, ready to share. Drop any video on the window to start'] },
    { art: 'tray', eye: 'Always ready', h: 'One shortcut away', p: 'Closing the window keeps Frameo in the tray, so shortcuts and touchpad taps keep working.', pts: [
      'Change any shortcut in Settings → Shortcuts', 'Start Frameo at login from Settings → General', 'See this tour again from Settings → General'] }
  ];
};

function render(focusNext) {
  const all = SLIDES(), s = all[i], last = i === all.length - 1;
  $('#slide').innerHTML = `<div class="art enter">${ART[s.art]}</div><div class="copy enter"><span class="eyebrow">${s.eye}</span><h1 id="title">${s.h}</h1><p>${s.p}</p>${s.pts.length ? `<ul class="pts">${s.pts.map((x) => `<li><span>${x}</span></li>`).join('')}</ul>` : ''}${s.extra ? s.extra() : ''}</div>`;
  $('#step').textContent = `${i + 1} of ${all.length}`;
  $('#dots').innerHTML = all.map((x, n) => `<button class="obdot" data-i="${n}" aria-label="Step ${n + 1}: ${esc(x.eye)}" ${n === i ? 'aria-current="step"' : ''}></button>`).join('');
  const back = $('#back'); if (back.hidden !== (i === 0)) back.hidden = i === 0;
  $('#skip').hidden = last;
  $('#next').textContent = last ? 'Get started' : 'Next';
  if (focusNext || (document.activeElement && (document.activeElement.hidden || document.activeElement === document.body))) $('#next').focus();
}
const go = (n) => { const max = SLIDES().length - 1; const t = Math.max(0, Math.min(max, n)); if (t !== i) { i = t; render(); } };
const done = () => window.tour.done();

$('#next').onclick = () => (i === SLIDES().length - 1 ? done() : go(i + 1));
$('#back').onclick = () => { go(i - 1); if (i === 0) $('#next').focus(); };
$('#skip').onclick = done; $('#x').onclick = done;
$('#dots').onclick = (e) => { const b = e.target.closest('.obdot'); if (b) { go(+b.dataset.i); $('#dots .obdot[aria-current]').focus(); } };
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') { e.preventDefault(); return done(); }
  if (e.key === 'ArrowRight' && i < SLIDES().length - 1) { e.preventDefault(); go(i + 1); }
  else if (e.key === 'ArrowLeft') { e.preventDefault(); go(i - 1); }
});

(async () => {
  try { D = { ...D, ...(await window.tour.init()) }; } catch (e) { /* defaults are fine */ }
  document.body.className = D.theme === 'dark' ? 'dark' : 'light';
  render(true);
})();
