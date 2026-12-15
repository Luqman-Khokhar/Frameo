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
  // Level meters: WebKitGTK lists microphones only, so each output device's monitor is added as a synthetic input
  // ("Monitor of <device>", as Chromium names it) whose stream is a square wave scaled by peaks read in Rust (meters.rs).
  const md = navigator.mediaDevices;
  if (md) {
    const enumOrig = md.enumerateDevices.bind(md), gumOrig = md.getUserMedia.bind(md), feeds = new Map();
    window.__TAURI__.event.listen('meter', (e) => { const f = feeds.get(e.payload.id); if (f) f.gain.gain.setTargetAtTime(e.payload.v, f.ctx.currentTime, 0.015); });
    md.enumerateDevices = async () => [...await enumOrig(), ...((await inv('meter:monitors')()) || []).map((s) => ({ kind: 'audioinput', deviceId: 'frameo-mon:' + s.name, groupId: '', label: 'Monitor of ' + s.description, toJSON() { return this; } }))];
    md.getUserMedia = async (c) => {
      const want = c && c.audio && c.audio.deviceId && c.audio.deviceId.exact;
      if (typeof want !== 'string' || !want.startsWith('frameo-mon:')) return gumOrig(c);
      const r = await inv('meter:start')(want.slice(11));
      if (!r || r.error) throw new DOMException('Monitor unavailable', 'NotFoundError');
      const ctx = new AudioContext(), osc = ctx.createOscillator(), gain = ctx.createGain(), dest = ctx.createMediaStreamDestination();
      osc.type = 'square'; osc.frequency.value = 100; gain.gain.value = 0; osc.connect(gain).connect(dest); osc.start();
      feeds.set(r.id, { ctx, gain });
      const stream = dest.stream;
      for (const t of stream.getTracks()) { const stop = t.stop.bind(t); t.stop = () => { stop(); feeds.delete(r.id); inv('meter:stop')(r.id); ctx.close(); }; }
      return stream;
    };
  }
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
