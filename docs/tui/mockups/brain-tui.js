/* Big Brain TUI v2b — shared terminal-cell canvas engine (136 x 42 grid on 1440x870) */
(function (global) {
'use strict';
const FONT = '"JetBrainsMono Nerd Font Mono","JetBrainsMono Nerd Font","JetBrains Mono",Menlo,monospace';
const BG = [11, 10, 16];
const hex = h => { h = h.replace('#', ''); return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)]; };
const mix = (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
const css = c => 'rgb(' + (c[0] | 0) + ',' + (c[1] | 0) + ',' + (c[2] | 0) + ')';
const clamp = (x, a, b) => Math.max(a === undefined ? 0 : a, Math.min(b === undefined ? 1 : b, x));
const sstep = (a, b, x) => { x = clamp((x - a) / (b - a)); return x * x * (3 - 2 * x); };
const dim = (c, a) => mix(BG, c, a);
const lum = c => c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;

const COL = {
  orange: hex('E07A5F'), orangeHi: hex('F4A382'), orangeCre: hex('4A241C'),
  blue: hex('6CB4EE'), blueHi: hex('9CD4FF'), blueCre: hex('1A334B'),
  iris: hex('B4A0E5'), wordO: hex('F09372'), wordB: hex('7EC4FA'),
  text: hex('E6DEEA'), muted: hex('5C566E'), faint: hex('4D475C'), key: hex('7A7490'),
  border: hex('2B2738'), fill: hex('12101A'), card: hex('161422')
};

/* ---------- hash (particles + dendrite jitter + subtle organic asymmetry) ---------- */
function h2(x, y, s) { const n = Math.sin(x * 127.1 + y * 311.7 + s * 74.7) * 43758.5453; return n - Math.floor(n); }

/* ---------- Grid ---------- */
const BRAILLE_BIT = [[1, 2, 4, 64], [8, 16, 32, 128]];
const RECTS = { '▀': [0, 0, 1, 0.5], '▄': [0, 0.5, 1, 0.5], '█': [0, 0, 1, 1], '▌': [0, 0, 0.5, 1], '▐': [0.5, 0, 0.5, 1], '▎': [0, 0, 0.25, 1], '▍': [0, 0, 0.375, 1], '▏': [0, 0, 0.125, 1] };

class Grid {
  constructor(canvas, cols, rows, W, H) {
    this.cols = cols; this.rows = rows; this.W = W; this.H = H;
    const dpr = Math.max(1, global.devicePixelRatio || 1);
    canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr);
    canvas.style.width = W + 'px'; canvas.style.height = H + 'px';
    this.ctx = canvas.getContext('2d');
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.cw = W / cols; this.chh = H / rows; this.fs = 17;
    const n = cols * rows;
    this.bg = new Float32Array(n * 3); this.ch = new Array(n); this.fg = new Array(n);
    this.at = new Uint8Array(n); this.bm = new Uint8Array(n); this.dcol = new Array(n);
    this.noP = new Uint8Array(n);
    this.overlay = null;
    this.clear();
  }
  clear() {
    const n = this.cols * this.rows;
    for (let i = 0; i < n; i++) { this.bg[i * 3] = BG[0]; this.bg[i * 3 + 1] = BG[1]; this.bg[i * 3 + 2] = BG[2]; }
    this.ch.fill(''); this.fg.fill(null); this.at.fill(0); this.bm.fill(0); this.dcol.fill(null); this.noP.fill(0);
  }
  inb(c, r) { return c >= 0 && r >= 0 && c < this.cols && r < this.rows; }
  tint(c, r, col, a) {
    c = Math.floor(c); r = Math.floor(r);
    if (!this.inb(c, r)) return; const i = (r * this.cols + c) * 3;
    for (let k = 0; k < 3; k++) this.bg[i + k] += (col[k] - this.bg[i + k]) * a;
  }
  setBg(c, r, col) { if (!this.inb(c, r)) return; const i = (r * this.cols + c) * 3; this.bg[i] = col[0]; this.bg[i + 1] = col[1]; this.bg[i + 2] = col[2]; }
  bgAt(c, r) { const i = (r * this.cols + c) * 3; return [this.bg[i], this.bg[i + 1], this.bg[i + 2]]; }
  isEmpty(c, r) { if (!this.inb(c, r)) return false; const i = r * this.cols + c; return !this.ch[i] || this.ch[i] === ' '; }
  put(c, r, ch, fg, o) {
    if (!this.inb(c, r)) return; const i = r * this.cols + c; o = o || {};
    this.ch[i] = ch; this.fg[i] = fg; this.bm[i] = 0; this.dcol[i] = null;
    this.at[i] = (o.bold ? 1 : 0) | (o.italic ? 2 : 0);
    if (o.bg) this.setBg(c, r, o.bg);
  }
  text(c, r, s, fg, o) {
    const a = Array.from(s), n = a.length;
    for (let i = 0; i < n; i++) { if (a[i] === ' ' && !(o && o.bg)) continue; this.put(c + i, r, a[i], typeof fg === 'function' ? fg(i, n) : fg, o); }
    return c + n;
  }
  textR(cEnd, r, s, fg, o) { return this.text(cEnd - Array.from(s).length + 1, r, s, fg, o); }
  textC(cc, r, s, fg, o) { return this.text(cc - Math.floor(Array.from(s).length / 2), r, s, fg, o); }
  glow(cx, cy, rx, ry, col, a) {
    for (let r = Math.max(0, Math.floor(cy - ry)); r <= Math.min(this.rows - 1, Math.ceil(cy + ry)); r++)
      for (let c = Math.max(0, Math.floor(cx - rx)); c <= Math.min(this.cols - 1, Math.ceil(cx + rx)); c++) {
        const dx = (c + 0.5 - cx) / rx, dy = (r + 0.5 - cy) / ry, d = Math.sqrt(dx * dx + dy * dy);
        if (d >= 1) continue; const f = (1 - d) * (1 - d);
        this.tint(c, r, col, a * f);
      }
  }
  /* braille sub-pixel dot (2x4 per cell). force=true also draws over block cells */
  dot(X, Y, col, force) {
    X = Math.floor(X); Y = Math.floor(Y);
    if (X < 0 || Y < 0) return; const c = X >> 1, r = Y >> 2;
    if (!this.inb(c, r)) return; const i = r * this.cols + c;
    const ch = this.ch[i];
    if (ch && ch !== ' ' && !(force && RECTS[ch])) return;
    this.bm[i] |= BRAILLE_BIT[X & 1][Y & 3];
    if (!this.dcol[i] || lum(col) >= lum(this.dcol[i])) this.dcol[i] = col;
  }
  box(c, r, w, h, o) {
    o = o || {}; const bd = o.border || COL.border, fl = o.fill || COL.fill;
    for (let rr = 0; rr < h; rr++) for (let cc = 0; cc < w; cc++) {
      const edge = rr === 0 || rr === h - 1 || cc === 0 || cc === w - 1;
      this.setBg(c + cc, r + rr, fl);
      if (!edge) continue;
      const t = cc / (w - 1), side = rr === 0 ? 'top' : rr === h - 1 ? 'bot' : 'mid';
      let ch = '│';
      if (rr === 0) ch = cc === 0 ? '╭' : cc === w - 1 ? '╮' : '─';
      else if (rr === h - 1) ch = cc === 0 ? '╰' : cc === w - 1 ? '╯' : '─';
      this.put(c + cc, r + rr, ch, typeof bd === 'function' ? bd(t, side) : bd);
    }
  }
  render() {
    const ctx = this.ctx, cw = this.cw, chh = this.chh, cols = this.cols;
    ctx.fillStyle = css(BG); ctx.fillRect(0, 0, this.W, this.H);
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    let lastFont = '';
    for (let r = 0; r < this.rows; r++) {
      const y0 = Math.round(r * chh), y1 = Math.round((r + 1) * chh), hh = y1 - y0;
      for (let c = 0; c < cols; c++) {
        const i = r * cols + c, x0 = Math.round(c * cw), x1 = Math.round((c + 1) * cw), ww = x1 - x0;
        ctx.fillStyle = 'rgb(' + (this.bg[i * 3] | 0) + ',' + (this.bg[i * 3 + 1] | 0) + ',' + (this.bg[i * 3 + 2] | 0) + ')';
        ctx.fillRect(x0, y0, ww, hh);
        const ch = this.ch[i], fg = this.fg[i];
        if (ch && ch !== ' ' && fg) {
          ctx.fillStyle = css(fg);
          const R = RECTS[ch];
          if (R) {
            const ya = Math.round(y0 + hh * R[1]), yb = Math.round(y0 + hh * (R[1] + R[3]));
            ctx.fillRect(x0 + Math.round(ww * R[0]), ya, Math.round(ww * R[2]), yb - ya);
          } else {
            const f = ((this.at[i] & 1) ? '700 ' : '400 ') + ((this.at[i] & 2) ? 'italic ' : '') + this.fs + 'px ' + FONT;
            if (f !== lastFont) { ctx.font = f; lastFont = f; }
            ctx.fillText(ch, x0 + ww / 2, y0 + hh / 2 + 1);
          }
        }
        if (this.bm[i] && this.dcol[i]) {
          ctx.fillStyle = css(this.dcol[i]);
          const rad = Math.max(1.1, Math.min(cw, chh) * 0.125);
          for (let dx = 0; dx < 2; dx++) for (let dy = 0; dy < 4; dy++) {
            if (!(this.bm[i] & BRAILLE_BIT[dx][dy])) continue;
            ctx.beginPath(); ctx.arc(x0 + ww * (dx ? 0.74 : 0.26), y0 + hh * (0.125 + 0.25 * dy), rad, 0, 6.2832); ctx.fill();
          }
        }
      }
    }
    if (this.overlay) { ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic'; this.overlay(ctx, this); }
  }
}

/* =====================================================================
   Anatomical Braille brain  (unified silhouette + explicit Bezier gyri)
   Sub-pixel grid = (2*w) x (4*rows). Brain geometry lives in normalised
   coords: u = dx / (0.525*H)  (-1..1 across), v = y / H (0..1 down).
   ===================================================================== */
function buildBrain(w, rows, o) {
  o = o || {};
  const compact = !!o.compact, W = w * 2, H = rows * 4, n = W * H, cx = W / 2, half = 0.525 * H;
  const cer = new Uint8Array(n), stm = new Uint8Array(n), cbl = new Uint8Array(n);
  const typ = new Uint8Array(n), ln = new Uint8Array(n), ol = new Uint8Array(n);
  const dd = new Float32Array(n), dxp = new Float32Array(n);

  /* 1. Unified anatomical silhouette:
        - Plump scalloped cerebral hemispheres (~1.22x wider than tall)
        - Crisp narrow vertical midline fissure with small V-notch at crown
        - Snug cerebellum lobes tucked flush under the inferior temporal bases
        - Rounded pons at central inferior junction tapering into medulla */
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
    const i = y * W + x, dx = x + 0.5 - cx, au = Math.abs(dx) / half, v = (y + 0.5) / H;
    dxp[i] = dx;

    // Cerebrum: v in [0.03, 0.73], max half-width ~0.95 (width ~1.22x cerebrum height)
    const fissureW = compact ? 0.7 : (0.9 + 1.8 * sstep(0.10, 0.03, v));
    if (Math.abs(dx) >= fissureW && v >= 0.03 && v <= 0.73) {
      let hw;
      if (v <= 0.42) {
        const s = (0.42 - v) / 0.39;
        hw = Math.sqrt(Math.max(0, 1 - Math.pow(s, 2.05))) * (0.91 + 0.06 * sstep(0.06, 0.36, v));
      } else {
        const s = (v - 0.42) / 0.31;
        hw = s < 1 ? Math.sqrt(Math.max(0, 1 - Math.pow(s, 2.25))) * 0.97 : 0;
      }
      // Gentle organic gyral crown scallops along outer contour
      const ang = Math.atan2(v - 0.40, au + 0.01);
      const scallop = compact ? 0 : (0.018 * Math.sin(ang * 10.0) + 0.010 * Math.sin(ang * 17.0 + 1.2));
      hw = hw * 0.96 + scallop * sstep(0.15, 0.45, au);
      // Temporal base curves gently inward toward central junction
      const vb = 0.54 + 0.19 * sstep(0.05, 0.72, au);
      if (au < hw && v < vb) cer[i] = 1;
    }

    // Cerebellum: tucked snugly flush under the inferior temporal bases (zero gap)
    if (!cer[i] && v >= 0.56 && v <= 0.87) {
      for (let s = -1; s <= 1; s += 2) {
        const u = dx / half;
        const a = (u - s * 0.41) / 0.38, b = (v - 0.725) / 0.125;
        if (a * a + b * b < 1 && Math.abs(dx) >= (compact ? 0.8 : 1.2)) cbl[i] = 1;
      }
    }

    // Brainstem: rounded pons at central inferior junction + tapering medulla
    if (!cer[i] && v >= 0.53 && v <= 0.99) {
      const pons = Math.exp(-Math.pow((v - 0.70) / 0.095, 2));
      const medullaTaper = 1 - 0.42 * sstep(0.76, 0.99, v);
      const hs = ((compact ? 0.14 : 0.115) + (compact ? 0.06 : 0.085) * pons) * medullaTaper;
      if (au < hs) stm[i] = 1;
    }
  }

  // Cerebrum > Brainstem > Cerebellum priority (snug flush contact, zero floating gap)
  for (let i = 0; i < n; i++) typ[i] = cer[i] ? 1 : stm[i] ? 3 : cbl[i] ? 2 : 0;

  /* 2. Chamfer distance-to-edge, per tissue type */
  for (let i = 0; i < n; i++) dd[i] = typ[i] ? 1e9 : 0;
  const nb = (i, x, y, ox, oy) => {
    const xx = x + ox, yy = y + oy;
    if (xx < 0 || yy < 0 || xx >= W || yy >= H) return 0;
    const j = yy * W + xx;
    return typ[j] === typ[i] ? dd[j] : 0;
  };
  const R2 = 1.4142;
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
    const i = y * W + x; if (!typ[i]) continue;
    dd[i] = Math.min(dd[i], nb(i, x, y, -1, -1) + R2, nb(i, x, y, 0, -1) + 1, nb(i, x, y, 1, -1) + R2, nb(i, x, y, -1, 0) + 1);
  }
  for (let y = H - 1; y >= 0; y--) for (let x = W - 1; x >= 0; x--) {
    const i = y * W + x; if (!typ[i]) continue;
    dd[i] = Math.min(dd[i], nb(i, x, y, 1, 1) + R2, nb(i, x, y, 0, 1) + 1, nb(i, x, y, -1, 1) + R2, nb(i, x, y, 1, 0) + 1);
  }
  const dm = [1, 1, 1, 1];
  for (let i = 0; i < n; i++) if (typ[i] && dd[i] > dm[typ[i]]) dm[typ[i]] = dd[i];

  /* 3. Crisp outlines (including anatomical boundary between cerebrum, cerebellum & pons) */
  for (let i = 0; i < n; i++) if (typ[i] && dd[i] < 1.08) ol[i] = 1;

  /* 4. Explicit anatomical cubic Bezier gyri/sulci curves (no concentric rings!) */
  const rasterCurve = (pts, tissueType, minD) => {
    let len = 0;
    for (let k = 0; k < 3; k++) len += Math.hypot((pts[k + 1][0] - pts[k][0]) * half, (pts[k + 1][1] - pts[k][1]) * H);
    const steps = Math.max(12, Math.ceil(len * 2.2));
    for (let s = 0; s <= steps; s++) {
      const t = s / steps, u = 1 - t;
      const a = u * u * u, b = 3 * u * u * t, c = 3 * u * t * t, d = t * t * t;
      const nu = a * pts[0][0] + b * pts[1][0] + c * pts[2][0] + d * pts[3][0];
      const nv = a * pts[0][1] + b * pts[1][1] + c * pts[2][1] + d * pts[3][1];
      const px = Math.round(cx + nu * half - 0.5), py = Math.round(nv * H - 0.5);
      if (px >= 0 && px < W && py >= 0 && py < H) {
        const idx = py * W + px;
        if (typ[idx] === tissueType && dd[idx] > minD) ln[idx] = 1;
      }
    }
  };

  if (compact) {
    // Compact mini-brain (#3 header): 3 crisp S-curved Braille folds per lobe
    const miniGyri = [
      [[0.12, 0.16], [0.34, 0.12], [0.46, 0.28], [0.68, 0.24]],
      [[0.14, 0.34], [0.38, 0.29], [0.52, 0.44], [0.78, 0.38]],
      [[0.22, 0.52], [0.44, 0.48], [0.58, 0.60], [0.76, 0.56]]
    ];
    for (let side = -1; side <= 1; side += 2) {
      miniGyri.forEach(c => rasterCurve(c.map(p => [side * p[0], p[1]]), 1, 0.9));
    }
  } else {
    // Full anatomical cerebral gyri/sulci (15 curves per hemisphere, mirrored with subtle organic asymmetry)
    const gyri = [
      // Superior frontal gyri: S-hooks curling outward from upper midline toward crown
      [[0.08, 0.11], [0.22, 0.08], [0.32, 0.18], [0.48, 0.13]],
      [[0.09, 0.20], [0.26, 0.16], [0.38, 0.27], [0.58, 0.21]],
      [[0.11, 0.29], [0.28, 0.25], [0.42, 0.36], [0.64, 0.30]],
      // Middle frontal & central sulci: winding diagonal-to-horizontal S-curves
      [[0.12, 0.39], [0.30, 0.34], [0.46, 0.44], [0.72, 0.37]],
      [[0.24, 0.22], [0.36, 0.30], [0.52, 0.26], [0.74, 0.33]],
      [[0.38, 0.14], [0.54, 0.15], [0.66, 0.25], [0.80, 0.27]],
      [[0.16, 0.48], [0.35, 0.43], [0.54, 0.51], [0.82, 0.44]],
      // Lateral (Sylvian) fissure & temporal gyri: sweeping inward + meandering lower folds
      [[0.88, 0.46], [0.70, 0.47], [0.54, 0.41], [0.38, 0.47]],
      [[0.24, 0.54], [0.42, 0.51], [0.58, 0.59], [0.84, 0.54]],
      [[0.36, 0.61], [0.52, 0.57], [0.68, 0.65], [0.84, 0.61]],
      [[0.46, 0.67], [0.60, 0.64], [0.72, 0.69], [0.80, 0.66]],
      // Secondary Y-branches / sulcus forks
      [[0.30, 0.18], [0.34, 0.23], [0.40, 0.23], [0.45, 0.27]],
      [[0.48, 0.35], [0.54, 0.38], [0.60, 0.36], [0.66, 0.40]],
      [[0.58, 0.47], [0.63, 0.52], [0.70, 0.51], [0.76, 0.55]],
      [[0.62, 0.24], [0.68, 0.28], [0.73, 0.26], [0.79, 0.31]]
    ];
    for (let side = -1; side <= 1; side += 2) {
      gyri.forEach((curve, idx) => {
        const j = side > 0 ? (h2(idx, 1, 7) - 0.5) * 0.022 : 0;
        rasterCurve(curve.map((p, k) => [side * (p[0] + (k === 1 || k === 2 ? j : 0)), p[1] + (k === 1 || k === 2 ? j * 0.7 : 0)]), 1, 1.3);
      });
    }

    // Cerebellum folia: 5 closely-spaced parallel horizontal arcs hugging tucked contour
    for (let side = -1; side <= 1; side += 2) {
      for (let f = 0; f < 5; f++) {
        const v0 = 0.64 + f * 0.044;
        rasterCurve([
          [side * 0.18, v0 - 0.01],
          [side * 0.34, v0 + 0.015],
          [side * 0.54, v0 + 0.015],
          [side * 0.70, v0 - 0.015]
        ], 2, 1.1);
      }
    }

    // Brainstem: 2 faint horizontal pontine curves + 2 faint vertical medulla fiber lines
    rasterCurve([[-0.12, 0.67], [-0.04, 0.685], [0.04, 0.685], [0.12, 0.67]], 3, 1.0);
    rasterCurve([[-0.13, 0.72], [-0.04, 0.735], [0.04, 0.735], [0.13, 0.72]], 3, 1.0);
    rasterCurve([[-0.045, 0.76], [-0.04, 0.83], [-0.035, 0.90], [-0.03, 0.96]], 3, 1.0);
    rasterCurve([[0.045, 0.76], [0.04, 0.83], [0.035, 0.90], [0.03, 0.96]], 3, 1.0);
  }

  /* 5. Per-cell statistics for the soft shaded cell fill */
  const cN = w * rows, cTyp = new Uint8Array(cN), cCov = new Float32Array(cN), cDn = new Float32Array(cN), cAu = new Float32Array(cN), cXs = new Float32Array(cN), cV = new Float32Array(cN);
  for (let r = 0; r < rows; r++) for (let c = 0; c < w; c++) {
    const k = r * w + c, cnt = [0, 0, 0, 0], sd = [0, 0, 0, 0];
    let au = 0, xs = 0, tot = 0;
    for (let yy = 0; yy < 4; yy++) for (let xx = 0; xx < 2; xx++) {
      const i = (r * 4 + yy) * W + c * 2 + xx, t = typ[i]; if (!t) continue;
      cnt[t]++; sd[t] += dd[i] / dm[t]; au += Math.abs(dxp[i]) / half; xs += dxp[i] / half; tot++;
    }
    if (!tot) continue;
    let bt = 1; for (let t = 2; t <= 3; t++) if (cnt[t] > cnt[bt]) bt = t;
    cTyp[k] = bt; cCov[k] = tot / 8; cDn[k] = sd[bt] / cnt[bt]; cAu[k] = au / tot; cXs[k] = xs / tot; cV[k] = (r * 4 + 2) / H;
  }
  return { w: w, rows: rows, W: W, H: H, half: half, typ: typ, ln: ln, ol: ol, dxp: dxp, cTyp: cTyp, cCov: cCov, cDn: cDn, cAu: cAu, cXs: cXs, cV: cV, compact: compact };
}

const PLUM = [25, 20, 33], PLUM2 = [32, 26, 42], FISS = [7, 6, 11];
const CL = { core: COL.orange, hi: COL.orangeHi }, CR = { core: COL.blue, hi: COL.blueHi };

function cellColor(C, e, lam, au, wv, z) {
  const tintD = mix(PLUM2, C.core, 0.4);
  let col = mix(PLUM, tintD, clamp(e * lam * 1.05));
  col = mix(col, FISS, (1 - sstep(0, 0.2, au)) * 0.65);
  if (wv > 0) col = mix(col, mix(PLUM, C.hi, 0.5), clamp(wv * 0.55 * z));
  return col;
}

/* eL/eR = per-hemisphere energy; pulse = strength of the luminous wave radiating along the folds;
   opt.dim(X,Y) -> 0..1 multiplier (absolute sub-pixel coords) used for the idle title halo */
function paintBrain(g, m, c0, r0, eL, eR, time, pulse, opt) {
  opt = opt || {}; pulse = pulse || 0;
  const w = m.w, W = m.W, dimF = opt.dim, half = m.half;
  const wave = (au) => pulse > 0 ? pulse * Math.pow(Math.max(0, Math.sin(au * 7.0 - time * 2.6)), 2.2) : 0;
  /* A. soft shaded cell fill */
  for (let r = 0; r < m.rows; r++) for (let c = 0; c < w; c++) {
    const k = r * w + c, t = m.cTyp[k]; if (!t) continue;
    const cov = m.cCov[k], dn = clamp(m.cDn[k]), au = m.cAu[k], v = m.cV[k], xs = m.cXs[k];
    const zz = Math.sqrt(Math.max(0, 1 - (1 - dn) * (1 - dn)));
    let lam = clamp(0.3 + 0.7 * zz - 0.4 * (v - 0.35));
    if (t === 2) lam *= 0.8;
    const wv = wave(au);
    let col;
    if (t === 3) {
      const a = cellColor(CL, eL, lam, 1, wv, zz), b = cellColor(CR, eR, lam, 1, wv, zz);
      col = mix(a, b, sstep(-0.12, 0.12, xs));
    } else {
      const left = xs < 0;
      col = cellColor(left ? CL : CR, left ? eL : eR, lam, au, wv, zz);
    }
    let a = Math.sqrt(cov) * (0.35 + 0.65 * sstep(0, 0.22, dn));
    if (dimF) a *= 0.45 + 0.55 * dimF((c0 + c + 0.5) * 2, (r0 + r + 0.5) * 4);
    const cc = c0 + c, rr = r0 + r;
    g.setBg(cc, rr, mix(BG, col, a));
    if (g.inb(cc, rr)) g.noP[rr * g.cols + cc] = 1;
  }
  /* B. crisp Braille outlines, fold lines, folia and tracts */
  for (let y = 0; y < m.H; y++) for (let x = 0; x < W; x++) {
    const i = y * W + x, t = m.typ[i]; if (!t || !(m.ol[i] || m.ln[i])) continue;
    const dx = m.dxp[i], au = Math.abs(dx) / half;
    const e = dx < 0 ? eL : eR;
    const blend = t === 3 ? sstep(-0.12, 0.12, dx / half) : (dx < 0 ? 0 : 1);
    const base = mix(mix(CL.core, CL.hi, 0.25), mix(CR.core, CR.hi, 0.25), blend);
    const wv = wave(au);
    let a = m.ol[i] ? 0.62 + 0.3 * e : 0.42 + 0.4 * e;
    if (t === 2) a *= 0.88;
    let col = base;
    if (wv > 0) { col = mix(col, mix(mix(CL.hi, CR.hi, blend), [255, 255, 255], 0.3), clamp(wv * 0.9)); a = Math.min(1, a + wv * 0.45); }
    const ax = c0 * 2 + x, ay = r0 * 4 + y;
    if (dimF) a *= dimF(ax, ay);
    g.dot(ax, ay, mix(BG, col, clamp(a)), false);
  }
}

/* ---------- Braille curves ---------- */
function bz(P, t) {
  const u = 1 - t, a = u * u * u, b = 3 * u * u * t, c = 3 * u * t * t, d = t * t * t;
  return [a * P[0][0] + b * P[1][0] + c * P[2][0] + d * P[3][0], a * P[0][1] + b * P[1][1] + c * P[2][1] + d * P[3][1]];
}
function trace(g, P, colorFn, a0, a1, o) {
  o = o || {}; let len = 0;
  for (let k = 0; k < 3; k++) len += Math.hypot((P[k + 1][0] - P[k][0]) * 2, (P[k + 1][1] - P[k][1]) * 4);
  const n = Math.ceil(len * 1.3);
  for (let i = 0; i <= n; i++) {
    const t = i / n, p = bz(P, t);
    let a = a0 + (a1 - a0) * t, col = colorFn(t);
    if (o.pulse) {
      const d = Math.abs(t - o.pulse.pos), wd = o.pulse.width || 0.08;
      if (d < wd) { const k = 1 - d / wd; a = Math.min(1, a + k * 0.85); col = mix(col, [255, 255, 255], k * 0.55); }
    }
    g.dot(p[0] * 2, p[1] * 4, mix(BG, col, clamp(a)), o.force);
  }
}
function axon(g, P, col, o) {
  o = o || {}; const cf = o.colorFn || (() => col), seed = o.seed || 1;
  trace(g, P, cf, 0.95, 0.5, { pulse: o.pulse });
  [0.22, 0.4, 0.58, 0.75].forEach((tt, j) => {
    const B = bz(P, tt), B2 = bz(P, tt + 0.02), sg = ((j + seed) % 2 ? 1 : -1);
    const E = [B[0] + sg * (3.5 + 3 * h2(j, seed, 1)), B[1] + 2.2 + 1.8 * h2(j, seed, 2)];
    const Q = [B, [B[0] + sg * 0.5 + (B2[0] - B[0]) * 8, B[1] + 1.2], [E[0] - sg * 2.2, E[1] - 1.3], E];
    trace(g, Q, cf, 0.5, 0.12);
    const M = bz(Q, 0.6), E2 = [M[0] + sg * (2 + 2 * h2(j, seed, 5)), M[1] + 1.4 + h2(j, seed, 6)];
    trace(g, [M, [M[0] + sg * 0.5, M[1] + 0.6], [E2[0] - sg, E2[1] - 0.6], E2], cf, 0.35, 0.08);
  });
}
function particles(g, time, n, seed, y0, y1, o) {
  o = o || {};
  for (let i = 0; i < n; i++) {
    const bx = h2(i, seed, 1) * g.cols, sp = 0.15 + h2(i, seed, 2) * 0.35, span = y1 - y0;
    const y = y0 + ((h2(i, seed, 3) * span - time * sp) % span + span) % span;
    const x = bx + Math.sin(time * 0.4 + i) * 1.2;
    const cc = Math.floor(x), rr = Math.floor(y);
    if (g.inb(cc, rr) && g.noP[rr * g.cols + cc]) continue;
    const tw = 0.35 + 0.65 * (0.5 + 0.5 * Math.sin(time * 1.3 + i * 2.1));
    g.dot(x * 2, y * 4, dim(x < g.cols / 2 ? COL.orange : COL.blue, (o.alpha || 0.4) * tw));
  }
}

/* ---------- UI helpers ---------- */
function chatBox(g, c, r, w, placeholder, o) {
  o = o || {};
  g.box(c, r, w, 3, { border: (t, side) => (side === 'top' && o.gleam) ? mix(mix(COL.orange, COL.blue, t), COL.border, 0.35) : COL.border, fill: COL.fill });
  g.put(c + 2, r + 1, '❯', COL.orangeHi, { bold: true });
  const on = Math.sin((o.time || 0) * 5) > -0.3;
  g.glow(c + 4.5, r + 1.5, 3.5, 1.6, COL.orange, on ? 0.12 : 0.04);
  if (on) g.put(c + 4, r + 1, '▎', COL.orangeHi);
  g.text(c + 6, r + 1, placeholder, COL.muted);
}
function footer(g, row, items) {
  const parts = items.map(s => { const sp = s.indexOf(' '); return [s.slice(0, sp), s.slice(sp)]; });
  const sep = '  ·  ';
  const total = parts.reduce((a, p) => a + Array.from(p[0] + p[1]).length, 0) + sep.length * (parts.length - 1);
  let c = Math.floor((136 - total) / 2);
  parts.forEach((p, i) => {
    if (i) c = g.text(c, row, sep, COL.border);
    c = g.text(c, row, p[0], dim(COL.key, 0.85)); c = g.text(c, row, p[1], COL.faint);
  });
}
function wing(g, c, r, lines, col, o) {
  o = o || {}; const al = o.alphas || [1, 0.55, 0.3];
  lines.forEach((s, i) => {
    const fg = dim(col, al[i]), op = { bold: i === 0 && !!o.bold };
    if (o.right) g.text(c, r + i, s, fg, op); else g.textR(c, r + i, s, fg, op);
  });
}
function vignette(g) {
  for (let r = 0; r < g.rows; r++) {
    const f = 0.6 + 0.4 * Math.sin(r / g.rows * Math.PI);
    [[0, 0.13], [1, 0.07], [2, 0.03]].forEach(a => { g.tint(a[0], r, COL.orange, a[1] * f); g.tint(135 - a[0], r, COL.blue, a[1] * f); });
  }
}

/* ---------- boot ---------- */
function boot(draw) {
  const st = document.createElement('style');
  st.textContent = 'html,body{margin:0;padding:0;background:#0B0A10;width:1440px;height:900px;overflow:hidden}' +
    '#bar{height:30px;width:1440px;background:#111018;display:flex;align-items:center;box-sizing:border-box;padding:0 14px;font:12px ' + FONT + ';color:#6b6578;border-bottom:1px solid #17151f;position:relative}' +
    '.dot{width:11px;height:11px;border-radius:50%;margin-right:8px;opacity:.55}' +
    '#tab{position:relative;height:30px;line-height:30px;padding:0 14px;margin-left:16px;color:#cfc6dc;letter-spacing:.2px}' +
    '#tab:after{content:"";position:absolute;left:6px;right:6px;bottom:0;height:2px;border-radius:2px;background:linear-gradient(90deg,#E07A5F,#6CB4EE);opacity:.9}' +
    '#lbl{margin-left:auto;letter-spacing:.2px}canvas{display:block}';
  document.head.appendChild(st);
  document.body.innerHTML = '<div id="bar"><span class="dot" style="background:#8a4b48"></span><span class="dot" style="background:#8a7a45"></span><span class="dot" style="background:#4b7857"></span><span id="tab">bigbrain</span><span id="lbl">herdr · ~/bigbrain</span></div><canvas id="tui"></canvas>';
  const g = new Grid(document.getElementById('tui'), 136, 42, 1440, 870);
  let last = -100;
  function frame(ts) {
    if (ts - last >= 33) { last = ts; g.clear(); g.overlay = null; draw(g, ts / 1000); g.render(); }
    requestAnimationFrame(frame);
  }
  const ready = (document.fonts && document.fonts.ready) ? document.fonts.ready : Promise.resolve();
  ready.then(() => requestAnimationFrame(frame));
  global.__g = g;
}

global.BB = { FONT, BG, COL, hex, mix, css, clamp, sstep, dim, Grid, buildBrain, paintBrain, bz, trace, axon, particles, chatBox, footer, wing, vignette, boot, h2 };
})(window);
