import { PERSPECTIVE, SH, SW } from "./palette";

/** cubic-bezier(x1,y1,x2,y2) evaluated by Newton + bisection fallback. */
export const bezier = (x1: number, y1: number, x2: number, y2: number) => (x: number) => {
  if (x <= 0) return 0;
  if (x >= 1) return 1;
  const cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx;
  const cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by;
  const sx = (t: number) => ((ax * t + bx) * t + cx) * t;
  const sy = (t: number) => ((ay * t + by) * t + cy) * t;
  const dx = (t: number) => (3 * ax * t + 2 * bx) * t + cx;
  let t = x;
  for (let i = 0; i < 8; i++) {
    const e = sx(t) - x;
    if (Math.abs(e) < 1e-6) return sy(t);
    const d = dx(t);
    if (Math.abs(d) < 1e-6) break;
    t -= e / d;
  }
  let lo = 0, hi = 1;
  t = x;
  for (let i = 0; i < 24; i++) {
    const e = sx(t) - x;
    if (Math.abs(e) < 1e-6) break;
    if (e > 0) hi = t; else lo = t;
    t = (lo + hi) / 2;
  }
  return sy(t);
};

export const E = {
  expoSoft: bezier(0.16, 1, 0.3, 1),
  expoOut: bezier(0.19, 1, 0.22, 1),
  quintOut: bezier(0.22, 1, 0.36, 1),
  quintInOut: bezier(0.83, 0, 0.17, 1),
  sineInOut: bezier(0.37, 0, 0.63, 1),
  linear: (t: number) => t,
};

export const clamp01 = (x: number) => Math.min(1, Math.max(0, x));
export const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
/** 0..1 progress between frames a and b, eased. */
export const prog = (f: number, a: number, b: number, e: (t: number) => number = E.expoSoft) =>
  e(clamp01((f - a) / (b - a)));

export type CamKey = {
  f: number;
  rx: number; // deg
  ry: number; // deg
  s: number; // scale
  /** focus point on the slab (0..1) that should land at screen offset (ox, oy) from centre */
  u: number; v: number; ox?: number; oy?: number;
  /** ease used from this key to the next */
  ease?: (t: number) => number;
};

export type Pose = { rx: number; ry: number; s: number; u: number; v: number; ox: number; oy: number };

export const poseAt = (keys: CamKey[], f: number): Pose => {
  const mk = (k: CamKey): Pose => ({ rx: k.rx, ry: k.ry, s: k.s, u: k.u, v: k.v, ox: k.ox ?? 0, oy: k.oy ?? 0 });
  if (f <= keys[0].f) return mk(keys[0]);
  for (let i = 0; i < keys.length - 1; i++) {
    const a = keys[i], b = keys[i + 1];
    if (f <= b.f) {
      const t = (a.ease ?? E.quintOut)(clamp01((f - a.f) / (b.f - a.f)));
      const pa = mk(a), pb = mk(b);
      return {
        rx: lerp(pa.rx, pb.rx, t), ry: lerp(pa.ry, pb.ry, t), s: lerp(pa.s, pb.s, t),
        u: lerp(pa.u, pb.u, t), v: lerp(pa.v, pb.v, t), ox: lerp(pa.ox, pb.ox, t), oy: lerp(pa.oy, pb.oy, t),
      };
    }
  }
  return mk(keys[keys.length - 1]);
};

const rad = (d: number) => (d * Math.PI) / 180;

/** Screen position (px from centre) of slab point (u,v) under the pose with zero translation. */
const project = (p: Pose, u: number, v: number, tx: number, ty: number) => {
  const x0 = (u - 0.5) * SW * p.s, y0 = (v - 0.5) * SH * p.s;
  // rotateY then rotateX (CSS order: rotateX(rotateY(scale(p))))
  const cy = Math.cos(rad(p.ry)), sy = Math.sin(rad(p.ry));
  const x1 = x0 * cy, z1 = -x0 * sy;
  const cx = Math.cos(rad(p.rx)), sx = Math.sin(rad(p.rx));
  const y2 = y0 * cx - z1 * sx, z2 = y0 * sx + z1 * cx;
  const k = PERSPECTIVE / (PERSPECTIVE - z2);
  return { x: (x1 + tx) * k, y: (y2 + ty) * k, x1, y2, z2, k };
};

/** translate (px) such that slab point (u,v) lands on screen offset (ox,oy). */
export const translateFor = (p: Pose) => {
  const q = project(p, p.u, p.v, 0, 0);
  return { tx: p.ox / q.k - q.x1, ty: p.oy / q.k - q.y2 };
};

/** Where a slab point ends up on screen (px from the centre) for a pose. */
export const slabToScreen = (p: Pose, u: number, v: number) => {
  const { tx, ty } = translateFor(p);
  const q = project(p, u, v, tx, ty);
  return { x: q.x, y: q.y, k: q.k };
};
