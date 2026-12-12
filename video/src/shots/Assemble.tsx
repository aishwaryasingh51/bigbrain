import React, { useMemo } from "react";
import { random, useCurrentFrame } from "remotion";
import data from "../data/brain-points.json";
import { P, SH, SW } from "../lib/palette";
import { clamp01 } from "../lib/rig";

const ORIGIN = { x: SW / 2, y: SH * 0.485 };
const W0 = Math.sqrt(120), ZETA = 14 / (2 * W0), WD = W0 * Math.sqrt(1 - ZETA * ZETA);
const TAU_B = 0.28;

const spring1 = (d0: number, v0: number, t: number) => {
  const e = Math.exp(-ZETA * W0 * t);
  return e * (d0 * Math.cos(WD * t) + ((v0 + ZETA * W0 * d0) / WD) * Math.sin(WD * t));
};

/** Shot 2: dots burst from the collision and spring onto real lit braille cells sampled from the brain-idle PNG. Plane = slab px. */
export const Assemble: React.FC<{ opacity?: number }> = ({ opacity = 1 }) => {
  const f = useCurrentFrame();
  const dots = useMemo(() => {
    const pts = data.pts as number[][];
    let minD = 1e9, maxD = 0;
    const base = pts.map((p, i) => {
      const tx = (p[0] / data.w) * SW, ty = (p[1] / data.h) * SH;
      const d = Math.hypot(tx - ORIGIN.x, ty - ORIGIN.y);
      minD = Math.min(minD, d); maxD = Math.max(maxD, d);
      const ang = random(`pa${i}`) * Math.PI * 2;
      const v0 = 900 + random(`pv${i}`) * 900; // px/s, plane scale 0.38 so burst stays near the brain
      return { tx, ty, d, ang, v0, i, r: p[2], b: p[4] };
    });
    return base.map((b) => ({ ...b, stagger: ((b.d - minD) / (maxD - minD)) * 30 }));
  }, []);
  if (f < 210 || opacity < 0.01) return null;
  const t = (f - 210) / 60;
  return (
    <svg width={SW} height={SH} style={{ position: "absolute", left: 0, top: 0, overflow: "visible", opacity }}>
      {dots.map((d) => {
        const ts = (30 + d.stagger) / 60; // spring begins f240..f270
        const k = 0.45; // plane scale for burst speed
        const burst = (tt: number) => d.v0 * k * TAU_B * (1 - Math.exp(-tt / TAU_B));
        let x: number, y: number, glow: number;
        if (t < ts) {
          const dist = burst(t);
          x = ORIGIN.x + Math.cos(d.ang) * dist; y = ORIGIN.y + Math.sin(d.ang) * dist;
          glow = 1;
        } else {
          const dist0 = burst(ts), vel0 = d.v0 * k * Math.exp(-ts / TAU_B);
          const x0 = ORIGIN.x + Math.cos(d.ang) * dist0, y0 = ORIGIN.y + Math.sin(d.ang) * dist0;
          const tt = t - ts;
          x = d.tx + spring1(x0 - d.tx, Math.cos(d.ang) * vel0, tt);
          y = d.ty + spring1(y0 - d.ty, Math.sin(d.ang) * vel0, tt);
          glow = clamp01(1 - tt / 1.2);
        }
        const nx = d.tx / SW;
        const col = nx < 0.475 ? P.opusHi : nx > 0.525 ? P.neonHi : P.iris;
        const appear = clamp01((f - 210) / 4);
        return (
          <g key={d.i} opacity={appear}>
            <circle cx={x} cy={y} r={4.2 + 2 * glow} fill={col} opacity={0.14 + 0.2 * glow} />
            <circle cx={x} cy={y} r={1.9} fill={col} opacity={0.65 + 0.35 * glow} />
          </g>
        );
      })}
    </svg>
  );
};
