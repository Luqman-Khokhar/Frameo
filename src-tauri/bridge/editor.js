// Annotate editor bridge: window.ed as preload-editor.js exposes it under Electron. Image bytes travel as raw binary IPC.
(() => {
  const I = () => window.__TAURI_INTERNALS__;
  let cb = null;
  const load = async () => {
    if (!cb) return;
    const [m, buf] = await Promise.all([I().invoke('call', { ch: 'editor:meta', args: [] }), I().invoke('editor_bytes')]);
    if (m) cb({ ...m, buf: new Uint8Array(buf) });
  };
  Object.defineProperty(window, 'ed', { value: Object.freeze({
    onLoad: (fn) => { cb = fn; load(); window.__TAURI__.event.listen('reload', load); },
    save: (ab) => I().invoke('editor_save', new Uint8Array(ab)),
    copy: (ab) => I().invoke('editor_copy', new Uint8Array(ab))
  }) });
})();
