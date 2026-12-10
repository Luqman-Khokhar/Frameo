// Toolbar + countdown bridge: window.tb as preload-toolbar.js exposes it under Electron.
(() => {
  const send = (ch, ...args) => window.__TAURI_INTERNALS__.invoke('call', { ch, args });
  const on = (ev) => (fn) => { window.__TAURI__.event.listen(ev, (e) => fn(e.payload)); };
  Object.defineProperty(window, 'tb', { value: Object.freeze({
    pause: () => send('toolbar:pause'), shot: () => send('toolbar:shot'), onShot: on('shot'), stop: () => send('toolbar:stop'),
    move: () => {}, // WebKitGTK's screenX/Y are off by the WM frame extents; the bar is dragged by the window manager instead (below)
    ink: () => send('paint:toggle'), paint: (c, a) => send('paint:cmd', c, a), onPaint: on('paint'),
    onTick: on('tick'), onCount: on('count')
  }) });
  addEventListener('pointerdown', (e) => { if (e.button === 0 && e.target.closest('.bar') && !e.target.closest('button')) send('toolbar:drag'); }, true);
})();
