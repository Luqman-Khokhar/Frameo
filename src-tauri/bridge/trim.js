// Trim & split bridge: window.trim as preload-trim.js exposes it under Electron. The video plays over Tauri's asset protocol.
(() => {
  const I = () => window.__TAURI_INTERNALS__;
  const call = (ch) => (...args) => I().invoke('call', { ch, args });
  const on = (ev, map) => (fn) => { window.__TAURI__.event.listen(ev, (e) => fn(map ? map(e.payload) : e.payload)); };
  Object.defineProperty(window, 'trim', { value: Object.freeze({
    onInfo: on('info', (d) => (d && d.path ? { ...d, url: I().convertFileSrc(d.path) } : d)), onKeys: on('keys'), onReset: on('reset'), onProgress: on('progress'), onDone: on('done'),
    plan: call('trim:plan'), export: call('trim:export'), cancel: call('trim:cancel'), reveal: call('trim:reveal'), openResult: call('trim:open-result'), close: call('trim:close')
  }) });
})();
