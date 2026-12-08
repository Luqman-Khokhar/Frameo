// First-run welcome tour: a larger, frameless window that walks through Frameo's features once.
// Shown on first launch (settings.onboarded = false) and again on demand from Settings → General.
// Like the annotate editor and trimmer, it hides during captures so it never ends up in a screenshot or recording.
const { BrowserWindow, ipcMain, screen } = require('electron');
const path = require('path');
const settings = require('./settings');

const R = (n) => path.join(__dirname, 'renderer', 'onboard', n);
const W = 880, H = 600, MARGIN = 48;
let win = null, hidden = false, onClose = null, envOf = () => ({});

const own = (e) => !!(win && !win.isDestroyed() && e.sender === win.webContents);

/* opts.env() returns the current env (gesture status); opts.onClose() runs once when the tour closes, whether finished or skipped. */
function open(opts = {}) {
  envOf = opts.env || envOf;
  if (win && !win.isDestroyed()) { onClose = opts.onClose || onClose; focus(); return; }
  onClose = opts.onClose || null; hidden = false;
  const wa = screen.getDisplayNearestPoint(screen.getCursorScreenPoint()).workArea; // the screen the user is looking at
  const w = Math.min(W, wa.width - MARGIN), h = Math.min(H, wa.height - MARGIN);
  win = new BrowserWindow({
    width: w, height: h, x: Math.round(wa.x + (wa.width - w) / 2), y: Math.round(wa.y + (wa.height - h) / 2),
    frame: false, resizable: false, maximizable: false, fullscreenable: false, show: false, title: 'Welcome to Frameo',
    icon: path.join(__dirname, '..', 'assets', 'icon.png'), backgroundColor: settings.load().theme === 'dark' ? '#191918' : '#F4F3F0',
    webPreferences: { preload: R('preload-onboard.js'), contextIsolation: true, nodeIntegration: false }
  });
  win.setMenuBarVisibility(false);
  win.loadFile(R('onboard.html'));
  win.once('ready-to-show', () => { if (win && !hidden) { win.show(); win.focus(); } });
  win.on('closed', () => { win = null; hidden = false; const cb = onClose; onClose = null; if (cb) cb(); });
}
function focus() { if (win && !win.isDestroyed() && !hidden) { win.show(); win.focus(); } }
/* Frameo windows must not appear in captures: hide before grabbing, restore after. */
const hide = () => { if (win && !win.isDestroyed() && win.isVisible()) { win.hide(); hidden = true; return true; } return false; };
const restore = () => { if (hidden && win && !win.isDestroyed()) win.show(); hidden = false; };
const close = () => { if (win && !win.isDestroyed()) win.close(); };

ipcMain.handle('onboard:init', (e) => {
  if (!own(e)) throw new Error('forbidden');
  const st = settings.load();
  return { theme: st.theme, keys: st.keys, tapShot: st.tapShot, gesture: envOf().gesture || 'off' };
});
ipcMain.on('onboard:done', (e) => { if (own(e)) close(); });

module.exports = { open, close, focus, hide, restore, isOpen: () => !!(win && !win.isDestroyed()) };
