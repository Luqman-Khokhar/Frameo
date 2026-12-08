const { app, BrowserWindow, Tray, Menu, globalShortcut, ipcMain, screen, shell, nativeImage, clipboard, dialog, session, Notification } = require('electron');
const path = require('path');
const fs = require('fs');
const os = require('os');
const settings = require('./settings');
const system = require('./system');
const capture = require('./capture');
const compress = require('./compress');
const editor = require('./editor');
const trimmer = require('./trimmer');
const live = require('./live');
const displays = require('./displays');
const gestures = require('./gestures');
const onboard = require('./onboarding');

app.setName('frameo');
app.commandLine.appendSwitch('class', 'frameo');
if (!app.requestSingleInstanceLock()) { app.quit(); }

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const asset = (n) => path.join(__dirname, '..', 'assets', n);
const R = (n) => path.join(__dirname, 'renderer', n);
const TB = { w: 308, h: 44, ph: 88, gap: 6 }; // ph = live-drawing palette height, shown above/below the bar
// On Linux/X11 Electron works in DIPs; physical pixels = DIPs × the display scale factor.
/* Display the user chose in the Screen picker ('primary' on single-display systems): toolbar, countdown, overlays and "full screen" all follow it. */
const scr = () => displays.current(screen, settings.load().screen);
const target = () => scr().display;
const toPhys = (r) => { const f = target().scale || 1; return { x: Math.round(r.x * f), y: Math.round(r.y * f), width: Math.round(r.width * f), height: Math.round(r.height * f) }; };

/* ---------------- IPC trust: only the main window may call these, and only on files Frameo manages ---------------- */
const fromMain = (e) => !!(mainWin && !mainWin.isDestroyed() && e.sender === mainWin.webContents);
const handle = (ch, fn) => ipcMain.handle(ch, (e, ...a) => { if (!fromMain(e)) throw new Error('forbidden'); return fn(e, ...a); });
const realOf = (p) => { try { return typeof p === 'string' && p ? fs.realpathSync(p) : null; } catch (e) { return null; } };
const isFile = (p) => { try { return fs.statSync(p).isFile(); } catch (e) { return false; } };
const SAVED_RE = /^(Screenshot|Recording) .*\.(png|jpg|webp|mp4|webm)$/, COMPRESSED_RE = /\((medium|low)\)( \(\d+\))?\.mp4$/;
const VIDEO_EXT = new Set(['.mp4', '.webm', '.mkv', '.mov', '.avi', '.m4v']);
const picked = new Set(); // real paths the user chose in the compress file dialog
/* A capture or compressed copy sitting directly in the configured folders (symlinks resolved), else null. */
function itemPath(p) {
  const real = realOf(p); if (!real || !isFile(real)) return null;
  const st = settings.load(), dir = path.dirname(real), name = path.basename(real);
  if (dir === realOf(st.saveDir) && SAVED_RE.test(name)) return real;
  if (dir === realOf(st.compressDir) && COMPRESSED_RE.test(name)) return real;
  return null;
}
/* A readable video file (compress source). */
function videoPath(p) { const real = realOf(p); return real && isFile(real) && VIDEO_EXT.has(path.extname(real).toLowerCase()) ? real : null; }

let mainWin = null, tray = null, toolbarWin = null, overlayWin = null, countdownWin = null;
let env = { wayland: false, ffmpeg: true, helper: true, sinks: [], mics: [], defaultSink: '' };
const rec = new capture.Recorder();
rec.on('failed', (why) => { if (!rec.active) return; notify('Recording stopped', 'Capture failed: ' + why + '. Saving what was recorded.'); stopRecording(); });
let recBase = null, recRect = null, trayFlash = 0, recTimer = null, recMode = 'toolbar', busy = false, overlayDone = null, compressJob = null, paintOpen = false, paintUp = false;

/* ---------------- windows ---------------- */
function createMain() {
  mainWin = new BrowserWindow({
    width: 480, height: 690, frame: false, resizable: false, show: false, title: 'Frameo', icon: asset('icon.png'),
    backgroundColor: '#F4F3F0',
    webPreferences: { preload: R('preload-main.js'), contextIsolation: true, nodeIntegration: false }
  });
  mainWin.setMenuBarVisibility(false);
  mainWin.loadFile(R('index.html'));
  mainWin.once('ready-to-show', () => mainWin.show());
  mainWin.on('close', (e) => { if (!app.isQuitting && settings.load().tray) { e.preventDefault(); mainWin.hide(); } });
}
function showMain() {
  if (!mainWin && onboard.isOpen()) return onboard.focus(); // first run: the tour comes before the main window
  if (!mainWin && !settings.load().onboarded && !envBlocked()) return openTour();
  if (!mainWin) createMain(); else { mainWin.show(); mainWin.focus(); }
}
/* Welcome tour. Closing it (finished or skipped) marks it seen; on first run the main window opens next. */
function openTour() { onboard.open({ env: () => env, onClose: () => { settings.save({ onboarded: true }); if (!app.isQuitting) showMain(); } }); }
function toMain(ch, ...a) { if (mainWin && !mainWin.isDestroyed()) mainWin.webContents.send(ch, ...a); }
const notify = (title, body) => { try { new Notification({ title, body }).show(); } catch (e) { /* ignore */ } };

function createToolbar() {
  const wa = target().workArea;
  toolbarWin = new BrowserWindow({
    width: TB.w, height: TB.h, x: Math.round(wa.x + (wa.width - TB.w) / 2), y: Math.round(wa.y + wa.height - TB.h - 28),
    frame: false, transparent: true, resizable: false, maximizable: false, minimizable: false, skipTaskbar: true,
    focusable: false, hasShadow: false, alwaysOnTop: true, show: false, title: 'Frameo toolbar',
    webPreferences: { preload: R('preload-toolbar.js'), contextIsolation: true }
  });
  toolbarWin.setAlwaysOnTop(true, 'screen-saver');
  toolbarWin.loadFile(R('toolbar.html'));
  return new Promise((res) => toolbarWin.webContents.once('did-finish-load', () => { toolbarWin.showInactive(); res(); }));
}
function closeToolbar() { live.destroy(); paintOpen = false; if (toolbarWin && !toolbarWin.isDestroyed()) toolbarWin.destroy(); toolbarWin = null; }
/* Live drawing while recording: toolbar pencil / shortcut opens the palette and lets the user draw on screen; off keeps the ink visible but click-through. */
async function paintToggle() {
  if (!rec.active || recMode !== 'toolbar' || !toolbarWin || toolbarWin.isDestroyed()) return;
  const b = toolbarWin.getBounds(), extra = TB.ph + TB.gap;
  if (!paintOpen) { paintOpen = true; const d = screen.getDisplayMatching(b).bounds; paintUp = b.y + TB.h / 2 > d.y + d.height / 2; toolbarWin.setBounds({ x: b.x, y: paintUp ? b.y - extra : b.y, width: TB.w, height: TB.h + extra }); }
  else { paintOpen = false; toolbarWin.setBounds({ x: b.x, y: paintUp ? b.y + extra : b.y, width: TB.w, height: TB.h }); }
  toolbarWin.webContents.send('paint', { open: paintOpen, up: paintUp });
  live.setDisplay(target().bounds);
  await live.setDraw(paintOpen);
  if (toolbarWin && !toolbarWin.isDestroyed()) live.setCut('toolbar', toolbarWin.getBounds()); // the WM keeps the overlay above the toolbar, so punch the toolbar's rect out of the overlay: it stays clickable while drawing
}

async function countdown(n) {
  const d = target().bounds;
  countdownWin = new BrowserWindow({ width: 220, height: 220, x: Math.round(d.x + d.width / 2 - 110), y: Math.round(d.y + d.height / 2 - 110),
    frame: false, transparent: true, skipTaskbar: true, focusable: false, hasShadow: false, alwaysOnTop: true, show: false,
    webPreferences: { preload: R('preload-toolbar.js'), contextIsolation: true } });
  countdownWin.setAlwaysOnTop(true, 'screen-saver');
  await countdownWin.loadFile(R('countdown.html'));
  countdownWin.showInactive();
  for (let i = n; i > 0; i--) { if (!countdownWin || countdownWin.isDestroyed()) return false; countdownWin.webContents.send('count', i); await sleep(1000); }
  if (countdownWin && !countdownWin.isDestroyed()) countdownWin.destroy(); countdownWin = null;
  await sleep(300);
  return true;
}

/* Region picker overlay → resolves { rect (physical px), lock, ratio } or null */
function pickRegion(init) {
  return new Promise((resolve) => {
    const d = target(); const b = d.bounds;
    overlayWin = new BrowserWindow({ x: b.x, y: b.y, width: b.width, height: b.height, frame: false, transparent: true, alwaysOnTop: true,
      skipTaskbar: true, resizable: false, movable: false, hasShadow: false, show: false, enableLargerThanScreen: true,
      webPreferences: { preload: R('preload-overlay.js'), contextIsolation: true } });
    overlayWin.setAlwaysOnTop(true, 'screen-saver');
    overlayWin.loadFile(R('overlay.html'));
    overlayWin.webContents.once('did-finish-load', () => { overlayWin.webContents.send('init', { ...init, scale: d.scale }); overlayWin.show(); overlayWin.focus(); });
    overlayDone = (res) => {
      overlayDone = null;
      if (overlayWin && !overlayWin.isDestroyed()) overlayWin.destroy();
      overlayWin = null;
      if (!res || !res.rect) return resolve(null);
      const phys = toPhys({ x: b.x + res.rect.x, y: b.y + res.rect.y, width: res.rect.w, height: res.rect.h });
      resolve({ rect: { x: phys.x, y: phys.y, w: phys.width, h: phys.height }, lock: res.lock, ratio: res.ratio });
    };
  });
}
ipcMain.handle('overlay:done', (e, res) => { if (overlayDone && overlayWin && !overlayWin.isDestroyed() && e.sender === overlayWin.webContents) overlayDone(res); });

/* ---------------- items ---------------- */
const videoMeta = new Map(); // path|mtime|size -> { thumb, dur }: a recording is probed once, not on every refresh
const thumbsDir = () => path.join(app.getPath('userData'), 'thumbs');
function sweepThumbs() { // drop cached thumbnails not touched for 30 days
  try { for (const n of fs.readdirSync(thumbsDir())) { const p = path.join(thumbsDir(), n); if (Date.now() - fs.statSync(p).mtimeMs > 30 * 864e5) fs.rmSync(p, { force: true }); } } catch (e) { /* no cache yet */ }
}
async function itemFor(file) {
  const st = fs.statSync(file); const name = path.basename(file);
  const kind = /^Recording /.test(name) ? 'rec' : 'shot';
  const it = { path: file, name, kind, mtime: st.mtimeMs, bytes: st.size, dur: 0, thumb: '' };
  const mk = file + '|' + st.mtimeMs + '|' + st.size;
  if (kind === 'rec' && videoMeta.has(mk)) return { ...it, ...videoMeta.get(mk) };
  try {
    if (kind === 'shot') it.thumb = nativeImage.createFromPath(file).resize({ width: 112 }).toDataURL();
    else {
      const dir = thumbsDir(); fs.mkdirSync(dir, { recursive: true });
      const tp = path.join(dir, name.replace(/\.[^.]+$/, '') + '-' + Math.round(st.mtimeMs) + '.png'); // mtime in the name: a replaced file never shows an old thumbnail
      if (!fs.existsSync(tp)) await system.run('ffmpeg', ['-y', '-loglevel', 'error', '-ss', '0.3', '-i', file, '-frames:v', '1', '-vf', 'scale=112:-2', tp]);
      if (fs.existsSync(tp)) it.thumb = nativeImage.createFromPath(tp).toDataURL();
      const dur = await system.run('ffprobe', ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', file]);
      it.dur = Math.round(parseFloat(dur) || 0);
      if (it.thumb && it.dur) videoMeta.set(mk, { thumb: it.thumb, dur: it.dur });
    }
  } catch (e) { /* thumbnail is optional */ }
  return it;
}
async function recents() {
  const dir = settings.load().saveDir;
  let names = [];
  try { names = fs.readdirSync(dir).filter((n) => /^(Screenshot|Recording) .*\.(png|jpg|webp|mp4|webm)$/.test(n)); } catch (e) { return []; }
  const stats = await Promise.all(names.map(async (n) => { const p = path.join(dir, n); try { return { p, t: (await fs.promises.stat(p)).mtimeMs }; } catch (e) { return null; } })); // a file can vanish between readdir and stat
  const files = stats.filter(Boolean).sort((a, b) => b.t - a.t).slice(0, 12);
  return (await Promise.all(files.map((f) => itemFor(f.p).catch(() => null)))).filter(Boolean);
}

/* ---------------- capture actions ---------------- */
const envBlocked = () => env.wayland || !env.helper || !env.ffmpeg; // a blocked system shows the main window and its banner first, not the tour
const blocked = () => (env.wayland ? 'wayland' : !env.helper ? 'helper' : !env.ffmpeg ? 'ffmpeg' : busy ? 'busy' : null);
const errInfo = (e) => {
  const m = String((e && e.message) || e);
  const save = /EACCES|EROFS|ENOSPC|ENOENT|permission denied|read-only|No space/i.test(m);
  return { error: save ? 'save' : 'capture', message: m };
};

/* quiet: touchpad tap. The window stays away; the path goes to the clipboard and the tray icon shows a green dot. */
async function doScreenshot(rect, quiet = false) {
  const b = blocked(); if (b) return { error: b };
  busy = true;
  const st = settings.load();
  const wasVisible = mainWin && mainWin.isVisible();
  const edHid = !rec.active && [editor.hide(), trimmer.hide(), onboard.hide()].some(Boolean); // Frameo windows stay out of captures
  try {
    if ((wasVisible || edHid) && !rec.active) { if (wasVisible) mainWin.hide(); await sleep(450); } // let the WM finish fading our windows out
    fs.mkdirSync(st.saveDir, { recursive: true });
    const r = await capture.screenshot({ rect: rect || scr().rect, dir: st.saveDir, fmt: st.img, base: rec.active ? recBase : null });
    const item = await itemFor(r.path);
    if (quiet) { clipboard.writeText(shellPath(item.path)); if (rec.active) shotFeedback(true); else { traySaved(); toMain('recents-changed'); if (wasVisible) showMain(); } }
    else if (!rec.active) { showMain(); toMain('captured', item); if (st.editAfterShot) openEditor(item.path); } else shotFeedback(true); // no notification while recording: the shell would draw it into the video
    return { item };
  } catch (e) {
    const info = errInfo(e);
    if (rec.active) shotFeedback(false); else if (quiet) { notify('Screenshot failed', info.message || 'Could not save the screenshot.'); if (wasVisible) showMain(); } else { showMain(); toMain('capture-error', info); }
    return info;
  } finally { busy = false; if (!rec.active) { editor.restore(); trimmer.restore(); onboard.restore(); } }
}

/* Silent feedback for a screenshot taken during a recording: tick on the toolbar button (never captured), or a tray menu label in tray mode. */
function shotFeedback(ok) {
  if (toolbarWin && !toolbarWin.isDestroyed()) toolbarWin.webContents.send('shot', { ok });
  else if (ok) { trayFlash = Date.now() + 2500; updateTray(); }
}

async function regionScreenshot() {
  if (blocked()) return;
  const st = settings.load();
  if (mainWin && mainWin.isVisible() && !rec.active) mainWin.hide();
  const res = await pickRegion({ mode: 'shot', rect: null, lock: false, ratio: 16 / 9, dim: st.dim, badge: st.badge, ratios: st.ratios, confirm: 'Capture' });
  if (!res) { if (!rec.active) showMain(); return; }
  return doScreenshot(res.rect);
}

async function startRecording(rectIn) {
  const b = blocked(); if (b) return { error: b };
  if (rec.active) return { error: 'busy' };
  if (compressJob || trimmer.busy()) return { error: 'compressing' };
  busy = true;
  const st = settings.load();
  try {
    if (mainWin) mainWin.hide();
    editor.hide(); trimmer.hide(); onboard.hide();
    const rect = rectIn ? { ...rectIn } : scr().rect;
    if (st.cd > 0) { const ok = await countdown(st.cd); if (!ok) { showMain(); editor.restore(); trimmer.restore(); onboard.restore(); return { cancelled: true }; } } else await sleep(450);
    recBase = capture.tmp('base.raw');
    const raw = capture.tmp('first.raw');
    const g = await capture.snapshotBase({ rect, baseFile: recBase, out: raw }); // all Frameo windows are hidden here
    fs.rm(raw, () => {});
    // Show the toolbar, then prove it is absent from a captured frame before recording anything.
    recMode = 'toolbar'; paintOpen = false; let note = '';
    await createToolbar(); await sleep(500);
    const phys = toPhys(toolbarWin.getBounds());
    const visible = await capture.toolbarVisible({ bounds: { x: phys.x, y: phys.y }, base: recBase });
    if (visible) { closeToolbar(); recMode = 'tray'; note = 'The floating toolbar could not be hidden from capture on this system, so controls are in the tray instead.'; }
    const audioSrcs = capture.audioSources(st.audio, env, st);
    recRect = { x: g.x, y: g.y, w: g.w, h: g.h };
    rec.start({ rect: { x: g.x, y: g.y, w: g.w, h: g.h }, base: recBase, fps: st.fps, quality: st.quality, vid: st.vid, dir: st.saveDir, audioSrcs });
    setTray(true);
    clearInterval(recTimer);
    recTimer = setInterval(() => { const s = { ms: rec.ms(), paused: rec.paused }; if (toolbarWin && !toolbarWin.isDestroyed()) toolbarWin.webContents.send('tick', s); updateTray(); }, 500);
    if (note) notify('Recording started', note);
    return { ok: true, mode: recMode, note, audio: audioSrcs.length };
  } catch (e) {
    closeToolbar(); showMain(); editor.restore(); trimmer.restore(); onboard.restore(); const info = errInfo(e); toMain('capture-error', info); return info;
  } finally { busy = false; }
}
async function pauseResume() {
  if (!rec.active) return;
  if (rec.paused) rec.resume(); else await rec.pause();
  if (toolbarWin && !toolbarWin.isDestroyed()) toolbarWin.webContents.send('tick', { ms: rec.ms(), paused: rec.paused });
  updateTray();
}
let stopP = null; // one stop at a time: a second caller (toolbar, tray, quit, recorder failure) joins the first
function stopRecording() { if (stopP) return stopP; if (!rec.active) return Promise.resolve(null); stopP = stopRecordingNow().finally(() => { stopP = null; }); return stopP; }
async function stopRecordingNow() {
  const show = () => { if (!app.isQuitting) showMain(); };
  clearInterval(recTimer); closeToolbar(); setTray(false);
  try {
    const r = await rec.stop();
    if (recBase) fs.rm(recBase, () => {}); recBase = null; recRect = null;
    const item = await itemFor(r.path);
    show(); editor.restore(); trimmer.restore(); onboard.restore(); toMain('captured', item); return { item };
  } catch (e) { show(); editor.restore(); trimmer.restore(); onboard.restore(); const info = errInfo(e); toMain('capture-error', info); return info; }
}

/* ---------------- tray + shortcuts ---------------- */
let savedT = null;
function traySaved() {
  if (!tray) return;
  clearTimeout(savedT); trayFlash = Date.now() + 4000;
  tray.setImage(nativeImage.createFromPath(asset('tray-saved.png')).resize({ width: 22, height: 22 })); updateTray();
  savedT = setTimeout(() => { if (!rec.active) setTray(false); }, 4000);
}
function setTray(recording) {
  clearTimeout(savedT);
  if (!tray) return;
  tray.setImage(nativeImage.createFromPath(asset(recording ? 'tray-rec.png' : 'tray.png')).resize({ width: 22, height: 22 }));
  updateTray();
}
const fmt = (ms) => { const t = Math.floor(ms / 1000); return `${String(Math.floor(t / 60)).padStart(2, '0')}:${String(t % 60).padStart(2, '0')}`; };
function updateTray() {
  if (!tray) return;
  const k = settings.load().keys; const items = [];
  if (rec.active) {
    items.push({ label: `${rec.paused ? 'Paused' : 'Recording'}  ${fmt(rec.ms())}${Date.now() < trayFlash ? '  ·  Screenshot saved' : ''}`, enabled: false },
      { label: rec.paused ? 'Resume' : 'Pause', accelerator: k.pause, registerAccelerator: false, click: pauseResume },
      { label: 'Stop recording', accelerator: k.rec, registerAccelerator: false, click: stopRecording });
  } else {
    if (Date.now() < trayFlash) items.push({ label: 'Screenshot saved · path copied', enabled: false });
    items.push({ label: 'Capture screen', accelerator: k.shotFull, registerAccelerator: false, click: () => doScreenshot(null) },
      { label: 'Capture region…', accelerator: k.shotRegion, registerAccelerator: false, click: regionScreenshot },
      { label: 'Record screen', accelerator: k.rec, registerAccelerator: false, click: () => startRecording(null) });
  }
  items.push({ type: 'separator' }, { label: 'Open Frameo', click: showMain }, { label: 'Quit', click: () => { app.isQuitting = true; app.quit(); } });
  tray.setContextMenu(Menu.buildFromTemplate(items));
  tray.setToolTip(rec.active ? `Frameo — ${rec.paused ? 'paused' : 'recording'} ${fmt(rec.ms())}` : 'Frameo');
}
function registerKeys() {
  globalShortcut.unregisterAll();
  const k = settings.load().keys; const failed = [];
  const reg = (acc, fn, label) => { try { if (!globalShortcut.register(acc, fn)) failed.push(label); } catch (e) { failed.push(label); } };
  reg(k.shotFull, () => doScreenshot(null), 'shotFull');
  reg(k.shotRegion, regionScreenshot, 'shotRegion');
  reg(k.rec, () => (rec.active ? stopRecording() : startRecording(null)), 'rec');
  reg(k.pause, pauseResume, 'pause');
  reg(k.paint, paintToggle, 'paint');
  return failed;
}
/* N-finger touchpad tap = full screenshot. env.gesture: 'ok' | 'off' | 'none' (no touchpad) | 'denied' (not in the input group). */
function setupGestures() {
  const n = settings.load().tapShot;
  if (!n) { gestures.stop(); env.gesture = 'off'; return; }
  env.gesture = gestures.start(n, () => { if (!busy) doScreenshot(null, true); });
}
function setAutostart(on) {
  const dir = path.join(os.homedir(), '.config', 'autostart'); const f = path.join(dir, 'frameo.desktop');
  if (!on) { fs.rmSync(f, { force: true }); return; }
  fs.mkdirSync(dir, { recursive: true });
  const exec = process.env.APPIMAGE || process.execPath;
  const target = !process.env.APPIMAGE && !app.isPackaged ? `"${exec}" "${app.getAppPath()}"` : `"${exec}"`; // dev: the bare electron binary needs the app path too
  fs.writeFileSync(f, `[Desktop Entry]\nType=Application\nName=Frameo\nExec=${target} --hidden\nX-GNOME-Autostart-enabled=true\nIcon=frameo\n`);
}

/* ---------------- IPC ---------------- */
handle('state', async () => {
  env = { ...env, ...(await system.probe()) };
  return { settings: settings.load(), env, displays: scr().list, recording: { active: rec.active, paused: rec.paused }, platform: process.platform };
});
handle('settings:save', (_e, patch) => {
  const before = settings.load(); const after = settings.save(patch);
  if (after.launch !== before.launch) setAutostart(after.launch);
  if (after.tapShot !== before.tapShot) setupGestures();
  let failed = [];
  if (patch && patch.keys) { failed = registerKeys(); updateTray(); }
  return { settings: after, failedKeys: failed, gesture: env.gesture };
});
handle('onboard:open', () => { openTour(); return true; });
handle('region:pick', async (_e, init) => {
  const st = settings.load();
  if (mainWin) mainWin.hide();
  const res = await pickRegion({ ...init, dim: st.dim, badge: st.badge, ratios: st.ratios });
  if (!res) showMain(); // on success the caller captures right away, so the window stays hidden
  return res;
});
function openEditor(p) {
  const f = realOf(p) || '';
  if (rec.active) return { error: 'recording' };
  if (!f || path.dirname(f) !== realOf(settings.load().saveDir) || !/^Screenshot .*\.(png|jpg|webp)$/.test(path.basename(f))) return { error: 'file' };
  return editor.open(f, async (out) => toMain('captured', await itemFor(out)));
}
handle('editor:open', (_e, p) => openEditor(p));
handle('shot', (_e, rect) => doScreenshot(rect));
handle('rec:start', (_e, rect) => startRecording(rect));
handle('rec:pause', pauseResume);
handle('rec:resume', pauseResume);
handle('rec:stop', stopRecording);
handle('recents', recents);
handle('item:delete', async (_e, p) => { const f = itemPath(p); if (!f) return false; try { await shell.trashItem(f); return true; } catch (e) { return false; } });
handle('item:reveal', (_e, p) => { const f = itemPath(p); if (f) shell.showItemInFolder(f); });
handle('item:open', (_e, p) => { const f = itemPath(p); return f ? shell.openPath(f) : ''; });
handle('item:copy', (_e, p) => { const f = itemPath(p); if (!f || !/\.(png|jpg|webp)$/.test(f)) return false; clipboard.writeImage(nativeImage.createFromPath(f)); return true; });
/* Save a copy anywhere (Ctrl+S in the preview) and put its path on the clipboard, quoted for pasting into a shell. */
const shellPath = (p) => /^[\w@%+=:,./-]+$/.test(p) ? p : "'" + p.replace(/'/g, "'\\''") + "'";
let saveAsDir = null;
handle('item:saveAs', async (_e, p) => {
  const f = itemPath(p); if (!f) return { error: 'file' };
  const r = await dialog.showSaveDialog(mainWin, { defaultPath: path.join(saveAsDir || app.getPath('downloads'), path.basename(f)) });
  if (r.canceled || !r.filePath) return null;
  try { if (realOf(r.filePath) !== f) await fs.promises.copyFile(f, r.filePath); } catch (e) { return { error: 'save' }; }
  saveAsDir = path.dirname(r.filePath); clipboard.writeText(shellPath(r.filePath));
  return { path: r.filePath };
});
handle('item:copyPath', (_e, p) => { const f = itemPath(p); if (!f) return false; clipboard.writeText(shellPath(f)); return true; });
handle('dir:choose', async (_e, start) => {
  const r = await dialog.showOpenDialog(mainWin, { properties: ['openDirectory', 'createDirectory'], defaultPath: start || settings.load().saveDir });
  return r.canceled ? null : r.filePaths[0];
});
/* ---------------- compression ---------------- */
handle('compress:pick', async () => {
  const r = await dialog.showOpenDialog(mainWin, { properties: ['openFile'], filters: [{ name: 'Video', extensions: ['mp4', 'webm', 'mkv', 'mov', 'avi', 'm4v'] }] });
  if (r.canceled) return null;
  const real = realOf(r.filePaths[0]); if (real) picked.add(real);
  return r.filePaths[0];
});
handle('compress:probe', async (_e, file) => {
  try {
    const src = videoPath(file); if (!src) return { error: 'Not a readable video file.' };
    const info = await compress.probe(src);
    const plans = {}; for (const k of Object.keys(compress.PRESETS)) { const p = compress.plan(info, k); plans[k] = p.ok ? { ok: true, estBytes: p.targetBytes, height: p.height, fps: Math.round(p.fps) } : { ok: false, reason: p.reason }; }
    return { info: { path: info.file, name: path.basename(info.file), bytes: info.bytes, duration: info.duration, w: info.w, h: info.h, fps: Math.round(info.fps), hasAudio: info.hasAudio }, plans };
  } catch (e) { return { error: e.message }; }
});
handle('compress:start', async (_e, file, key, replaceOriginal) => {
  if (rec.active) return { error: 'recording' };
  if (compressJob) return { error: 'busy' };
  let info, pl; const outDir = settings.load().compressDir;
  try {
    const src = videoPath(file); if (!src) return { error: 'plan', message: 'Not a readable video file.' };
    info = await compress.probe(src); pl = compress.plan(info, key);
    if (!pl.ok) return { error: 'plan', message: pl.reason };
    compress.preflight(pl, outDir);
  } catch (e) { return { error: e.code === 'ENOSPC' ? 'space' : 'plan', message: e.message }; }
  const job = compress.run(info, pl, outDir, (p) => toMain('compress:progress', p));
  compressJob = job;
  job.promise.then(async (r) => {
    let trashed = false;
    if (replaceOriginal === true && (picked.has(info.file) || itemPath(info.file))) { try { await shell.trashItem(info.file); trashed = true; } catch (e) { /* original stays */ } }
    toMain('compress:done', { path: r.path, name: path.basename(r.path), bytes: r.bytes, origBytes: info.bytes, trashed });
    notify('Compression finished', path.basename(r.path));
  }).catch((e) => toMain('compress:done', e.cancelled ? { cancelled: true } : { error: 'failed', message: e.message }))
    .finally(() => { compressJob = null; });
  return { started: true };
});
/* Trim & split: opens the editor window for a video. Results go beside the source only when Frameo manages it or the user picked it in the dialog;
   anything else (a dropped file from elsewhere) is saved to the Compress output folder. */
handle('trim:open', (_e, p) => {
  const f = videoPath(p); if (!f) return { error: 'file' };
  if (rec.active) return { error: 'recording' };
  if (trimmer.busy()) return { error: 'busy' };
  const beside = picked.has(f) || itemPath(f);
  return trimmer.open(f, { outDir: beside ? path.dirname(f) : settings.load().compressDir, canRun: () => (rec.active ? 'recording' : null), onDone: () => toMain('recents-changed') });
});
handle('compress:cancel', () => { if (compressJob) compressJob.cancel(); });
handle('win:min', () => mainWin && mainWin.minimize());
handle('win:close', () => mainWin && mainWin.close());
const fromToolbar = (e) => !!(toolbarWin && !toolbarWin.isDestroyed() && e.sender === toolbarWin.webContents);
ipcMain.on('toolbar:pause', (e) => { if (fromToolbar(e)) pauseResume(); });
ipcMain.on('toolbar:stop', (e) => { if (fromToolbar(e)) stopRecording(); });
ipcMain.on('toolbar:shot', (e) => { if (fromToolbar(e) && rec.active && recRect) doScreenshot({ ...recRect }); }); // screenshot of the recorded area
ipcMain.on('toolbar:move', (e, x, y) => { if (fromToolbar(e) && isFinite(x) && isFinite(y)) { toolbarWin.setBounds({ x: Math.round(x), y: Math.round(y), width: TB.w, height: paintOpen ? TB.h + TB.ph + TB.gap : TB.h }); live.setCut('toolbar', toolbarWin.getBounds()); } });
ipcMain.on('paint:toggle', (e) => { if (toolbarWin && e.sender === toolbarWin.webContents) paintToggle(); });
ipcMain.on('paint:cmd', (e, c, a) => {
  if (!toolbarWin || e.sender !== toolbarWin.webContents || !paintOpen) return;
  if (c === 'tool' && a === 'text') live.send(c, a); else if (c === 'tool' || c === 'color' || c === 'width' || c === 'undo' || c === 'redo' || c === 'clear') live.send(c, a);
});

/* ---------------- lifecycle ---------------- */
app.on('second-instance', showMain);
app.whenReady().then(async () => {
  // Only the main window may use the microphone (live level meters, audio only); every other window and permission is denied.
  const mainMic = (wc, perm, details) => perm === 'media' && !!mainWin && !mainWin.isDestroyed() && wc === mainWin.webContents && (!details || !details.mediaTypes || details.mediaTypes.every((t) => t === 'audio'));
  session.defaultSession.setPermissionRequestHandler((wc, perm, cb, details) => cb(mainMic(wc, perm, details)));
  session.defaultSession.setPermissionCheckHandler((wc, perm, _origin, details) => mainMic(wc, perm, details));
  capture.sweepStaleTmp(); sweepThumbs();
  env = { ...env, ...(await system.probe()) };
  tray = new Tray(nativeImage.createFromPath(asset('tray.png')).resize({ width: 22, height: 22 }));
  tray.on('click', showMain); updateTray();
  registerKeys(); setupGestures();
  for (const ev of ['display-added', 'display-removed', 'display-metrics-changed']) screen.on(ev, () => toMain('displays', scr().list)); // plug/unplug: the Screen picker updates, a vanished choice falls back to primary
  if (!process.argv.includes('--hidden')) showMain(); // first run opens the welcome tour, then the main window
});
app.on('window-all-closed', () => { /* stay in the tray */ });
/* Quitting mid-recording or mid-compression must not lose the recording or leave orphans: stop + save first, then quit. */
let quitStopped = false;
app.on('before-quit', (e) => {
  app.isQuitting = true;
  if (compressJob) compressJob.cancel();
  trimmer.cancel();
  if (rec.active && !quitStopped) { e.preventDefault(); quitStopped = true; stopRecording().finally(() => app.quit()); }
});
app.on('will-quit', () => { gestures.stop(); rec.kill(); globalShortcut.unregisterAll(); if (recBase) fs.rmSync(recBase, { force: true }); capture.cleanupTmp(); });

module.exports = { paintToggle, itemPath, videoPath, doScreenshot, startRecording, pauseResume, stopRecording, regionScreenshot, rec, getMain: () => mainWin, getToolbar: () => toolbarWin, getMode: () => recMode };
