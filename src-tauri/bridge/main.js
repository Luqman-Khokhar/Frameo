// Main-window bridge: the same window.frameo API preload-main.js exposes under Electron, over Tauri IPC.
// Injected as an initialization script, so src/renderer/app.js runs unchanged on both shells.
(() => {
  const I = () => window.__TAURI_INTERNALS__;
  const inv = (ch) => (...args) => I().invoke('call', { ch, args });
  const dropped = new Map(); // file name -> absolute path of the last native drop
  const api = {
    state: inv('state'), saveSettings: inv('settings:save'), pickRegion: inv('region:pick'),
    shot: inv('shot'), recStart: inv('rec:start'), recPause: inv('rec:pause'), recResume: inv('rec:resume'), recStop: inv('rec:stop'),
    recents: inv('recents'), del: inv('item:delete'), reveal: inv('item:reveal'), open: inv('item:open'), copy: inv('item:copy'), saveAs: inv('item:saveAs'), copyPath: inv('item:copyPath'), annotate: inv('editor:open'), tour: inv('onboard:open'),
    chooseDir: inv('dir:choose'), cmpPick: inv('compress:pick'), trimOpen: inv('trim:open'), cmpProbe: inv('compress:probe'), cmpStart: inv('compress:start'), cmpCancel: inv('compress:cancel'),
    pathFor: (f) => dropped.get(f.name) || '', minimize: inv('win:min'), close: inv('win:close'),
    fileUrl: (p) => I().convertFileSrc(p),
    on: (ch, fn) => { window.__TAURI__.event.listen(ch, (e) => fn(e.payload)); }
  };
  Object.defineProperty(window, 'frameo', { value: Object.freeze(api) });
  addEventListener('DOMContentLoaded', () => {
    // Native file drops arrive as Tauri events; replay them as the DOM drag events app.js listens for.
    const ev = window.__TAURI__.event;
    const fire = (type, files) => { const dt = new DataTransfer(); for (const f of files || []) dt.items.add(f); document.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: dt })); };
    ev.listen('tauri://drag-enter', () => fire('dragenter'));
    ev.listen('tauri://drag-leave', () => fire('dragleave'));
    ev.listen('tauri://drag-drop', (e) => { dropped.clear(); const files = ((e.payload && e.payload.paths) || []).map((p) => { const n = p.split('/').pop(); dropped.set(n, p); return new File([], n); }); fire('drop', files); });
    // Frameless window: the titlebar moves it (Electron used -webkit-app-region: drag).
    const bar = document.querySelector('.titlebar');
    if (bar) bar.addEventListener('mousedown', (e) => { if (e.button === 0 && !e.target.closest('button, .nodrag, input, select, a')) inv('win:drag')(); });
  });
})();
