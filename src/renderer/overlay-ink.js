/* Annotating on the frozen screen, inside the selection. The canvas holds the whole display; only the selection is exported. */
const Ink = (() => {
  const cv = document.getElementById('cv'), bar = document.getElementById('ink');
  const KEYS = { 1: 'pen', 2: 'line', 3: 'arrow', 4: 'rect', 5: 'ellipse', 6: 'text', 8: 'highlight', 9: 'step', 0: 'pixelate' };
  let P = null, tool = null, drawing = false, tx = null, k = 1, sel = null, ready = null;

  const pt = (e) => [e.clientX * cv.width / innerWidth, e.clientY * cv.height / innerHeight];
  function sync() {
    bar.querySelectorAll('[data-tool]').forEach((b) => b.setAttribute('aria-pressed', b.dataset.tool === tool));
    bar.querySelectorAll('[data-c]').forEach((b) => b.setAttribute('aria-pressed', b.dataset.c === P.color));
    bar.querySelectorAll('[data-w]').forEach((b) => b.setAttribute('aria-pressed', Math.round(b.dataset.w * k) === Math.round(P.width)));
    document.getElementById('undo').disabled = !P.canUndo(); document.getElementById('redo').disabled = !P.canRedo();
    document.body.classList.toggle('drawing', !!tool);
  }
  function commitText(keep = true) {
    if (!tx) return;
    const t = tx; tx = null; // before remove(), which fires blur
    const v = t.value, x = +t.dataset.x, y = +t.dataset.y; t.remove();
    if (keep) P.addText(x, y, v);
  }
  function openText(e) {
    commitText();
    const [x, y] = pt(e), t = document.createElement('textarea');
    t.id = 'tx'; t.rows = 1; t.spellcheck = false; t.setAttribute('aria-label', 'Annotation text');
    t.style.left = e.clientX + 'px'; t.style.top = e.clientY + 'px'; t.style.fontSize = P.textSize() * innerWidth / cv.width + 'px'; t.style.color = P.color;
    t.dataset.x = x; t.dataset.y = y; document.body.appendChild(t); tx = t; t.focus();
    t.addEventListener('blur', () => commitText()); // a click elsewhere places the text
    t.addEventListener('keydown', (ev) => {
      ev.stopPropagation();
      if (ev.key === 'Enter' && !ev.shiftKey) { ev.preventDefault(); commitText(); }
      else if (ev.key === 'Escape') { ev.preventDefault(); commitText(false); }
      else if (ev.ctrlKey && ev.key.toLowerCase() === 's') { ev.preventDefault(); document.getElementById('ok').click(); }
    });
  }
  const setTool = (t) => { commitText(); tool = tool === t ? null : t; if (tool) P.tool = tool; sync(); };

  /* Toolbar beside the selection: right of it, else left, else inside its right edge. */
  function place(r) {
    sel = r;
    bar.hidden = !(r && P); if (bar.hidden) return;
    const bw = bar.offsetWidth, bh = bar.offsetHeight;
    let x = r.x + r.w + 14;
    if (x + bw > innerWidth - 4) x = r.x - bw - 14;
    if (x < 4) x = r.x + r.w - bw - 14;
    bar.style.left = Math.max(4, x) + 'px'; bar.style.top = Math.max(4, Math.min(r.y, innerHeight - bh - 4)) + 'px';
    const main = document.getElementById('bar'), m = main.getBoundingClientRect(), t = bar.getBoundingClientRect(); // keep the Save bar clear of the tools
    if (m.left < t.right && m.right > t.left && m.top < t.bottom && m.bottom > t.top) main.style.left = (t.left - m.width - 8 >= 8 ? t.left - m.width - 8 : t.right + 8) + 'px';
  }

  bar.addEventListener('click', (e) => {
    const b = e.target.closest('button'); if (!b || !P) return;
    if (b.dataset.tool) return setTool(b.dataset.tool);
    commitText();
    if (b.dataset.c) P.color = b.dataset.c; else if (b.dataset.w) P.width = b.dataset.w * k;
    else if (b.id === 'undo') P.undo(); else P.redo();
    sync();
  });

  return {
    load(cfg) { return (ready = this.read(cfg)); },
    async read(cfg) {
      const { w, h } = cfg.frozen, buf = await window.ov.bytes();
      const img = new ImageData(w, h), src = new Uint32Array(buf), dst = new Uint32Array(img.data.buffer);
      for (let i = 0; i < dst.length; i++) { const v = src[i]; dst[i] = 0xff000000 | ((v & 0xff) << 16) | (v & 0xff00) | ((v >>> 16) & 0xff); } // BGRX to RGBA
      const bmp = await createImageBitmap(img);
      cv.hidden = false; k = Math.max(1, w / 1920);
      P = Paint.create({ canvas: cv, base: bmp, onChange: () => P && sync() });
      P.width = 6 * k; sync(); place(sel);
    },
    place,
    get tool() { return tool; },
    get drawing() { return drawing; },
    dirty: () => !!P && (P.count() > 0 || !!tx),
    down(e) {
      if (tool === 'text') return openText(e);
      drawing = true; P.shift = e.shiftKey; P.pointerDown(...pt(e));
    },
    move(e) { P.shift = e.shiftKey; P.pointerMove(...pt(e)); },
    up() { if (!drawing) return; drawing = false; P.pointerUp(); },
    /* Annotation shortcuts; true when the key was used. */
    key(e) {
      if (!P) return false;
      const key = e.key.toLowerCase();
      if (e.ctrlKey && key === 'z') { if (e.shiftKey) P.redo(); else P.undo(); return true; }
      if (e.ctrlKey && key === 'y') { P.redo(); return true; }
      if (e.ctrlKey || e.altKey || e.metaKey) return false;
      if (key === 'escape' && tool) { setTool(tool); return true; } // first Esc puts the tool down, the next one cancels
      if (KEYS[key] && sel) { setTool(KEYS[key]); return true; }
      return false;
    },
    /* PNG of the selection as it looks now. */
    async send(r) {
      await ready; // Ctrl+S can come before the frozen screen has arrived
      if (!P) return;
      commitText(); P.flush();
      const sx = cv.width / innerWidth, sy = cv.height / innerHeight;
      const x = Math.round(r.x * sx), y = Math.round(r.y * sy);
      const out = document.createElement('canvas');
      out.width = Math.max(1, Math.min(cv.width - x, Math.round(r.w * sx))); out.height = Math.max(1, Math.min(cv.height - y, Math.round(r.h * sy)));
      out.getContext('2d').drawImage(cv, x, y, out.width, out.height, 0, 0, out.width, out.height);
      const blob = await new Promise((res) => out.toBlob(res, 'image/png'));
      if (blob) await window.ov.image(await blob.arrayBuffer());
    }
  };
})();
