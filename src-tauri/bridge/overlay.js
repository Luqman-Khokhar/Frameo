// Region overlay bridge: window.ov as preload-overlay.js exposes it under Electron. Init data is pulled, so it can't race the page load.
(() => {
  const inv = (ch, ...args) => window.__TAURI_INTERNALS__.invoke('call', { ch, args });
  Object.defineProperty(window, 'ov', { value: Object.freeze({ onInit: (fn) => { inv('overlay:init').then(fn); }, done: (res) => inv('overlay:done', res), bytes: () => window.__TAURI_INTERNALS__.invoke('overlay_bytes'), image: (ab) => window.__TAURI_INTERNALS__.invoke('overlay_image', new Uint8Array(ab)) }) });
})();
