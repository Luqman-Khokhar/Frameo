/* Frameo paint engine: vector annotations on a canvas. No DOM chrome, no image dependency, so the
   screenshot editor and (later) the live recording overlay share it. Coordinates are canvas pixels. */
(function (g) {
  const TOOLS = ['pen', 'line', 'arrow', 'rect', 'ellipse', 'text', 'eraser', 'highlight', 'step', 'pixelate', 'crop'];
  const FONT = (s) => '600 ' + s + 'px system-ui, Ubuntu, sans-serif';
  const textSize = (o) => o.w * 4 + 12;

  const norm = (a, b) => ({ x: Math.min(a[0], b[0]), y: Math.min(a[1], b[1]), w: Math.abs(b[0] - a[0]), h: Math.abs(b[1] - a[1]) });

  function create(opts) {
    const canvas = opts.canvas, base = opts.base || null, onChange = opts.onChange || function () {};
    if (base) { canvas.width = base.width; canvas.height = base.height; } else { canvas.width = opts.width || canvas.width; canvas.height = opts.height || canvas.height; }
    const ctx = canvas.getContext('2d');
    let hist = [[]], hi = 0, list = hist[0], cur = null, raf = 0;

    const p = { tool: 'pen', color: '#E5484D', width: 6, shift: false };

    /* ---- drawing ---- */
    function textBox(o) {
      const s = textSize(o), lines = o.s.split('\n'); ctx.font = FONT(s);
      let w = 0; for (const l of lines) w = Math.max(w, ctx.measureText(l).width);
      return { x: o.x, y: o.y, w, h: lines.length * s * 1.25, s, lines };
    }
    function draw(o, ctx, step) {
      if (o.t === 'crop') return; // applied to the whole canvas in render()
      if (o.t === 'pixelate') return pixelate(o, ctx);
      ctx.strokeStyle = o.c; ctx.fillStyle = o.c; ctx.lineWidth = o.w; ctx.lineCap = 'round'; ctx.lineJoin = 'round';
      ctx.globalCompositeOperation = o.t === 'erase' ? 'destination-out' : 'source-over'; // erase strokes only wipe ink, never the base image
      if (o.t === 'highlight') ctx.globalAlpha = 0.4; // one stroke() call, so overlapping parts don't darken
      if (o.t === 'pen' || o.t === 'erase' || o.t === 'highlight') {
        const q = o.pts;
        if (q.length < 4) { ctx.beginPath(); ctx.arc(q[0], q[1], o.w / 2, 0, 6.2832); ctx.fill(); ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over'; return; }
        ctx.beginPath(); ctx.moveTo(q[0], q[1]);
        for (let i = 2; i < q.length - 2; i += 2) ctx.quadraticCurveTo(q[i], q[i + 1], (q[i] + q[i + 2]) / 2, (q[i + 1] + q[i + 3]) / 2);
        ctx.lineTo(q[q.length - 2], q[q.length - 1]); ctx.stroke();
      } else if (o.t === 'line' || o.t === 'arrow') {
        ctx.beginPath(); ctx.moveTo(o.a[0], o.a[1]); ctx.lineTo(o.b[0], o.b[1]); ctx.stroke();
        if (o.t === 'arrow') {
          const ang = Math.atan2(o.b[1] - o.a[1], o.b[0] - o.a[0]), h = Math.max(14, o.w * 4);
          ctx.beginPath(); ctx.moveTo(o.b[0], o.b[1]);
          ctx.lineTo(o.b[0] - h * Math.cos(ang - 0.45), o.b[1] - h * Math.sin(ang - 0.45));
          ctx.lineTo(o.b[0] - h * Math.cos(ang + 0.45), o.b[1] - h * Math.sin(ang + 0.45));
          ctx.closePath(); ctx.fill();
        }
      } else if (o.t === 'rect') { const r = norm(o.a, o.b); ctx.strokeRect(r.x, r.y, r.w, r.h); }
      else if (o.t === 'ellipse') {
        const r = norm(o.a, o.b); ctx.beginPath(); ctx.ellipse(r.x + r.w / 2, r.y + r.h / 2, r.w / 2, r.h / 2, 0, 0, 6.2832); ctx.stroke();
      } else if (o.t === 'text') {
        const b = textBox(o); ctx.textBaseline = 'top'; ctx.font = FONT(b.s);
        b.lines.forEach((l, i) => ctx.fillText(l, o.x, o.y + i * b.s * 1.25));
      } else if (o.t === 'step') {
        const rad = o.w * 2 + 8, [x, y] = o.b, n = parseInt(o.c.slice(1), 16);
        ctx.beginPath(); ctx.arc(x, y, rad, 0, 6.2832); ctx.fill();
        ctx.fillStyle = (n >> 16) * 0.299 + ((n >> 8) & 255) * 0.587 + (n & 255) * 0.114 > 150 ? '#000000' : '#FFFFFF'; // readable on any ink colour
        ctx.font = FONT(Math.round(rad * 1.15)); ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
        ctx.fillText(String(step), x, y + rad * 0.06); ctx.textAlign = 'start';
      }
      ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over';
    }
    // Redaction: average the base image into large blocks. Reads the base only, never the ink.
    const tiny = document.createElement('canvas'), tctx = tiny.getContext('2d');
    function pixelate(o, ctx) {
      if (!base) return;
      const r = norm(o.a, o.b), x = Math.max(0, Math.floor(r.x)), y = Math.max(0, Math.floor(r.y));
      const w = Math.min(base.width, Math.ceil(r.x + r.w)) - x, h = Math.min(base.height, Math.ceil(r.y + r.h)) - y;
      if (w < 1 || h < 1) return;
      const block = Math.max(16, o.w * 2);
      tiny.width = Math.ceil(w / block); tiny.height = Math.ceil(h / block);
      ctx.globalCompositeOperation = 'source-over'; // never inherit an eraser's destination-out: that would expose the text
      tctx.imageSmoothingQuality = 'high'; tctx.drawImage(base, x, y, w, h, 0, 0, tiny.width, tiny.height);
      ctx.imageSmoothingEnabled = false; ctx.drawImage(tiny, 0, 0, tiny.width, tiny.height, x, y, w, h); ctx.imageSmoothingEnabled = true;
    }
    // Ink is drawn on its own layer so erase strokes (destination-out) can clear ink without touching the base image.
    const layer = document.createElement('canvas'), lctx = layer.getContext('2d');
    // Ink keeps full-image coordinates; a crop only moves the visible window over it, so undo restores everything.
    function view() {
      for (let i = list.length - 1; i >= 0; i--) if (list[i].t === 'crop') return norm(list[i].a, list[i].b);
      return { x: 0, y: 0, w: base ? base.width : canvas.width, h: base ? base.height : canvas.height };
    }
    function resize() { const v = view(); if (canvas.width !== v.w || canvas.height !== v.h) { canvas.width = v.w; canvas.height = v.h; } }
    function render() {
      raf = 0; const v = view(), fw = base ? base.width : canvas.width, fh = base ? base.height : canvas.height;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      if (base) ctx.drawImage(base, -v.x, -v.y);
      if (layer.width !== fw || layer.height !== fh) { layer.width = fw; layer.height = fh; }
      lctx.clearRect(0, 0, layer.width, layer.height);
      let step = 0;
      for (const o of cur ? list.concat([cur]) : list) draw(o, lctx, o.t === 'step' ? ++step : 0);
      ctx.drawImage(layer, -v.x, -v.y);
      if (cur && cur.t === 'crop') { // preview: shade what will be cut away
        const r = norm(cur.a, cur.b);
        ctx.beginPath(); ctx.rect(0, 0, canvas.width, canvas.height); ctx.rect(r.x - v.x, r.y - v.y, r.w, r.h);
        ctx.fillStyle = 'rgba(0,0,0,.5)'; ctx.fill('evenodd');
      }
    }
    function schedule() { if (!raf) raf = requestAnimationFrame(render); }

    /* ---- history ---- */
    function commit(next) {
      hist = hist.slice(0, hi + 1); hist.push(next); if (hist.length > 101) hist.shift();
      hi = hist.length - 1; list = hist[hi]; resize(); schedule(); onChange();
    }
    function go(i) { if (i < 0 || i >= hist.length || i === hi) return; hi = i; list = hist[hi]; resize(); schedule(); onChange(); }

    /* ---- input (canvas coords) ---- */
    function shape(x, y) {
      const a = cur.a; let bx = x, by = y;
      if (p.shift && (cur.t === 'rect' || cur.t === 'ellipse')) { const m = Math.max(Math.abs(x - a[0]), Math.abs(y - a[1])); bx = a[0] + Math.sign(x - a[0] || 1) * m; by = a[1] + Math.sign(y - a[1] || 1) * m; }
      else if (p.shift && (cur.t === 'line' || cur.t === 'arrow')) { const d = Math.hypot(x - a[0], y - a[1]), an = Math.round(Math.atan2(y - a[1], x - a[0]) / 0.7854) * 0.7854; bx = a[0] + d * Math.cos(an); by = a[1] + d * Math.sin(an); }
      cur.b = [bx, by];
    }
    p.pointerDown = function (x, y) {
      if (p.tool === 'text') return;
      const v = view(); x += v.x; y += v.y;
      const eraser = p.tool === 'eraser';
      const base0 = { t: eraser ? 'erase' : p.tool, c: p.color, w: eraser || p.tool === 'highlight' ? p.width * 3 : p.width };
      cur = (p.tool === 'pen' || p.tool === 'highlight' || eraser) ? { ...base0, pts: [x, y] } : { ...base0, a: [x, y], b: [x, y] };
      schedule();
    };
    p.pointerMove = function (x, y) {
      if (!cur) return;
      const v = view(); x += v.x; y += v.y;
      if (cur.pts) { const q = cur.pts; if (Math.hypot(x - q[q.length - 2], y - q[q.length - 1]) >= 1) q.push(x, y); } else shape(x, y);
      schedule();
    };
    p.pointerUp = function () {
      if (!cur) return;
      const o = cur; cur = null;
      if (o.t === 'crop') { // clamp to what is visible, whole pixels
        const v = view(), r = norm(o.a, o.b);
        const x = Math.max(v.x, Math.round(r.x)), y = Math.max(v.y, Math.round(r.y));
        const x2 = Math.min(v.x + v.w, Math.round(r.x + r.w)), y2 = Math.min(v.y + v.h, Math.round(r.y + r.h));
        if (x2 - x < 8 || y2 - y < 8) return schedule();
        return commit(list.concat([{ t: 'crop', a: [x, y], b: [x2, y2] }]));
      }
      if (!o.pts && o.t !== 'step' && Math.hypot(o.b[0] - o.a[0], o.b[1] - o.a[1]) < 2) return schedule();
      commit(list.concat([o]));
    };
    p.addText = function (x, y, str) { str = String(str).replace(/\s+$/, ''); if (!str.trim()) return; const v = view(); x += v.x; y += v.y; commit(list.concat([{ t: 'text', c: p.color, w: p.width, x, y, s: str }])); };
    p.undo = () => go(hi - 1);
    p.redo = () => go(hi + 1);
    p.clear = () => { if (list.length) commit([]); };
    p.canUndo = () => hi > 0;
    p.canRedo = () => hi < hist.length - 1;
    p.count = () => list.length;
    p.flush = () => { if (raf) { cancelAnimationFrame(raf); render(); } }; // before reading the canvas directly
    p.textSize = () => textSize({ w: p.width });
    p.toBlob = (type, q) => { if (raf) { cancelAnimationFrame(raf); render(); } return new Promise((res) => canvas.toBlob(res, type || 'image/png', q)); };

    render();
    return p;
  }
  g.Paint = { create, TOOLS };
})(window);
