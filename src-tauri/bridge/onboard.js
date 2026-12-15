// Welcome tour bridge: window.tour as preload-onboard.js exposes it under Electron.
(() => {
  const call = (ch) => () => window.__TAURI_INTERNALS__.invoke('call', { ch, args: [] });
  Object.defineProperty(window, 'tour', { value: Object.freeze({ init: call('onboard:init'), done: call('onboard:done') }) });
})();
