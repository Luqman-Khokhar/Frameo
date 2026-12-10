// Live text box bridge: window.lt as preload-livetext.js exposes it under Electron.
(() => {
  const call = (ch, ...args) => window.__TAURI_INTERNALS__.invoke('call', { ch, args });
  Object.defineProperty(window, 'lt', { value: Object.freeze({
    done: (s) => call('livetext:done', String(s)), onCommit: (fn) => { window.__TAURI__.event.listen('commit', () => fn()); }
  }) });
})();
