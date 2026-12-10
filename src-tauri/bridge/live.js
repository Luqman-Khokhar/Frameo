// Live ink overlay bridge: window.live as preload-live.js exposes it under Electron.
(() => {
  const call = (ch, ...args) => window.__TAURI_INTERNALS__.invoke('call', { ch, args });
  Object.defineProperty(window, 'live', { value: Object.freeze({
    onCmd: (fn) => { window.__TAURI__.event.listen('cmd', (e) => fn(e.payload.c, e.payload.a)); },
    text: (d) => call('live:text', d), down: () => call('live:down')
  }) });
})();
